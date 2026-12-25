//! Dictation with a made-up microphone, never the real one, and a stand-in server.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use atrium_core::net::link::{Link, News};
use atrium_core::protocol;
use atrium_core::words::t;
use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, FakeMicrophone, Key, KeyEvent, MicPermission, Mods, Runtime, col};
use serde_json::{Value, json};

use super::busy;
use crate::screens::composer::r#box::MessageBox;
use crate::testing::nowhere;
use crate::{Atrium, Panel};

/// The box of the first session shown, which draws the note above its field and the microphone among its tools.
fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    crate::theme::dress(app, cx);
    let Some(id) = app.state.opened() else { return col() };
    col().w_full().h_full().key(format!("s-{id}")).child(MessageBox::of(app, id, cx))
}

struct Desk {
    rt: Runtime<Atrium>,
}

impl Desk {
    fn new(microphone: FakeMicrophone, link: Option<Link>) -> Self {
        microphone.install();
        let (outbox, _news) = nowhere();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Atrium>::without_init("Dictation", (700.0, 300.0), view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        let app = crate::theme::dressed(Atrium::new(outbox, news, link, None), |atrium| spec.with_state(atrium));
        let mut desk = Self { rt: app.headless_runtime((700.0, 300.0), Env { system_dark: true, scale: 1.0 }) };
        desk.rt.frame(0.0);
        let session = |id: &str, state: &str| json!({ "id": id, "name": id, "title": null, "state": state });
        desk.hears(&json!({ "t": "hello", "sessions": [session("a", "work"), session("b", "wait")] }));
        desk
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.pass(0.05);
    }

    /// Time goes by, at 60 frames a second.
    fn pass(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn at(&self, key: &str) -> (f32, f32) {
        self.rt.find(key).unwrap_or_else(|| panic!("no {key}"))
    }

    fn down(&mut self, key: &str) {
        let (x, y) = self.at(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.pass(0.05);
    }

    fn up(&mut self) {
        let (x, y) = self.rt.pointer().expect("a pointer");
        self.rt.pointer_up(x, y);
        self.pass(0.05);
    }

    fn click(&mut self, key: &str) {
        self.down(key);
        self.up();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::NONE });
        self.pass(0.05);
    }

    /// Frames until `done`, for what comes from another thread.
    fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(self) {
            assert!(Instant::now() < end, "nothing came");
            std::thread::sleep(Duration::from_millis(5));
            self.pass(1.0 / 60.0);
        }
    }

    /// The path of what has the keyboard.
    fn focused(&mut self) -> String {
        let mut path = String::new();
        self.rt.update(|_, tx| path = tx.focused_path().unwrap_or_default().to_owned());
        path
    }

    fn has(&self, name: &str) -> bool {
        self.rt.accessibility_json().to_string().contains(name)
    }

    fn busy(&self) -> bool {
        busy(&self.rt.state, "a")
    }

    /// What the box was given, taken out of it.
    fn heard(&mut self) -> Option<String> {
        self.pass(0.05);
        let words = self.rt.state.message_box.text("a").to_owned();
        self.rt.state.message_box.clear("a");
        (!words.is_empty()).then_some(words)
    }
}

/// What the server was sent: the head of the request, and the sound.
type Sent = Receiver<(String, Vec<u8>)>;

/// A stand-in server: it pairs, then answers each sound as told, or never while it is told nothing.
fn serving() -> (Link, Sent, Sender<(&'static str, &'static str)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
    let (keep, sent) = channel();
    let (tell, told) = channel::<(&str, &str)>();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = BufReader::new(stream.unwrap());
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") && stream.read_line(&mut head).unwrap() > 0 {}
            if head.starts_with("GET /pair") {
                write!(stream.into_inner(), "HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            let head = head.to_lowercase();
            let length = head.lines().find_map(|line| line.strip_prefix("content-length: ")).expect("the server refuses a sound without its length").parse().unwrap();
            let mut sound = vec![0; length];
            stream.read_exact(&mut sound).unwrap();
            let _ = keep.send((head, sound));
            // the test ended: nothing more to say
            let Ok((status, body)) = told.recv() else { return };
            let _ = write!(stream.into_inner(), "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (link, sent, tell)
}

fn speaking() -> FakeMicrophone {
    FakeMicrophone::sine(440.0, 0.5)
}

/// Seconds of sound in a mono WAV of 16 bits.
fn seconds(wav: &[u8]) -> f64 {
    assert_eq!((&wav[..4], &wav[8..12]), (&b"RIFF"[..], &b"WAVE"[..]));
    (wav.len() - 44) as f64 / f64::from(2 * u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]))
}

fn sound(sent: &Sent) -> (String, Vec<u8>) {
    sent.recv_timeout(Duration::from_secs(10)).expect("a sound")
}

#[test]
fn a_click_records_until_the_check_and_gives_the_words() {
    let (link, sent, tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.click("dictate-a");
    assert!(desk.busy());
    desk.pass(2.0);
    assert!(desk.has(&(t().composer.composer.dictating)("0:02")), "the time goes on");
    desk.click("dictate-stop-a");
    assert!(desk.has(t().composer.composer.transcribing));
    let (head, wav) = sound(&sent);
    assert!(head.starts_with(&format!("post /transcribe?locale={} ", atrium_core::words::locale().to_lowercase())), "{head}");
    assert!(head.contains("cookie: poste_session=k\r\n") && head.contains("origin: http://127.0.0.1:"), "{head}");
    assert!((seconds(&wav) - 2.1).abs() < 0.2, "{}", seconds(&wav));
    tell.send(("200 OK", r#"{"text":" bonjour "}"#)).unwrap();
    desk.until(|desk| !desk.busy());
    assert_eq!(desk.heard().as_deref(), Some("bonjour"));
    assert_eq!(desk.heard(), None, "given once");
    assert!(desk.focused().ends_with("message"), "the keyboard is in the message");
}

#[test]
fn held_it_records_until_it_is_let_go() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.down("dictate-a");
    assert!(!desk.has(t().composer.composer.dictate_release), "not held yet");
    desk.pass(1.0);
    assert!(desk.has(t().composer.composer.dictate_release));
    // let go away from the button
    desk.rt.pointer_move(400.0, 10.0);
    desk.up();
    assert!(desk.has(t().composer.composer.transcribing));
    assert!((seconds(&sound(&sent).1) - 1.0).abs() < 0.2);
}

#[test]
fn escape_gives_it_up_and_nothing_else() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    // the keyboard in the message, and the session at work: neither takes this Escape
    desk.click("message");
    desk.click("dictate-a");
    desk.pass(0.5);
    let (outbox, _, left) = atrium_core::net::link::Outbox::kept();
    desk.rt.state.outbox = outbox;
    desk.key(Key::Escape);
    assert!(!desk.busy());
    assert!(left.try_recv().is_err(), "the session was interrupted");
    desk.pass(0.5);
    assert!(sent.try_recv().is_err());
    // the next one is the session's again
    desk.key(Key::Escape);
    assert!(left.try_recv().is_ok_and(|message| message.contains("interrupt")));
}

#[test]
fn escape_while_held_gives_it_up_and_letting_go_starts_nothing() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.down("dictate-a");
    desk.pass(1.0);
    desk.key(Key::Escape);
    assert!(!desk.busy());
    desk.up();
    assert!(!desk.busy());
    assert!(sent.try_recv().is_err());
}

#[test]
fn the_cross_gives_it_up_while_it_listens_and_while_it_transcribes() {
    let (link, sent, tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.click("dictate-a");
    desk.click("dictate-cancel-a");
    assert!(!desk.busy());
    desk.click("dictate-a");
    desk.pass(0.5);
    desk.click("dictate-stop-a");
    sound(&sent);
    desk.click("dictate-cancel-a");
    assert!(!desk.busy());
    // the answer comes all the same: nobody waits for it
    tell.send(("200 OK", r#"{"text":"late"}"#)).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    desk.pass(0.5);
    assert_eq!(desk.heard(), None);
}

#[test]
fn after_five_minutes_it_transcribes_by_itself() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.click("dictate-a");
    for _ in 0..299 {
        desk.rt.frame(1.0);
    }
    assert!(desk.has(&(t().composer.composer.dictating)("4:59")));
    desk.rt.frame(1.0);
    desk.pass(0.2);
    assert!(desk.has(t().composer.composer.transcribing));
    assert!((seconds(&sound(&sent).1) - 300.0).abs() < 1.5);
}

#[test]
fn nothing_heard_is_said_for_a_moment() {
    let (link, _sent, tell) = serving();
    tell.send(("200 OK", r#"{"text":"  "}"#)).unwrap();
    let mut desk = Desk::new(FakeMicrophone::silence(), Some(link));
    desk.click("dictate-a");
    desk.pass(0.5);
    desk.click("dictate-stop-a");
    desk.until(|desk| !desk.busy());
    assert!(desk.has(t().composer.composer.dictation_empty));
    assert_eq!(desk.heard(), None);
    desk.pass(4.2);
    assert!(!desk.has(t().composer.composer.dictation_empty));
}

#[test]
fn a_refused_microphone_is_said_until_it_is_hidden() {
    let refused = FakeMicrophone::default().permission(MicPermission::Undetermined).answers(MicPermission::Denied);
    let mut desk = Desk::new(refused, None);
    desk.click("dictate-a");
    assert!(!desk.busy());
    assert!(desk.has(t().composer.composer.dictation_denied));
    desk.pass(6.0);
    assert!(desk.has(t().composer.composer.dictation_denied));
    desk.click("dictate-hide-a");
    assert!(!desk.has(t().composer.composer.dictation_denied));
}

#[test]
fn a_missing_tool_is_named_with_its_command() {
    let (link, _sent, tell) = serving();
    tell.send(("503 Service Unavailable", r#"{"missing":["ffmpeg","yap"]}"#)).unwrap();
    let mut desk = Desk::new(speaking(), Some(link));
    let clipboard = rune::clipboard::memory();
    desk.rt.use_clipboard(&clipboard);
    desk.click("dictate-a");
    desk.pass(0.5);
    desk.click("dictate-stop-a");
    desk.until(|desk| !desk.busy());
    assert!(desk.has(&(t().composer.composer.dictation_unavailable)(&["ffmpeg".into(), "yap".into()])));
    assert!(desk.has("brew install ffmpeg yap"));
    desk.click("dictate-copy-a");
    assert_eq!(*clipboard.text().unwrap(), *"brew install ffmpeg yap");
    assert!(desk.has(t().composer.composer.dictation_copied));
}

#[test]
fn a_sound_the_server_could_not_take_is_kept_and_sent_again() {
    let (link, sent, tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.click("dictate-a");
    desk.pass(1.0);
    desk.click("dictate-stop-a");
    let (_, first) = sound(&sent);
    tell.send(("500 Internal Server Error", "")).unwrap();
    desk.until(|desk| !desk.busy());
    assert!(desk.has(t().composer.composer.dictation_failed));
    desk.click("dictate-retry-a");
    assert!(desk.busy() && !desk.has(t().composer.composer.dictation_failed));
    assert_eq!(sound(&sent).1, first);
    tell.send(("200 OK", r#"{"text":"at last"}"#)).unwrap();
    desk.until(|desk| !desk.busy());
    assert_eq!(desk.heard().as_deref(), Some("at last"));
}

#[test]
fn with_no_server_the_sound_is_kept() {
    let mut desk = Desk::new(speaking(), None);
    desk.click("dictate-a");
    desk.pass(0.5);
    desk.click("dictate-stop-a");
    desk.until(|desk| !desk.busy());
    assert!(desk.has(t().composer.composer.dictation_failed));
    assert!(desk.has(t().composer.composer.dictation_retry));
}

#[test]
fn a_microphone_unplugged_gives_what_it_heard() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking().unplug_after(1.0), Some(link));
    desk.click("dictate-a");
    desk.pass(1.5);
    assert!(desk.has(t().composer.composer.transcribing));
    assert!((seconds(&sound(&sent).1) - 1.0).abs() < 0.1);
}

#[test]
fn from_the_keyboard_enter_starts_and_stops() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.rt.update(|_, tx| tx.focus("dictate-a", true));
    desk.pass(0.1);
    desk.key(Key::Enter);
    desk.pass(1.0);
    assert!(desk.busy());
    assert!(desk.focused().ends_with("dictate-stop-a"), "{}", desk.focused());
    desk.key(Key::Enter);
    assert!((seconds(&sound(&sent).1) - 1.1).abs() < 0.2);
}

#[test]
fn a_box_that_goes_closes_the_microphone() {
    let (link, sent, _tell) = serving();
    let mut desk = Desk::new(speaking(), Some(link));
    desk.click("dictate-a");
    desk.pass(0.5);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.select(Some("b"))));
    desk.pass(0.2);
    assert!(!desk.busy());
    assert!(sent.try_recv().is_err());
}

#[test]
fn what_is_heard_for_the_room_of_a_pipeline_goes_in_its_own_field() {
    let mut desk = Desk::new(speaking(), None);
    let run = json!({ "id": "r1", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "a", "feed": [], "members": [] });
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    desk.rt.state.dictation.heard.insert("run:r1".into(), "bonjour".into());
    desk.rt.state.dictation.heard.insert("gone".into(), "nobody".into());
    // another session shows meanwhile
    desk.rt.update(|app, tx| {
        app.show("b", tx);
        app.show("a", tx);
    });
    desk.pass(0.05);
    let boxes = &desk.rt.state.message_box;
    assert_eq!((boxes.text("run:r1"), boxes.text("a"), boxes.text("b"), boxes.text("gone")), ("bonjour", "", "", ""));
}
