//! The files of a linked machine, for the pages and the phones of this computer:
//! /machines/<id>/…, once the web server has let the caller in. Only the paths read here exist. The request to the
//! machine is made from what was checked and carries nothing of the one received but a single range and the file sent.
//! What comes back is another computer's content shown under this computer's address: its headers are written here from
//! the name asked, only its status (200, 206, 304, 404), length and range are copied, and its bytes are passed on as they
//! come, never kept.

use shared::lists::js::encode_uri_component;
use std::cell::Cell;
use std::io;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::try_unfold;
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper::client::conn::http1;
use hyper::header::{
    ACCEPT_RANGES, ALLOW, CACHE_CONTROL, CONNECTION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_SECURITY_POLICY, CONTENT_TYPE, COOKIE, HOST, HeaderMap, ORIGIN, RANGE,
    TRANSFER_ENCODING, X_CONTENT_TYPE_OPTIONS,
};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use shared::accounts::machines::{is_machine_id, machine_of};
use shared::types::Secret;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, spawn_local};
use tokio::time::{Instant, sleep_until, timeout};
use url::Url;

use crate::base::{json as js, text};
use crate::browser::session::BOUNDARY;
use crate::devices::push::Pipe;
use crate::files::guard::attachments::is_attachment_name;
use crate::files::guard::uploads::{MAX_UPLOAD_BYTES, is_upload_id};
use crate::i18n::st;
use crate::machines::link::Dial;
use crate::web::http::served::{Served, attachment_answer, preview_answer, preview_type, upload_answer};
use crate::web::http::sides::{MachineCaller, MachineFiles};
use crate::web::http::{Body, decode_uri_component, reply};
use crate::web::messages::relative_path;
use crate::web::security::DEVICE_COOKIE;

/// the longest answer read about an upload
const MAX_ANSWER: usize = 4096;
/// the time a page has to send a file, as the web server's own
const BODY_TIMEOUT: Duration = Duration::from_secs(300);

pub struct Linked {
    pub name: String,
    pub address: String,
    pub cookie: Option<Secret>,
    /// while its standing link is
    pub online: bool,
}

/// The machine of that id.
pub type Find = Box<dyn Fn(&str) -> Option<Linked>>;

pub struct MachineFilesOptions {
    pub find: Find,
    /// how it is reached
    pub dial: Rc<dyn Dial>,
    /// how long it may stay silent before it answers (20 s)
    pub answer: Duration,
}

pub fn machine_files(options: MachineFilesOptions) -> Rc<dyn MachineFiles> {
    Rc::new(Files(Rc::new(options)))
}

struct Files(Rc<MachineFilesOptions>);

/// What is asked of the machine, and how its answer is told.
struct Wanted {
    served: Served,
    path: String,
}

/// A session of that machine, named as the pages know it (`<machine>_<id>`) or as the machine does; None for any other.
fn session_there<'a>(machine: &str, raw: &'a str) -> Option<&'a str> {
    let id = raw.strip_prefix(machine).and_then(|rest| rest.strip_prefix('_')).unwrap_or(raw);
    let drawn = (1..=100).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    (drawn && machine_of(id).is_none()).then_some(id)
}

fn query(url: &Url, name: &str) -> Option<String> {
    url.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
}

fn attachment(rest: &str, url: &Url) -> Option<Wanted> {
    if !is_attachment_name(rest) {
        return None;
    }
    let title = query(url, "name");
    let asked = title.as_deref().map(|title| format!("?name={}", encode_uri_component(title))).unwrap_or_default();
    Some(Wanted { served: attachment_answer(rest, title.as_deref()), path: format!("/attachments/{rest}{asked}") })
}

fn uploaded_file(rest: &str, url: &Url) -> Option<Wanted> {
    let id = decode_uri_component(rest).filter(|id| is_upload_id(id))?;
    let (folder, name) = id.split_once('/')?;
    if name == "." || name == ".." {
        return None;
    }
    let download = query(url, "download").is_some();
    let asked = if download { "?download" } else { "" };
    Some(Wanted { served: upload_answer(name, download), path: format!("/uploads/{folder}/{}{asked}", encode_uri_component(name)) })
}

fn session_file(machine: &str, rest: &str) -> Option<Wanted> {
    let names = rest.split('/').map(decode_uri_component).collect::<Vec<_>>();
    let (first, names) = names.split_first()?;
    let session = session_there(machine, first.as_deref()?)?;
    let joined = names.iter().map(Option::as_deref).collect::<Option<Vec<_>>>()?.join("/");
    let relative = relative_path(&joined).filter(|relative| !relative.is_empty())?;
    let kind = preview_type(&relative.rsplit('.').next()?.to_lowercase())?;
    let path = relative.split('/').map(encode_uri_component).collect::<Vec<_>>().join("/");
    Some(Wanted { served: preview_answer(kind), path: format!("/files/{session}/{path}") })
}

/// The picture of a session's browser, to a picture of the page only: opened on its own, a browser may render each part
/// as what it claims to be.
fn browser_view(machine: &str, rest: &str, headers: &HeaderMap, url: &Url) -> Option<Wanted> {
    let (first, view) = rest.split_once('/')?;
    let session = session_there(machine, first)?;
    if view != "view" || headers.get("sec-fetch-dest").is_some_and(|dest| dest != "image") {
        return None;
    }
    let lane = query(url, "lane").and_then(|lane| lane.parse::<u32>().ok()).filter(|lane| *lane < 100).unwrap_or(0);
    let headers = vec![(CONTENT_TYPE, format!("multipart/x-mixed-replace; boundary={BOUNDARY}")), (CACHE_CONTROL, "no-store".to_owned())];
    Some(Wanted { served: Served { headers, ..Served::default() }, path: format!("/browser/{session}/view?lane={lane}") })
}

fn wanted_file(machine: &str, route: &str, headers: &HeaderMap, url: &Url, may: MachineCaller) -> Option<Wanted> {
    let (kind, rest) = route.split_once('/')?;
    match kind {
        "attachments" => attachment(rest, url),
        "uploads" => uploaded_file(rest, url),
        "files" if may.files => session_file(machine, rest),
        "browser" => browser_view(machine, rest, headers, url),
        _ => None,
    }
}

/// An answer about a machine that no browser keeps nor guesses the type of.
fn bare(status: StatusCode) -> Response<Body> {
    reply::headers(reply::empty(status), &[(X_CONTENT_TYPE_OPTIONS, "nosniff"), (CACHE_CONTROL, "no-store")])
}

fn unreachable(name: &str) -> Response<Body> {
    let mut answer = bare(StatusCode::BAD_GATEWAY);
    reply::set(&mut answer, CONTENT_TYPE, "text/plain; charset=utf-8");
    *answer.body_mut() = reply::whole((st().machines.offline)(name));
    answer
}

/// Reads and drops what is left of a request's body, so that its sender gets the answer.
fn drain(mut body: Incoming) {
    spawn_local(async move { timeout(BODY_TIMEOUT, async { while body.frame().await.is_some_and(|frame| frame.is_ok()) {} }).await });
}

/// A request's body passed on part after part as it arrives. What is left of a file the machine will not take is read and
/// dropped; a page that leaves in the middle fails the body, so that the machine never takes it for a whole one.
fn passed_on(mut body: Incoming) -> Body {
    let (sender, receiver) = mpsc::channel::<io::Result<Bytes>>(1);
    spawn_local(async move {
        let reading = async {
            while let Some(frame) = body.frame().await {
                let part = match frame {
                    Ok(frame) => match frame.into_data() {
                        Ok(data) => Ok(data),
                        Err(_) => continue,
                    },
                    Err(error) => Err(io::Error::other(error)),
                };
                let failed = part.is_err();
                // an error: the machine takes no more of it, the rest is read for nothing
                let _ = sender.send(part).await;
                if failed {
                    break;
                }
            }
        };
        if timeout(BODY_TIMEOUT, reading).await.is_err() {
            let _ = sender.send(Err(io::ErrorKind::TimedOut.into())).await;
        }
    });
    reply::stream(futures_util::stream::unfold(receiver, async |mut receiver| receiver.recv().await.map(|part| (part, receiver))))
}

/// What the connection goes through, noting when a byte last went either way.
struct Noted {
    pipe: Pipe,
    at: Rc<Cell<Instant>>,
}

impl AsyncRead for Noted {
    fn poll_read(mut self: Pin<&mut Self>, context: &mut Context<'_>, buffer: &mut ReadBuf<'_>) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let read = Pin::new(&mut self.pipe).poll_read(context, buffer);
        if buffer.filled().len() > before {
            self.at.set(Instant::now());
        }
        read
    }
}

impl AsyncWrite for Noted {
    fn poll_write(mut self: Pin<&mut Self>, context: &mut Context<'_>, bytes: &[u8]) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.pipe).poll_write(context, bytes);
        if matches!(written, Poll::Ready(Ok(1..))) {
            self.at.set(Instant::now());
        }
        written
    }
    fn poll_flush(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_flush(context)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.pipe).poll_shutdown(context)
    }
}

/// Returns once nothing has gone either way for `after`.
async fn silent(at: &Cell<Instant>, after: Duration) {
    while Instant::now() < at.get() + after {
        sleep_until(at.get() + after).await;
    }
}

/// The connection of one request, which goes with it: dropped, the machine is let go at once.
struct Connection(AbortHandle);

impl Drop for Connection {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct Answered {
    response: Response<Incoming>,
    connection: Connection,
    at: Rc<Cell<Instant>>,
}

/// A request to the machine, with nothing but what is given and the cookie it gave this computer. None when it does not
/// answer: a silent machine is given up on until it does; after that, a still browser view may send nothing for long.
async fn call(options: &MachineFilesOptions, machine: &Linked, method: Method, path: &str, headers: Vec<(hyper::header::HeaderName, String)>, body: Body) -> Option<Answered> {
    let hostname = Url::parse(&machine.address).ok()?.host_str()?.to_owned();
    let cookie = format!("{DEVICE_COOKIE}={}", machine.cookie.as_ref()?.expose());
    let mut request = Request::builder().method(method).uri(path).header(HOST, &hostname).header(COOKIE, cookie).header(CONNECTION, "close");
    for (name, value) in headers {
        request = request.header(name, value);
    }
    let request = request.body(body).ok()?;
    let at = Rc::new(Cell::new(Instant::now()));
    let answered = async {
        let pipe = options.dial.dial(&hostname).await.ok()?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(Noted { pipe, at: at.clone() })).await.ok()?;
        let connection = Connection(spawn_local(connection).abort_handle());
        let response = sender.send_request(request).await.ok()?;
        Some((response, connection))
    };
    let (response, connection) = tokio::select! {
        biased;
        answered = answered => answered?,
        () = silent(&at, options.answer) => return None,
    };
    Some(Answered { response, connection, at })
}

/// `^bytes=(\d+-\d*|-\d+)$`
fn single_range(range: &str) -> bool {
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    range.strip_prefix("bytes=").and_then(|range| range.split_once('-')).is_some_and(|(start, end)| digits(start) && digits(end) && !(start.is_empty() && end.is_empty()))
}

/// `^bytes (\d+-\d+|\*)/\d+$`
fn content_range(range: &str) -> bool {
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let part = |part: &str| part == "*" || part.split_once('-').is_some_and(|(start, end)| number(start) && number(end));
    range.strip_prefix("bytes ").and_then(|range| range.split_once('/')).is_some_and(|(asked, size)| part(asked) && number(size))
}

/// Tells the reader what the machine answered for a file: our headers, its bytes.
fn pass_on(answered: Answered, name: &str, served: Served) -> Response<Body> {
    let Answered { response, connection, .. } = answered;
    let status = response.status();
    if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
        return if status == StatusCode::NOT_MODIFIED || status == StatusCode::NOT_FOUND { bare(status) } else { unreachable(name) };
    }
    let (parts, body) = response.into_parts();
    // one side failing ends the other: a file cut short never passes for a whole one
    let bytes = try_unfold((body, connection), async |(mut body, connection)| {
        while let Some(frame) = body.frame().await {
            if let Ok(data) = frame.map_err(io::Error::other)?.into_data() {
                return Ok::<_, io::Error>(Some((data, (body, connection))));
            }
        }
        Ok(None)
    });
    let mut answer = reply::with_body(status, reply::stream(bytes));
    reply::set(&mut answer, X_CONTENT_TYPE_OPTIONS, "nosniff");
    // opened on its own, whatever the bytes are runs nothing; the browser's PDF viewer does not open in a sandbox
    if !served.headers.iter().any(|(name, value)| *name == CONTENT_TYPE && value == "application/pdf") {
        reply::set(&mut answer, CONTENT_SECURITY_POLICY, "sandbox");
    }
    if served.ranged {
        reply::set(&mut answer, ACCEPT_RANGES, "bytes");
    }
    for (name, value) in served.headers {
        reply::set(&mut answer, name, &value);
    }
    let theirs = |name| parts.headers.get(name).and_then(|value| value.to_str().ok());
    // beside chunks a length is only a claim, which would cut the file where the machine likes
    if let Some(length) = theirs(CONTENT_LENGTH).filter(|_| !parts.headers.contains_key(TRANSFER_ENCODING)) {
        reply::set(&mut answer, CONTENT_LENGTH, length);
    }
    if let Some(range) = theirs(CONTENT_RANGE).filter(|range| content_range(range)) {
        reply::set(&mut answer, CONTENT_RANGE, range);
    }
    answer
}

/// The id and size the machine gave an upload, and nothing else of what it said; None when that is not what it said.
async fn uploaded_as(answered: Answered, answer_in: Duration) -> Option<Value> {
    let Answered { response, connection: _connection, at } = answered;
    if response.status() != StatusCode::OK {
        return None;
    }
    let mut body = response.into_body();
    let reading = async {
        let mut said = Vec::new();
        while let Some(frame) = body.frame().await {
            said.extend_from_slice(frame.ok()?.data_ref().map_or(&[], |data| data));
            // a UTF-16 unit is three bytes at most
            if said.len() > 3 * MAX_ANSWER {
                return None;
            }
        }
        Some(said)
    };
    // nothing else gives up on a machine that began to answer and stopped
    let said = tokio::select! {
        biased;
        said = reading => said?,
        () = silent(&at, answer_in) => return None,
    };
    let said = String::from_utf8_lossy(&said);
    if text::len(&said) > MAX_ANSWER {
        return None;
    }
    let raw = js::parse(&said)?;
    let id = raw.get("id")?.as_str().filter(|id| is_upload_id(id))?;
    // `Number.isSafeInteger`
    let size = raw.get("size")?.as_f64().filter(|size| size.fract() == 0.0 && size.abs() <= 9_007_199_254_740_991.0)?;
    Some(json!({ "id": id, "size": size as i64 }))
}

/// POST /machines/<id>/upload?name=: a file of the page sent on to the machine as it arrives (see POST /upload).
async fn upload(options: &MachineFilesOptions, method: &Method, headers: &HeaderMap, body: Incoming, url: &Url, machine: &Linked, own_page: bool) -> Response<Body> {
    let declared = headers.get(CONTENT_LENGTH).and_then(|length| length.to_str().ok()?.parse::<u64>().ok());
    let refused = match declared {
        _ if method != Method::POST => Some(bare(StatusCode::METHOD_NOT_ALLOWED)),
        _ if !own_page => Some(bare(StatusCode::FORBIDDEN)),
        Some(length) if length <= MAX_UPLOAD_BYTES as u64 => (!machine.online).then(|| unreachable(&machine.name)),
        _ => Some(bare(StatusCode::PAYLOAD_TOO_LARGE)),
    };
    if let Some(refused) = refused {
        drain(body);
        return refused;
    }
    let path = format!("/upload?name={}", encode_uri_component(&query(url, "name").unwrap_or_default()));
    let sent = vec![(ORIGIN, machine.address.clone()), (CONTENT_TYPE, "application/octet-stream".to_owned()), (CONTENT_LENGTH, declared.unwrap_or_default().to_string())];
    let Some(answered) = call(options, machine, Method::POST, &path, sent, passed_on(body)).await else { return unreachable(&machine.name) };
    match uploaded_as(answered, options.answer).await {
        Some(found) => reply::headers(reply::json(StatusCode::OK, &found), &[(X_CONTENT_TYPE_OPTIONS, "nosniff")]),
        None => unreachable(&machine.name),
    }
}

async fn serve(options: &MachineFilesOptions, request: Request<Incoming>, url: Url, may: MachineCaller) -> Response<Body> {
    let (parts, body) = request.into_parts();
    // the address as written only: dot segments, spelled out or encoded, are not resolved but refused
    let written = (parts.uri.path() == url.path()).then(|| url.path().strip_prefix("/machines/")?.split_once('/')).flatten();
    let (id, route) = written.filter(|(id, _)| is_machine_id(id)).unwrap_or_default();
    let machine = (!id.is_empty()).then(|| (options.find)(id)).flatten();
    if let Some(machine) = &machine
        && route == "upload"
    {
        return upload(options, &parts.method, &parts.headers, body, &url, machine, may.own_page).await;
    }
    drain(body);
    let wanted = machine.as_ref().and_then(|_| wanted_file(id, route, &parts.headers, &url, may));
    let (Some(machine), Some(wanted)) = (machine, wanted) else { return bare(StatusCode::NOT_FOUND) };
    if parts.method != Method::GET && parts.method != Method::HEAD {
        return reply::headers(bare(StatusCode::METHOD_NOT_ALLOWED), &[(ALLOW, "GET, HEAD")]);
    }
    if !machine.online {
        return unreachable(&machine.name);
    }
    let range = parts.headers.get(RANGE).and_then(|range| range.to_str().ok()).filter(|range| single_range(range));
    let sent = range.map(|range| (RANGE, range.to_owned())).into_iter().collect();
    match call(options, &machine, parts.method, &wanted.path, sent, reply::whole(Bytes::new())).await {
        Some(answered) => pass_on(answered, &machine.name, wanted.served),
        None => unreachable(&machine.name),
    }
}

impl MachineFiles for Files {
    fn serve(&self, request: Request<Incoming>, url: Url, may: MachineCaller) -> LocalBoxFuture<'static, Response<Body>> {
        let options = self.0.clone();
        Box::pin(async move { serve(&options, request, url, may).await })
    }
}
