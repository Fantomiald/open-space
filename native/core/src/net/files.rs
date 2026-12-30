//! What goes over HTTP, with the cookie of the pair link: uploads, attachments, pictures, sounds, the files of a
//! session. Each call works on a thread of its own and answers later.

use std::collections::hash_map::RandomState;
use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures::channel::oneshot;
use serde::Deserialize;
use ureq::http::Response;
use ureq::{Agent, Body, SendBody};

use super::link::{Link, Trouble};

/// How long a transfer may stay silent: nothing is limited in all, a slow link takes what it takes.
const SILENCE: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 120 });

/// The largest file the server takes (`MAX_UPLOAD_BYTES`, server/common/src/files/guard/uploads.rs), and the largest one read back.
pub const MAX_UPLOAD_BYTES: u64 = 200 << 20;

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// the file to send is no longer there, or cannot be read
    Vanished,
    TooBig,
    /// the server has no such file
    NotFound,
    /// the server does not take the pair link any more, or not for this
    Refused,
    /// no server, or the answer was cut: whether it got an upload is not known, and sending it again is safe (the server
    /// keeps one copy of the same file)
    Unreachable,
    Status(u16),
}

/// What the server made of a file sent to it: `id` goes with the message.
#[derive(Debug, PartialEq, Deserialize)]
pub struct Uploaded {
    pub id: String,
    pub size: u64,
}

/// The largest app the server takes, all its files together (`MAX_APP_BYTES`, server/drivers/src/simulators/apps/dropped.rs).
pub const MAX_APP_BYTES: u64 = 1 << 30;
/// How many files of an app leave at once.
const SENT_AT_ONCE: usize = 6;

/// An app on its way to the server. Dropped, it stops.
pub struct AppSent {
    /// the number it is kept under, once all of it is there
    pub answer: Answer<String>,
    way: Arc<Way>,
}

#[derive(Default)]
struct Way {
    sent: AtomicU64,
    total: AtomicU64,
    stopped: AtomicBool,
}

impl AppSent {
    /// How much of it left, from 0 to 1; none until its files are counted.
    pub fn share(&self) -> Option<f32> {
        let total = self.way.total.load(Ordering::Relaxed);
        (total > 0).then(|| self.way.sent.load(Ordering::Relaxed) as f32 / total as f32)
    }
}

impl Drop for AppSent {
    fn drop(&mut self) {
        self.way.stopped.store(true, Ordering::Relaxed);
    }
}

/// A file read on its way out: counts what leaves, and is cut once nobody waits for it.
struct Leaving<'a> {
    file: File,
    way: &'a Way,
}

impl Read for Leaving<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.way.stopped.load(Ordering::Acquire) {
            return Err(io::Error::other("nobody waits for it any more"));
        }
        let read = self.file.read(into)?;
        self.way.sent.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

/// Every file of an app, with its path from the app's own folder ("Hikes.app/Info.plist") and its size (`filesOf`,
/// src/state/simulator-app.ts). A link inside is left out, as a browser does: it may lead anywhere.
fn files_of(app: &Path) -> io::Result<Vec<(String, PathBuf, u64)>> {
    let name = app.file_name().ok_or(io::ErrorKind::InvalidInput)?.to_string_lossy().into_owned();
    let about = std::fs::metadata(app)?;
    if !about.is_dir() {
        return Ok(vec![(name, app.to_owned(), about.len())]);
    }
    let (mut found, mut left) = (vec![], vec![(name, app.to_owned())]);
    while let Some((above, folder)) = left.pop() {
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            let (path, kind) = (format!("{above}/{}", entry.file_name().to_string_lossy()), entry.file_type()?);
            if kind.is_dir() {
                left.push((path, entry.path()));
            } else if kind.is_file() {
                found.push((path, entry.path(), entry.metadata()?.len()));
            }
        }
    }
    Ok(found)
}

/// A number nothing else has, in the shape the server wants (APP_UPLOAD, shared/simulator-app.ts).
fn upload_id() -> String {
    // each has keys of its own, drawn at random
    let part = || RandomState::new().build_hasher().finish();
    let (a, b) = (part(), part());
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", a >> 32, a >> 16 & 0xffff, a & 0xffff, b >> 48, b & 0xffff_ffff_ffff)
}

/// An answer to come. Dropping it does not stop the call.
pub type Answer<T> = oneshot::Receiver<Result<T, Failure>>;

fn later<T: Send + 'static>(call: impl FnOnce() -> Result<T, Failure> + Send + 'static) -> Answer<T> {
    let (answer, waiting) = oneshot::channel();
    std::thread::spawn(move || answer.send(call()));
    waiting
}

impl Link {
    /// Sends a file under its own name, to this computer or to a machine through it.
    pub fn upload(&self, path: PathBuf, machine: Option<&str>) -> Answer<Uploaded> {
        let link = self.clone();
        let through = machine.map(|id| format!("/machines/{id}")).unwrap_or_default();
        later(move || {
            let name = path.file_name().ok_or(Failure::Vanished)?.to_string_lossy();
            let file = File::open(&path).map_err(|_| Failure::Vanished)?;
            let about = file.metadata().ok().filter(|about| about.is_file()).ok_or(Failure::Vanished)?;
            if about.len() > MAX_UPLOAD_BYTES {
                return Err(Failure::TooBig);
            }
            let (agent, cookie) = link.web()?;
            let request = agent.post(link.url(&format!("{through}/upload?name={}", encoded(&name)))).header("Cookie", cookie).header("Origin", link.url(""));
            let body = read(request.send(file))?;
            serde_json::from_slice(&body).map_err(|_| Failure::Unreachable)
        })
    }

    /// Keeps a picture to show behind Snowkite; what comes back is the id the settings name it by.
    pub fn send_wallpaper(&self, bytes: Vec<u8>) -> Answer<String> {
        let link = self.clone();
        later(move || {
            let (agent, cookie) = link.web()?;
            let request = agent.post(link.url("/wallpapers")).header("Cookie", cookie).header("Origin", link.url(""));
            let body = read(request.send(&bytes))?;
            let answer: serde_json::Value = serde_json::from_slice(&body).map_err(|_| Failure::Unreachable)?;
            answer["id"].as_str().map(str::to_owned).ok_or(Failure::Unreachable)
        })
    }

    /// Sends every file of an app (a `.app` folder, an `.apk`), to be installed with
    /// [`SimulatorAppAction::Install`](crate::protocol::SimulatorAppAction).
    pub fn send_app(&self, app: PathBuf) -> AppSent {
        let (link, way) = (self.clone(), Arc::new(Way::default()));
        let on = way.clone();
        let answer = later(move || {
            let files = files_of(&app).map_err(|_| Failure::Vanished)?;
            let total = files.iter().map(|(.., size)| size).sum();
            if total > MAX_APP_BYTES || files.iter().any(|(.., size)| *size > MAX_UPLOAD_BYTES) {
                return Err(Failure::TooBig);
            }
            on.total.store(total, Ordering::Relaxed);
            let (agent, cookie) = link.web()?;
            let (upload, left) = (upload_id(), Mutex::new(files));
            // the failure that stopped the others: what they meet once cut says nothing of it
            let first = OnceLock::new();
            let next = || left.lock().ok().and_then(|mut left| left.pop());
            let send = || {
                while let Some((name, path, size)) = next() {
                    let mut leaving = Leaving { file: File::open(path).map_err(|_| Failure::Vanished)?, way: &on };
                    let address = link.url(&format!("/simulator-app?upload={upload}&name={}", encoded(&name)));
                    let request = agent.post(address).header("Cookie", &cookie).header("Origin", link.url("")).header("Content-Length", size.to_string());
                    // one refused: the others are of no use
                    if let Err(why) = read(request.send(SendBody::from_reader(&mut leaving))) {
                        let _ = first.set(why);
                        on.stopped.store(true, Ordering::Release);
                        break;
                    }
                }
                Ok(())
            };
            std::thread::scope(|threads| {
                let all: Vec<_> = (0..SENT_AT_ONCE).map(|_| threads.spawn(send)).collect();
                all.into_iter().try_for_each(|one| one.join().unwrap_or(Err(Failure::Unreachable)))
            })?;
            first.into_inner().map_or(Ok(upload), Err)
        });
        AppSent { answer, way }
    }

    /// The bytes of one of the addresses below, or of a sound (`/sounds/<name>`).
    pub fn fetch(&self, path: String) -> Answer<Vec<u8>> {
        let link = self.clone();
        later(move || {
            let (agent, cookie) = link.web()?;
            read(agent.get(link.url(&path)).header("Cookie", cookie).call())
        })
    }

    /// Where the server answers, for a call this file does not make.
    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    // ponytail: the cookie is asked before each call, one more round trip on this computer; keep it if that shows
    fn web(&self) -> Result<(Agent, String), Failure> {
        let cookie = self.cookie().map_err(|trouble| match trouble {
            Trouble::Refused(_) => Failure::Refused,
            Trouble::Stranger | Trouble::Unreachable => Failure::Unreachable,
        })?;
        let silence = Some(SILENCE);
        // never through a proxy of the environment, nor to where a redirect says: the cookie goes to the server only
        let config = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_per_write(silence)
            .timeout_per_read(silence)
            .timeout_recv_response(silence);
        Ok((self.agent(config.build()), cookie))
    }
}

fn read(answer: Result<Response<Body>, ureq::Error>) -> Result<Vec<u8>, Failure> {
    let mut answer = answer.map_err(|_| Failure::Unreachable)?;
    match answer.status().as_u16() {
        204 => Ok(vec![]),
        200 => answer.body_mut().with_config().limit(MAX_UPLOAD_BYTES).read_to_vec().map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => Failure::TooBig,
            _ => Failure::Unreachable,
        }),
        401 | 403 => Err(Failure::Refused),
        404 => Err(Failure::NotFound),
        413 => Err(Failure::TooBig),
        status => Err(Failure::Status(status)),
    }
}

/// As `encodeURIComponent`.
fn encoded(part: &str) -> String {
    part.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn each_encoded(path: &str) -> String {
    path.split('/').map(encoded).collect::<Vec<_>>().join("/")
}

/// An address of a session's computer: a machine's goes through this one (`fileUrl`, src/state/machines.ts). The id of
/// its sessions starts with the machine's, 8 characters (`machineOf`, shared/machines.ts).
fn of(session: &str, path: String) -> String {
    let machine =
        session.split_once('_').map(|(machine, _)| machine).filter(|machine| machine.len() == 8 && machine.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    match machine {
        Some(machine) => format!("/machines/{machine}{path}"),
        None => path,
    }
}

/// A picture or a file a session showed or sent.
pub fn attachment(session: &str, name: &str) -> String {
    of(session, format!("/attachments/{}", encoded(name)))
}

/// The same, to keep under its title.
pub fn download(session: &str, name: &str, title: &str) -> String {
    format!("{}?name={}", attachment(session, name), encoded(title))
}

/// A file the user sent with a message.
pub fn uploaded(session: &str, id: &str) -> String {
    of(session, format!("/uploads/{}", each_encoded(id)))
}

/// The icon of an app of the Mac, for a session that uses it; `app` is its identifier.
pub fn app_icon(session: &str, app: &str) -> String {
    format!("/computer/{}/icon?app={}", encoded(session), encoded(app))
}

/// A file of a session's folder; `loaded` changes once the file did.
pub fn preview(session: &str, path: &str, loaded: u64) -> String {
    of(session, format!("/files/{}/{}?v={loaded}", encoded(session), each_encoded(path)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::Instant;

    fn serving() -> (TcpListener, Link) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=s3cr3t", listener.local_addr().unwrap().port()))).unwrap();
        (listener, link)
    }

    /// The head of the next request, in lower case, and what is left to read of it.
    fn request(listener: &TcpListener) -> (String, BufReader<TcpStream>) {
        let mut stream = BufReader::new(listener.accept().unwrap().0);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert!(stream.read_line(&mut head).unwrap() > 0, "{head}");
        }
        (head.to_lowercase(), stream)
    }

    fn reply(stream: BufReader<TcpStream>, status: &str, extra: &str, body: &[u8]) {
        let mut stream = stream.into_inner();
        write!(stream, "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
        stream.write_all(body).unwrap();
    }

    fn pairing(listener: &TcpListener) {
        let (head, stream) = request(listener);
        assert!(head.starts_with("get /pair?secret=s3cr3t "), "{head}");
        reply(stream, "303 See Other", "Set-Cookie: poste_session=k; Path=/\r\n", b"");
    }

    fn file(name: &str, size: u64) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("snowkite-files-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::File::create(&path).unwrap().set_len(size).unwrap();
        path
    }

    fn wait<T>(mut answer: Answer<T>) -> Result<T, Failure> {
        futures::executor::block_on(&mut answer).expect("an answer")
    }

    #[test]
    fn an_upload_of_50_mb_does_not_hold_the_caller() {
        let (listener, link) = serving();
        let path = file("big of é&.bin", 50 << 20);
        let asked = Instant::now();
        let mut answer = link.upload(path.clone(), None);
        assert!(asked.elapsed() < Duration::from_millis(100));
        assert!(answer.try_recv().unwrap().is_none(), "nothing was read yet");
        pairing(&listener);
        let (head, mut stream) = request(&listener);
        assert!(head.starts_with("post /upload?name=big%20of%20%c3%a9%26.bin "), "{head}");
        let port = listener.local_addr().unwrap().port();
        for line in ["cookie: poste_session=k\r\n".to_owned(), format!("origin: http://127.0.0.1:{port}\r\n"), format!("content-length: {}\r\n", 50 << 20)] {
            assert!(head.contains(&line), "{line} in {head}");
        }
        assert_eq!(std::io::copy(&mut (&mut stream).take(50 << 20), &mut std::io::sink()).unwrap(), 50 << 20);
        reply(stream, "200 OK", "", br#"{"id":"0123456789abcdef/big.bin","size":52428800}"#);
        assert_eq!(wait(answer), Ok(Uploaded { id: "0123456789abcdef/big.bin".into(), size: 52_428_800 }));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_that_vanished_says_so_and_nothing_is_sent() {
        let (listener, link) = serving();
        assert_eq!(wait(link.upload(std::env::temp_dir().join("snowkite-no-such-file"), None)), Err(Failure::Vanished));
        assert_eq!(wait(link.upload(std::env::temp_dir(), None)), Err(Failure::Vanished));
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
    }

    #[test]
    fn a_file_over_the_servers_limit_is_not_sent() {
        let (_, link) = serving();
        let path = file("huge.bin", MAX_UPLOAD_BYTES + 1);
        assert_eq!(wait(link.upload(path.clone(), None)), Err(Failure::TooBig));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// An app with a file in a folder of its own.
    fn app(name: &str, program: u64) -> PathBuf {
        let app = std::env::temp_dir().join(format!("snowkite-app-{}-{name}", std::process::id())).join("Hikes.app");
        let _ = std::fs::remove_dir_all(&app);
        std::fs::create_dir_all(app.join("fr.lproj")).unwrap();
        for file in ["Info.plist", "fr.lproj/a.strings"] {
            std::fs::write(app.join(file), "made up").unwrap();
        }
        File::create(app.join("Hikes")).unwrap().set_len(program).unwrap();
        app
    }

    /// is read whole, a folder giving its files a part at a time
    #[test]
    fn is_read_whole() {
        let app = app("whole", 3);
        #[cfg(unix)]
        std::os::unix::fs::symlink("..", app.join("loop")).unwrap();
        let mut files: Vec<_> = files_of(&app).unwrap().into_iter().map(|(path, _, size)| (path, size)).collect();
        files.sort();
        assert_eq!(files, [("Hikes.app/Hikes".to_owned(), 3), ("Hikes.app/Info.plist".to_owned(), 7), ("Hikes.app/fr.lproj/a.strings".to_owned(), 7)]);
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    /// A server that takes the files of an app: their addresses, or `refuses` them all.
    fn takes_apps(refuses: bool) -> (Link, std::sync::mpsc::Receiver<(String, u64)>) {
        let (listener, link) = serving();
        let (told, heard) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            pairing(&listener);
            loop {
                let (head, mut stream) = request(&listener);
                let told = told.clone();
                std::thread::spawn(move || {
                    let size = head.lines().find_map(|line| line.strip_prefix("content-length: ")).and_then(|size| size.parse().ok()).expect("its size");
                    let came = std::io::copy(&mut (&mut stream).take(size), &mut std::io::sink()).unwrap();
                    let _ = told.send((head.split(' ').nth(1).unwrap().to_owned(), came));
                    reply(stream, if refuses { "400 Bad Request" } else { "204 No Content" }, "", b"");
                });
            }
        });
        (link, heard)
    }

    #[test]
    fn an_app_of_1_gb_leaves_file_by_file_and_says_how_far_it_is() {
        let (link, heard) = takes_apps(false);
        let app = app("big", 100 << 20);
        for at in 0..9 {
            File::create(app.join(format!("asset-{at}"))).unwrap().set_len(100 << 20).unwrap();
        }
        let mut sent = link.send_app(app.clone());
        let (mut seen, end) = (vec![], Instant::now() + Duration::from_secs(60));
        let upload = loop {
            seen.extend(sent.share());
            if let Some(answer) = sent.answer.try_recv().unwrap() {
                break answer.unwrap();
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(seen.is_sorted() && seen.iter().any(|share| *share > 0.2 && *share < 0.8), "{seen:?}");
        assert_eq!(sent.share(), Some(1.0));
        assert!(upload.len() == 36 && upload.split('-').map(str::len).eq([8, 4, 4, 4, 12]), "{upload}");
        let all: Vec<_> = heard.try_iter().collect();
        assert_eq!((all.len(), all.iter().map(|(_, size)| size).sum::<u64>()), (12, (1000 << 20) + 14));
        assert!(all.iter().any(|(address, _)| *address == format!("/simulator-app?upload={upload}&name=hikes.app%2ffr.lproj%2fa.strings")), "{all:?}");
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    #[test]
    fn an_app_refused_too_big_or_gone_is_not_said_to_be_there() {
        let (link, heard) = takes_apps(true);
        let app = app("refused", 3);
        assert_eq!(wait_app(link.send_app(app.clone())), Err(Failure::Status(400)));
        assert!(heard.try_iter().count() <= 3);
        File::create(app.join("huge")).unwrap().set_len(MAX_UPLOAD_BYTES + 1).unwrap();
        assert_eq!(wait_app(link.send_app(app.clone())), Err(Failure::TooBig));
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
        assert_eq!(wait_app(link.send_app(app)), Err(Failure::Vanished));
    }

    /// Once one file is refused the others are cut: what their senders then meet is not what happened.
    #[test]
    fn an_app_with_one_file_refused_says_the_refusal_not_what_cut_the_others() {
        // each file in turn, so that every sender is once the refused one
        let names: Vec<_> = (0..SENT_AT_ONCE).map(|at| format!("asset-{at}")).collect();
        for refuses in &names {
            let (listener, link) = serving();
            let app = app("cut", 3);
            for file in ["Info.plist", "fr.lproj/a.strings", "Hikes"] {
                std::fs::remove_file(app.join(file)).unwrap();
            }
            for name in &names {
                File::create(app.join(name)).unwrap().set_len(16 << 20).unwrap();
            }
            let wanted = format!("{refuses} ");
            std::thread::spawn(move || {
                pairing(&listener);
                let (mut refused, mut others) = (None, vec![]);
                for _ in 0..SENT_AT_ONCE {
                    let (head, stream) = request(&listener);
                    if head.contains(&wanted) { refused = Some(stream) } else { others.push(stream) }
                }
                let mut refused = refused.expect("the refused file");
                std::io::copy(&mut (&mut refused).take(16 << 20), &mut std::io::sink()).unwrap();
                reply(refused, "400 Bad Request", "", b"");
                // read on only once the refusal was heard
                std::thread::sleep(Duration::from_millis(200));
                for mut other in others {
                    std::thread::spawn(move || std::io::copy(&mut other, &mut std::io::sink()));
                }
            });
            assert_eq!(wait_app(link.send_app(app.clone())), Err(Failure::Status(400)), "{refuses}");
            std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
        }
    }

    #[test]
    fn an_app_nobody_waits_for_stops_leaving() {
        let (listener, link) = serving();
        let app = app("left", 150 << 20);
        for file in ["Info.plist", "fr.lproj/a.strings"] {
            std::fs::remove_file(app.join(file)).unwrap();
        }
        let sent = link.send_app(app.clone());
        pairing(&listener);
        let (_, mut stream) = request(&listener);
        drop(sent);
        let came = std::io::copy(&mut stream, &mut std::io::sink()).unwrap_or(0);
        assert!(came < 150 << 20, "{came}");
        std::fs::remove_dir_all(app.parent().unwrap()).unwrap();
    }

    fn wait_app(mut sent: AppSent) -> Result<String, Failure> {
        futures::executor::block_on(&mut sent.answer).expect("an answer")
    }

    #[test]
    fn a_file_of_a_session_comes_whole() {
        let (listener, link) = serving();
        let answer = link.fetch("/attachments/a.png".into());
        pairing(&listener);
        let (head, stream) = request(&listener);
        assert!(head.starts_with("get /attachments/a.png ") && head.contains("cookie: poste_session=k\r\n"), "{head}");
        // more than the 10 MB the library stops at by itself
        reply(stream, "200 OK", "", &vec![7; 11 << 20]);
        assert_eq!(wait(answer).map(|bytes| bytes.len()), Ok(11 << 20));
    }

    /// A slow link takes what it takes: only a transfer where nothing moves is given up on.
    #[test]
    fn a_transfer_longer_than_the_limit_but_never_silent_goes_through() {
        let pause = SILENCE * 6 / 10;
        let (listener, link) = serving();
        let answer = link.fetch("/attachments/a.png".into());
        pairing(&listener);
        let mut stream = request(&listener).1.into_inner();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n").unwrap();
        for part in [b"one", b"two", b"end"] {
            std::thread::sleep(pause);
            stream.write_all(part).unwrap();
        }
        assert_eq!(wait(answer), Ok(b"onetwoend".to_vec()));

        let (listener, link) = serving();
        let path = file("slow.bin", 64 << 20);
        let answer = link.upload(path.clone(), None);
        pairing(&listener);
        let (_, mut stream) = request(&listener);
        for _ in 0..3 {
            std::thread::sleep(pause);
            std::io::copy(&mut (&mut stream).take(16 << 20), &mut std::io::sink()).unwrap();
        }
        std::io::copy(&mut (&mut stream).take(16 << 20), &mut std::io::sink()).unwrap();
        reply(stream, "200 OK", "", br#"{"id":"0123456789abcdef/slow.bin","size":67108864}"#);
        assert_eq!(wait(answer).map(|sent| sent.size), Ok(64 << 20));
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_server_gone_silent_is_given_up_on() {
        let (listener, link) = serving();
        let answer = link.fetch("/attachments/a.png".into());
        pairing(&listener);
        let mut stream = request(&listener).1.into_inner();
        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nhalf").unwrap();
        let asked = Instant::now();
        assert_eq!(wait(answer), Err(Failure::Unreachable));
        assert!(asked.elapsed() < SILENCE * 3);
        drop(stream);
    }

    #[test]
    fn what_the_server_says_no_to_is_told_apart() {
        for (status, failure) in [
            ("404 Not Found", Failure::NotFound),
            ("401 Unauthorized", Failure::Refused),
            ("403 Forbidden", Failure::Refused),
            ("413 Payload Too Large", Failure::TooBig),
            ("500 Oops", Failure::Status(500)),
            ("302 Found", Failure::Status(302)),
        ] {
            let (listener, link) = serving();
            let answer = link.fetch("/uploads/a".into());
            pairing(&listener);
            let (_, stream) = request(&listener);
            reply(stream, status, "Location: http://127.0.0.1:9/elsewhere\r\n", b"");
            assert_eq!(wait(answer), Err(failure), "{status}");
        }
    }

    #[test]
    fn a_server_that_is_not_there_or_cuts_the_answer_is_unreachable() {
        let (listener, link) = serving();
        let answer = link.fetch("/sounds/error.wav".into());
        pairing(&listener);
        let (_, stream) = request(&listener);
        write!(stream.into_inner(), "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nhalf").unwrap();
        assert_eq!(wait(answer), Err(Failure::Unreachable));
        drop(listener);
        assert_eq!(wait(link.fetch("/sounds/error.wav".into())), Err(Failure::Unreachable));
    }

    /// The page's addresses (src/state/files.ts, src/command/Feed.tsx, src/command/Pictures.tsx), a machine's through this computer.
    #[test]
    fn addresses_are_the_pages() {
        assert_eq!(attachment("s1", "ab.png"), "/attachments/ab.png");
        assert_eq!(download("s1", "ab.png", "my shot?.png"), "/attachments/ab.png?name=my%20shot%3F.png");
        assert_eq!(uploaded("s1", "0123456789abcdef/a b#.txt"), "/uploads/0123456789abcdef/a%20b%23.txt");
        assert_eq!(preview("abcd1234_s1", "out dir/é.png", 3), "/machines/abcd1234/files/abcd1234_s1/out%20dir/%C3%A9.png?v=3");
        assert_eq!(attachment("abcd1234_s1", "ab.png"), "/machines/abcd1234/attachments/ab.png");
    }

    #[test]
    fn the_icon_of_an_app_is_asked_for_by_its_identifier() {
        assert_eq!(app_icon("a", "com.apple.TextEdit"), "/computer/a/icon?app=com.apple.TextEdit");
        assert_eq!(app_icon("a/..", "x&app=y #"), "/computer/a%2F../icon?app=x%26app%3Dy%20%23");
    }
}
