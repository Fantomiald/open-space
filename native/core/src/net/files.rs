//! What goes over HTTP, with the cookie of the pair link: uploads, attachments, pictures, sounds, the files of a
//! session. Each call works on a thread of its own and answers later.

use std::fs::File;
use std::path::PathBuf;
use std::time::Duration;

use futures::channel::oneshot;
use serde::Deserialize;
use ureq::http::Response;
use ureq::{Agent, Body};

use super::link::{Link, Trouble};

/// The largest file the server takes (MAX_UPLOAD_BYTES, server/uploads.ts), and the largest one read back.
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
            Trouble::Unreachable => Failure::Unreachable,
        })?;
        let wait = Some(Duration::from_secs(120));
        // never through a proxy of the environment, nor to where a redirect says: the cookie goes to the server only
        let config = Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_send_body(wait)
            .timeout_recv_response(wait)
            .timeout_recv_body(wait);
        Ok((config.build().new_agent(), cookie))
    }
}

fn read(answer: Result<Response<Body>, ureq::Error>) -> Result<Vec<u8>, Failure> {
    let mut answer = answer.map_err(|_| Failure::Unreachable)?;
    match answer.status().as_u16() {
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
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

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
        let folder = std::env::temp_dir().join(format!("atrium-files-{}-{name}", std::process::id()));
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
        assert_eq!(wait(link.upload(std::env::temp_dir().join("atrium-no-such-file"), None)), Err(Failure::Vanished));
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
