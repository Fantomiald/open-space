//! The program from outside: its HTTP side with a stand-in that hears, and what it does without a model.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

/// Not a test: the process the others start. It "hears" the rate and the samples it was given, fails on speech that
/// begins silent, and never ends on speech that begins loud. Ending it must run no clean up of the C++ kind: the
/// engine's, under a thread that loads or hears, crashes.
#[test]
#[ignore = "the stand-in the other tests start"]
fn stand_in() {
    #[cfg(unix)]
    {
        extern "C" fn crash() {
            std::process::abort();
        }
        // SAFETY: a plain function, registered before anything else runs
        unsafe { libc::atexit(crash) };
    }
    snowkite_dictation::end_with_stdin();
    snowkite_dictation::run(|rate, samples| match samples {
        [0.0, ..] => None,
        [first, ..] if first.abs() > 0.99 => loop {
            std::thread::sleep(Duration::from_secs(1));
        },
        _ => Some(format!("{rate} {} {:?}", samples.len(), &samples[..2])),
    })
    .unwrap();
}

struct Program {
    child: Child,
    stdin: Option<ChildStdin>,
    host: String,
    path: String,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn start() -> Program {
    let mut child =
        Command::new(std::env::current_exe().unwrap()).args(["stand_in", "--exact", "--ignored", "--nocapture"]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let stdin = child.stdin.take();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    // the test runner writes lines of its own around it
    let line = lines.find_map(|line| line.unwrap().split_once('{').map(|(_, rest)| format!("{{{rest}"))).expect("an address");
    let said: serde_json::Value = serde_json::from_str(&line).unwrap();
    let address = said["address"].as_str().unwrap().strip_prefix("http://").unwrap().to_owned();
    let (host, path) = address.split_once('/').unwrap();
    // read on, so that the runner's last lines find a reader
    std::thread::spawn(move || lines.for_each(drop));
    Program { child, stdin, host: host.to_owned(), path: format!("/{path}") }
}

fn send(program: &Program, method: &str, path: &str, kind: &str, body: &[u8]) -> TcpStream {
    let mut stream = TcpStream::connect(&program.host).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let head = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", program.host, body.len());
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    stream
}

/// The status and the body of the answer.
fn ask(program: &Program, method: &str, path: &str, kind: &str, body: &[u8]) -> (u16, String) {
    let mut answer = String::new();
    send(program, method, path, kind, body).read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    (status, answer.split_once("\r\n\r\n").unwrap().1.to_owned())
}

const SPEECH: &str = "audio/l16;rate=16000";

/// 10 ms of speech that begins with `first`, the shortest the engine is given.
fn speech(first: &[u8]) -> Vec<u8> {
    let mut bytes = first.to_vec();
    bytes.resize(320, 0);
    bytes
}

#[test]
fn raw_speech_posted_at_its_address_is_heard() {
    let program = start();
    assert!(program.host.starts_with("127.0.0.1:"), "{}", program.host);
    // 24 random bytes
    assert_eq!(program.path.len(), 1 + 48, "{}", program.path);
    // 16 384 and -32 768, little end first; the byte left over is dropped
    let mut bytes = speech(&[0x00, 0x40, 0x00, 0x80]);
    bytes.push(0x07);
    let (status, body) = ask(&program, "POST", &program.path, SPEECH, &bytes);
    assert_eq!((status, body.as_str()), (200, r#"{"text":"16000 160 [0.5, -1.0]"}"#));
}

#[test]
fn anything_else_is_not_found() {
    let program = start();
    let path = program.path.as_str();
    for (method, path, kind) in [
        ("POST", "/", SPEECH),
        ("POST", &path[..path.len() - 1], SPEECH),
        ("GET", path, SPEECH),
        ("POST", path, "audio/wav"),
        ("POST", path, "audio/l16"),
        ("POST", path, "audio/l16;rate=+16000"),
        ("POST", path, "audio/l16;rate=800"),
        ("POST", path, "audio/l16;rate=1234567"),
    ] {
        assert_eq!(ask(&program, method, path, kind, &[0, 0]).0, 404, "{method} {path} {kind}");
    }
}

#[test]
fn what_the_engine_cannot_hear_is_an_error_and_the_program_goes_on() {
    let program = start();
    assert_eq!(ask(&program, "POST", &program.path, SPEECH, &speech(&[0, 0])).0, 500);
    assert_eq!(ask(&program, "POST", &program.path, SPEECH, &speech(&[0, 1])).0, 200);
}

// the engine dies of a recording of a few samples: 10 ms of sound holds no word
#[test]
fn less_than_ten_milliseconds_holds_nothing_and_never_reaches_the_engine() {
    let program = start();
    for (kind, bytes) in [(SPEECH, 0), (SPEECH, 1), (SPEECH, 318), ("audio/l16;rate=48000", 958)] {
        // silent: the stand-in would fail on it
        let (status, body) = ask(&program, "POST", &program.path, kind, &vec![0; bytes]);
        assert_eq!((status, body.as_str()), (200, r#"{"text":""}"#), "{kind} {bytes}");
    }
}

/// Waits for the program to end, and gives its code.
fn ended(child: &mut Child) -> Option<i32> {
    let limit = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status.code();
        }
        assert!(Instant::now() < limit, "still running");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_end_of_stdin_ends_it_even_while_it_hears() {
    let mut program = start();
    let _hearing = send(&program, "POST", &program.path, SPEECH, &speech(&[0xff, 0x7f]));
    // long enough for the stand-in to be deep in it
    let mut hearing = send(&program, "POST", &program.path, SPEECH, &speech(&[0x00, 0x80]));
    hearing.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    assert!(hearing.read(&mut [0; 1]).is_err(), "it answered");
    drop(program.stdin.take());
    assert_eq!(ended(&mut program.child), Some(0));
}

#[test]
fn without_a_model_it_ends_before_it_gives_any_address() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_snowkite-dictation"))
        .env("DICTATION_MODEL", "no-such-folder")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // held open: its end is another way out
    let _stdin = child.stdin.take();
    assert_eq!(ended(&mut child), Some(1));
    let (mut out, mut err) = (String::new(), String::new());
    child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    assert_eq!(out, "");
    assert!(err.contains("no-such-folder"), "{err}");
}
