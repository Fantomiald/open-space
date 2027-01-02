//! How a file is answered, decided by the name it is asked by: here, and for the files of a machine. With the content
//! policies of the pages the server writes.

use shared::lists::js::encode_uri_component;
use std::io::{self, SeekFrom};
use std::path::Path;

use bytes::Bytes;
use hyper::header::{
    ACCEPT_RANGES, CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderName, REFERRER_POLICY, X_CONTENT_TYPE_OPTIONS,
};
use hyper::{Response, StatusCode};
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::{Body, reply};
use crate::files::guard::attachments::{SHOWN_EXTENSIONS, VIDEO_EXTENSIONS};

/// The file types served: the compiled UI's, and what sessions send or publish.
fn type_of(name: &str) -> &'static str {
    match extension_of(name).as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "json" => "application/json",
        "webmanifest" => "application/manifest+json",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// What the page previews, by its extension in lower case (shared/protocol.ts `PREVIEW_TYPES`).
pub fn preview_type(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "ogg" => "audio/ogg",
        "flac" => "audio/flac",
        _ => return None,
    })
}

/// shared/protocol.ts `TEXT_EXTENSIONS`.
const TEXT_EXTENSIONS: [&str; 10] = ["md", "markdown", "txt", "log", "csv", "tsv", "json", "yaml", "yml", "toml"];

/// The extension of a name in lower case, "" without one.
pub fn extension_of(name: &str) -> String {
    Path::new(name).extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default()
}

pub const IMMUTABLE: &str = "private, max-age=31536000, immutable";

/// A page a session published or sent runs in a sandbox without allow-same-origin, even opened on its own: an origin of
/// its own, so no cookie, no access to Snowkite's page nor to its server (whose Origin check refuses "null"). Like on
/// claude.ai, it may load scripts, styles and fonts from the web, and open links in a new tab; only Snowkite's page may
/// frame it. `files`: the address of the files served with it, which it may load too, and nothing else of Snowkite.
pub fn page_csp(files: Option<&str>) -> String {
    let own = files.map(|files| format!("{files} ")).unwrap_or_default();
    format!(
        "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms; default-src {own}https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src {own}https:; frame-ancestors 'self'; base-uri 'none'"
    )
}

/// A mod's page, served on a port of its own under a name of its own (<mod>.localhost): an origin that is neither
/// Snowkite's nor another mod's, so its sandbox may keep it, which the players it embeds (YouTube…) need. It loads its
/// files and the kit (`'self'`) and may reach the web like a page; only Snowkite's page (`framers`) frames it.
pub fn mod_csp(framers: &str) -> String {
    format!(
        "sandbox allow-scripts allow-same-origin allow-popups allow-popups-to-escape-sandbox allow-forms allow-presentation; default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src 'self' https:; frame-ancestors {framers}; base-uri 'none'"
    )
}

/// An SVG a session sent is shown as a picture; opened on its own, it may not run anything either.
pub const SVG_CSP: &str = "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:";

/// The /link page: its own script and style, its own endpoints, the installed app's manifest, nothing else.
pub const LINK_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; manifest-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// What claude.ai wraps a published page in (the page starts with its own <title> and <style>, without <html> nor <head>).
const PAGE_SKELETON: &str = "<!doctype html><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><style>:root{color-scheme:light}body{margin:0;font:14px system-ui,-apple-system,sans-serif}img{max-width:100%}[hidden]{display:none!important}</style>";

/// Added to every page: Escape pressed in it never reaches Snowkite's page around its frame, so the page tells it (the
/// viewer closes on it).
const ESCAPE_RELAY: &str = "<script>addEventListener('keydown',function(e){if(e.key==='Escape')parent.postMessage('open-space:escape','*')})</script>";

/// Before every page: its sandbox refuses it `localStorage`, `sessionStorage` and its cookies, and a script that reads them
/// would stop there. They are kept in memory, for as long as the page is shown.
const STORAGE: &str = concat!("<script>", include_str!("page_storage.js"), "</script>");

/// How a file is answered. `ranged`: a part of it may be asked for; `page`: it is shown as one.
#[derive(Debug, Default)]
pub struct Served {
    pub headers: Vec<(HeaderName, String)>,
    pub ranged: bool,
    pub page: bool,
}

fn served(pairs: &[(HeaderName, &str)]) -> Served {
    Served { headers: pairs.iter().map(|(name, value)| (name.clone(), (*value).to_owned())).collect(), ..Served::default() }
}

fn page_headers(csp: &str) -> Served {
    served(&[
        (CONTENT_TYPE, "text/html; charset=utf-8"),
        (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (CACHE_CONTROL, IMMUTABLE),
        (CONTENT_SECURITY_POLICY, csp),
        (REFERRER_POLICY, "no-referrer"),
    ])
}

/// What a text file is shown as: plain text that can run nothing.
const AS_TEXT: [(HeaderName, &str); 2] = [(CONTENT_TYPE, "text/plain; charset=utf-8"), (CONTENT_SECURITY_POLICY, "sandbox")];

/// /attachments/<name>: what a session sent or published, `title` the name to download it under (?name=), None to show it.
pub fn attachment_answer(name: &str, title: Option<&str>) -> Served {
    let extension = Path::new(name).extension().map(|extension| extension.to_string_lossy().into_owned()).unwrap_or_default();
    let shown = title.is_none();
    let kind = type_of(name);
    let base = [(CONTENT_TYPE, kind), (CACHE_CONTROL, IMMUTABLE)];
    if shown {
        // a page (an artifact, or an HTML file sent) is shown when asked without a name to download it under, sandboxed
        if name.ends_with(".html") {
            return Served { page: true, ..page_headers(&page_csp(None)) };
        }
        // a video is played, by ranges: the browser asks for the parts it needs to start, then to jump ahead
        if VIDEO_EXTENSIONS.contains(&extension.as_str()) {
            return Served { ranged: true, ..served(&base) };
        }
        if extension == "pdf" {
            return Served { ranged: true, ..served(&[(CONTENT_TYPE, "application/pdf"), (CACHE_CONTROL, IMMUTABLE)]) };
        }
        // a sound too, played in the thread's small player
        if let Some(sound) = preview_type(&extension.to_lowercase()).filter(|kind| kind.starts_with("audio/")) {
            return Served { ranged: true, ..served(&[(CONTENT_TYPE, sound), (CACHE_CONTROL, IMMUTABLE)]) };
        }
        if TEXT_EXTENSIONS.contains(&extension.as_str()) {
            return served(&[AS_TEXT[0].clone(), (CACHE_CONTROL, IMMUTABLE), AS_TEXT[1].clone()]);
        }
    }
    // pictures are shown; any other file a session sent never runs in the page: it is downloaded
    let mut answer = served(&base);
    if extension == "svg" {
        answer.headers.push((CONTENT_SECURITY_POLICY, SVG_CSP.to_owned()));
    }
    if !(shown && SHOWN_EXTENSIONS.contains(&extension.as_str())) {
        // one "_" for each UTF-16 unit that is no letter of a file's name, as the old server writes it
        let safe = |unit: u16| char::from_u32(unit.into()).filter(|c| c.is_ascii_alphanumeric() || "_.- ".contains(*c)).unwrap_or('_');
        let saved: String = title.unwrap_or(name).encode_utf16().take(120).map(safe).collect();
        let saved = if saved.is_empty() { name } else { &saved };
        answer.headers[0].1 = "application/octet-stream".to_owned();
        answer.headers.push((CONTENT_DISPOSITION, format!("attachment; filename=\"{saved}\"")));
    }
    answer
}

/// /uploads/<id>: a file the user sent: a picture, a PDF, a video or a sound played, a text read, anything else
/// downloaded.
pub fn upload_answer(file_name: &str, download: bool) -> Served {
    let extension = extension_of(file_name);
    if !download {
        if let Some(kind) = preview_type(&extension) {
            let mut answer = served(&[(CONTENT_TYPE, kind), (CACHE_CONTROL, IMMUTABLE)]);
            if kind == "image/svg+xml" {
                answer.headers.push((CONTENT_SECURITY_POLICY, SVG_CSP.to_owned()));
            }
            return Served { ranged: true, ..answer };
        }
        if TEXT_EXTENSIONS.contains(&extension.as_str()) {
            return served(&AS_TEXT);
        }
    }
    let disposition = format!("attachment; filename*=UTF-8''{}", encode_uri_component(file_name));
    Served { ranged: true, ..served(&[(CONTENT_TYPE, "application/octet-stream"), (CACHE_CONTROL, IMMUTABLE), (CONTENT_DISPOSITION, &disposition)]) }
}

/// /files/<session>/<path>: the file changes as the session works, asked again each time; an SVG never runs anything.
pub fn preview_answer(kind: &str) -> Served {
    let mut answer = served(&[(CONTENT_TYPE, kind), (CACHE_CONTROL, "no-cache")]);
    if kind == "image/svg+xml" {
        answer.headers.push((CONTENT_SECURITY_POLICY, SVG_CSP.to_owned()));
    }
    Served { ranged: true, ..answer }
}

/// A published page, wrapped as claude.ai wraps it.
pub fn page(source: &str, csp: &str) -> Response<Body> {
    let start = source.trim_start_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'));
    let whole = start.get(..9).is_some_and(|start| start.eq_ignore_ascii_case("<!doctype"));
    // after the doctype, or the page would be drawn as an old one
    let (head, rest) = if whole { start.split_at(start.find('>').map_or(0, |end| end + 1)) } else { (PAGE_SKELETON, source) };
    apply(reply::text(StatusCode::OK, format!("{head}{STORAGE}{rest}{ESCAPE_RELAY}")), page_headers(csp).headers)
}

fn apply(mut response: Response<Body>, headers: Vec<(HeaderName, String)>) -> Response<Body> {
    for (name, value) in headers {
        reply::set(&mut response, name, &value);
    }
    response
}

/// The `length` bytes of a file from where it stands, read as they are sent; a file that got shorter cuts the answer.
fn body_of(file: File, length: u64) -> Body {
    reply::stream(futures_util::stream::try_unfold((file, length), async |(mut file, left)| {
        if left == 0 {
            return Ok(None);
        }
        let mut chunk = vec![0; left.min(64 * 1024) as usize];
        let read = file.read(&mut chunk).await?;
        if read == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        chunk.truncate(read);
        Ok(Some((Bytes::from(chunk), (file, left - read as u64))))
    }))
}

async fn open(path: &Path) -> io::Result<(File, u64)> {
    // never opened before it is known to be a file: a pipe would be waited on
    if !tokio::fs::metadata(path).await?.is_file() {
        return Err(io::Error::other("not a file"));
    }
    let file = File::open(path).await?;
    let size = file.metadata().await?.len();
    Ok((file, size))
}

/// A file sent whole, its type told by its name unless `headers` say otherwise.
pub async fn file(path: &Path, headers: Vec<(HeaderName, String)>) -> io::Result<Response<Body>> {
    let (file, size) = open(path).await?;
    let mut response = reply::with_body(StatusCode::OK, body_of(file, size));
    reply::set(&mut response, CONTENT_TYPE, type_of(&path.to_string_lossy()));
    reply::set(&mut response, X_CONTENT_TYPE_OPTIONS, "nosniff");
    reply::set(&mut response, CONTENT_LENGTH, &size.to_string());
    Ok(apply(response, headers))
}

/// The one range asked for ("bytes=start-end", "bytes=start-", "bytes=-suffix"), None for anything else.
fn asked_range(range: &str) -> Option<(Option<u64>, Option<u64>)> {
    let (start, end) = range.strip_prefix("bytes=")?.split_once('-')?;
    // a number too large to hold is past the end of any file
    let number = |digits: &str| (!digits.is_empty()).then(|| digits.parse().unwrap_or(u64::MAX));
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    (digits(start) && digits(end) && !(start.is_empty() && end.is_empty())).then(|| (number(start), number(end)))
}

/// A file sent whole, or the one range asked for.
pub async fn ranges(path: &Path, range: Option<&str>, headers: Vec<(HeaderName, String)>) -> io::Result<Response<Body>> {
    let (mut file, size) = open(path).await?;
    let mut common = vec![
        (CONTENT_TYPE, type_of(&path.to_string_lossy()).to_owned()),
        (X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
        (ACCEPT_RANGES, "bytes".to_owned()),
        (CACHE_CONTROL, IMMUTABLE.to_owned()),
    ];
    common.extend(headers);
    let Some(asked) = range.and_then(asked_range) else {
        let mut response = apply(reply::with_body(StatusCode::OK, body_of(file, size)), common);
        reply::set(&mut response, CONTENT_LENGTH, &size.to_string());
        return Ok(response);
    };
    let (start, end) = match asked {
        (Some(start), end) => (start, end.map_or(size.saturating_sub(1), |end| end.min(size.saturating_sub(1)))),
        (None, suffix) => (size.saturating_sub(suffix.unwrap_or_default()), size.saturating_sub(1)),
    };
    if start > end || start >= size {
        return Ok(reply::headers(reply::empty(StatusCode::RANGE_NOT_SATISFIABLE), &[(CONTENT_RANGE, &format!("bytes */{size}"))]));
    }
    file.seek(SeekFrom::Start(start)).await?;
    let length = end - start + 1;
    let mut response = apply(reply::with_body(StatusCode::PARTIAL_CONTENT, body_of(file, length)), common);
    reply::set(&mut response, CONTENT_RANGE, &format!("bytes {start}-{end}/{size}"));
    reply::set(&mut response, CONTENT_LENGTH, &length.to_string());
    Ok(response)
}
