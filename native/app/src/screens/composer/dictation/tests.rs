//! Dictation with a made-up microphone, never the real one, and a stand-in server.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, col, row};
use serde_json::{Value, json};
use snowkite_core::net::link::{Link, News, Outbox};
use snowkite_core::protocol;
use snowkite_core::state::desk::{PanelView, View};
use snowkite_core::state::layout::out::OutTarget;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::words::t;

use super::busy;
use crate::desktop::input::{Trouble, device};
use crate::screens::composer::r#box::MessageBox;
use crate::testing::nowhere;
use crate::{Panel, Snowkite};

mod fields;

const READY: &str = r#"{"state":"ready"}"#;
const MISSING: &str = r#"{"state":"missing","total":671607441,"canInstall":true}"#;

/// The boxes of both sessions, each with the note above its field and the microphone among its tools.
fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::theme::dress(app, cx);
    let shown = app.state.desk.held().to_vec();
    row().w_full().h_full().children(shown.into_iter().map(|id| col().w_frac(0.5).h_full().key(format!("s-{id}")).child(MessageBox::of(app, &id, cx))))
}

struct Desk {
    rt: Runtime<Snowkite>,
    server: Server,
    /// how loud one speaks
    level: f32,
}

/// What the stand-in server was asked.
struct Asked {
    head: String,
    sound: Vec<u8>,
    answer: Sender<(&'static str, String)>,
}

impl Asked {
    fn says(&self, text: &str) {
        self.answer.send(("200 OK", json!({ "text": text }).to_string())).unwrap();
    }

    fn fails(&self, status: &'static str) {
        self.answer.send((status, String::new())).unwrap();
    }

    fn seconds(&self) -> f64 {
        self.sound.len() as f64 / 2.0 / 16_000.0
    }
}

struct Server {
    link: Option<Link>,
    heard: Receiver<Asked>,
    /// what it says of its model; empty, it does not answer
    model: Arc<Mutex<String>>,
    /// what was asked of the model, "GET /dictation/model" first
    calls: Arc<Mutex<Vec<String>>>,
}

fn answer(stream: TcpStream, hears: &Sender<Asked>, model: &Mutex<String>, calls: &Mutex<Vec<String>>) {
    let mut stream = BufReader::new(stream);
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") && stream.read_line(&mut head).unwrap() > 0 {}
    let asked = head.split(" HTTP").next().unwrap_or_default().to_owned();
    let says = |stream: BufReader<TcpStream>, status: &str, more: &str, body: &str| {
        let _ = write!(stream.into_inner(), "HTTP/1.1 {status}\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    };
    if asked.starts_with("GET /pair") {
        return says(stream, "303 See Other", "Set-Cookie: poste_session=k\r\n", "");
    }
    let head = head.to_lowercase();
    assert!(head.contains("cookie: poste_session=k\r\n") && head.contains("origin: http://127.0.0.1:"), "{head}");
    if asked != "POST /transcribe" {
        // an empty body in chunks leaves bytes nobody reads here: the connection is reset, now and then with the answer in it
        assert!(!head.contains("transfer-encoding"), "a request with no body says so, as the page's does: {head}");
        calls.lock().unwrap().push(asked);
        let model = model.lock().unwrap().clone();
        return if model.is_empty() { says(stream, "500 Internal Server Error", "", "") } else { says(stream, "200 OK", "", &model) };
    }
    let length = head.lines().find_map(|line| line.strip_prefix("content-length: ")).expect("the server refuses a sound without its length").parse().unwrap();
    let mut sound = vec![0; length];
    stream.read_exact(&mut sound).unwrap();
    let (tell, told) = channel();
    let _ = hears.send(Asked { head, sound, answer: tell });
    // the test ended: nothing more to say
    if let Ok((status, body)) = told.recv() {
        says(stream, status, "", &body);
    }
}

impl Server {
    fn new(model: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let (hears, heard) = channel();
        let (model, calls) = (Arc::new(Mutex::new(model.to_owned())), Arc::default());
        let (says, asked) = (Arc::clone(&model), Arc::clone(&calls));
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (hears, says, asked) = (hears.clone(), Arc::clone(&says), Arc::clone(&asked));
                std::thread::spawn(move || answer(stream.unwrap(), &hears, &says, &asked));
            }
        });
        Self { link: Some(link), heard, model, calls }
    }

    fn becomes(&self, model: &str) {
        model.clone_into(&mut self.model.lock().unwrap());
    }

    fn called(&self, call: &str) -> bool {
        self.calls.lock().unwrap().iter().any(|asked| asked == call)
    }
}

impl Desk {
    fn new() -> Self {
        Self::on(Server::new(READY))
    }

    fn on(server: Server) -> Self {
        let (outbox, _news) = nowhere();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Snowkite>::without_init("Dictation", (1200.0, 300.0), view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        let link = server.link.clone();
        let app =
            crate::theme::dressed(Snowkite::new(outbox, news, link, None), |snowkite| spec.with_state(snowkite).on_key_capture(super::capture).on_close(super::window_closed));
        let mut desk = Self { rt: app.headless_runtime((1200.0, 300.0), Env { system_dark: true, scale: 1.0 }), server, level: 0.2 };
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

    fn frame(&mut self) {
        // 60 a second, of 16 000 samples
        let sound: Vec<f32> = (0..267).map(|at| if at % 2 == 0 { self.level } else { -self.level }).collect();
        for microphone in device::opened() {
            microphone.push_samples(&sound);
        }
        self.rt.frame(1.0 / 60.0);
    }

    /// Time goes by, at 60 frames a second.
    fn pass(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.frame();
        }
    }

    /// Someone speaks, then pauses long enough for a piece to be sent.
    fn speak(&mut self, seconds: f64) {
        self.level = 0.2;
        self.pass(seconds);
        self.level = 0.0;
        self.pass(0.7);
        self.level = 0.2;
    }

    /// Both sessions side by side.
    fn both(&mut self) {
        self.rt.update(|app, tx| {
            app.show("a", tx);
            app.show_beside("b", tx);
        });
        self.pass(0.1);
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

    /// Once the box moves no more, as a hand would: a note that opens hides its buttons at first.
    fn click(&mut self, key: &str) {
        let mut seen = String::new();
        for _ in 0..60 {
            let now = self.rt.accessibility_json().to_string();
            if now == seen {
                break;
            }
            seen = now;
            self.frame();
        }
        self.down(key);
        self.up();
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.pass(0.05);
    }

    fn key(&mut self, key: Key) {
        self.press(key, Mods::NONE);
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    /// Frames until `done`, for what comes from another thread.
    fn until(&mut self, mut done: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(Instant::now() < end, "nothing came: {}", self.rt.accessibility_json());
            std::thread::sleep(Duration::from_millis(2));
            self.rt.frame(1.0 / 60.0);
        }
    }

    /// Clicks the microphone, until it listens.
    fn dictate(&mut self) {
        self.click("dictate-a");
        self.until(|_| device::any_open());
        self.pass(0.05);
    }

    fn sound(&mut self) -> Asked {
        let mut asked = None;
        self.until(|desk| {
            asked = desk.server.heard.try_recv().ok();
            asked.is_some()
        });
        asked.unwrap()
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

    fn text(&self) -> &str {
        self.rt.state.message_box.text("a")
    }

    fn written(&mut self, words: &str) {
        self.until(|desk| desk.text() == words);
    }

    /// The end of a dictation: nothing goes on, and the microphone is closed.
    fn over(&mut self) {
        self.until(|desk| !desk.busy());
        assert!(!device::any_open(), "the microphone is left open");
    }

    /// What leaves for the server of sessions from now on.
    fn leaving(&mut self) -> Receiver<String> {
        let (outbox, _, left) = Outbox::kept();
        self.rt.state.outbox = outbox;
        left
    }
}

fn mod_enter() -> Mods {
    Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), ..Mods::NONE }
}

#[test]
fn a_click_records_until_the_check_and_writes_the_words() {
    let mut desk = Desk::new();
    desk.dictate();
    assert!(desk.busy());
    desk.pass(2.0);
    assert!(desk.has(&(t().composer.composer.dictating)("0:02")), "the time goes on");
    desk.click("dictate-stop-a");
    assert!(desk.has(t().composer.composer.transcribing));
    let asked = desk.sound();
    assert!(asked.head.starts_with("post /transcribe http"), "{}", asked.head);
    assert!(asked.head.contains("content-type: audio/l16;rate=16000\r\n"), "{}", asked.head);
    // with the end of the last word
    assert!((asked.seconds() - 2.3).abs() < 0.25, "{}", asked.seconds());
    let loudest = asked.sound.chunks(2).map(|bytes| i16::from_le_bytes([bytes[0], bytes[1]])).max();
    assert_eq!(loudest, Some(6553), "as it was said");
    asked.says(" bonjour ");
    desk.written("bonjour");
    desk.over();
    desk.pass(0.1);
    assert!(desk.focused().ends_with("message"), "the keyboard is in the message");
    assert!(desk.server.called("GET /dictation/model") && desk.server.called("POST /dictation/warm"));
}

#[test]
fn three_pieces_answered_out_of_order_are_written_in_order_at_the_caret() {
    let mut desk = Desk::new();
    desk.click("message");
    desk.types("Salut toi");
    for _ in 0.." toi".len() {
        desk.key(Key::Left);
    }
    desk.dictate();
    desk.speak(12.0);
    let first = desk.sound();
    desk.speak(12.0);
    let second = desk.sound();
    desk.speak(12.0);
    let third = desk.sound();
    third.says("et vous");
    second.says("à tous,");
    desk.pass(0.3);
    assert_eq!(desk.text(), "Salut toi", "the first is waited for");
    first.says("à toutes,");
    desk.written("Salut à toutes, à tous, et vous toi");
    // typed meanwhile, where the caret is left: before the words it writes
    desk.key(Key::Home);
    desk.types("Oh ");
    assert_eq!(desk.text(), "Oh Salut à toutes, à tous, et vous toi");
    desk.speak(5.0);
    desk.sound().says("enfin");
    desk.written("Oh Salut à toutes, à tous, et vous enfin toi");
    desk.level = 0.0;
    desk.types("là ");
    assert_eq!(desk.text(), "Oh là Salut à toutes, à tous, et vous enfin toi", "the caret stays with the one who types");
    desk.click("dictate-stop-a");
    desk.over();
    assert_eq!(desk.text(), "Oh là Salut à toutes, à tous, et vous enfin toi");
}

#[test]
fn a_piece_refused_is_asked_again_once_then_kept() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.speak(16.0);
    let first = desk.sound();
    let length = first.seconds();
    first.fails("500 Internal Server Error");
    desk.speak(16.0);
    desk.level = 0.0;
    desk.sound().says("deux");
    desk.pass(0.3);
    assert!(!desk.has(t().composer.composer.dictation_failed), "said at the end only");
    desk.click("dictate-stop-a");
    let again = desk.sound();
    assert_eq!(again.seconds(), length);
    again.fails("500 Internal Server Error");
    desk.over();
    assert!(desk.has(t().composer.composer.dictation_failed));
    desk.click("dictate-retry-a");
    assert!(desk.busy() && !desk.has(t().composer.composer.dictation_failed));
    desk.sound().says("un");
    desk.written("un deux");
    desk.over();
    assert!(desk.server.heard.try_recv().is_err(), "what was heard is not sent again");
}

#[test]
fn a_short_one_is_heard_whole_at_the_end() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.speak(5.0);
    desk.sound().says("Je veux que.");
    desk.written("Je veux que.");
    desk.pass(2.0);
    desk.key(Key::Enter);
    let whole = desk.sound();
    assert!((whole.seconds() - 7.9).abs() < 0.3, "{}", whole.seconds());
    whole.says("Je veux que tu viennes.");
    desk.written("Je veux que tu viennes.");
    desk.over();
}

#[test]
fn cancelled_after_five_seconds_it_is_taken_back() {
    let mut desk = Desk::new();
    desk.click("message");
    desk.types("Bon");
    desk.dictate();
    desk.speak(4.5);
    desk.sound().says("jour");
    desk.written("Bon jour");
    desk.key(Key::Escape);
    desk.over();
    assert_eq!(desk.text(), "Bon", "the field is given back");
    assert!(desk.has(t().composer.composer.dictation_cancelled));
    desk.types(",");
    desk.click("dictate-recover-a");
    desk.sound().says("jour");
    desk.written("Bon, jour");
    desk.over();
    // in time only
    desk.dictate();
    desk.pass(5.0);
    desk.key(Key::Escape);
    desk.pass(8.2);
    assert!(!desk.has(t().composer.composer.dictation_cancelled));
    // a word or two are not worth it
    desk.dictate();
    desk.pass(1.0);
    desk.key(Key::Escape);
    desk.over();
    assert!(!desk.has(t().composer.composer.dictation_cancelled));
}

#[test]
fn a_microphone_refused_or_absent_is_said_until_it_is_hidden() {
    for (trouble, words) in [(Trouble::Refused, t().composer.composer.dictation_denied), (Trouble::Absent, t().composer.composer.dictation_absent)] {
        device::fails(Some(trouble));
        let mut desk = Desk::new();
        desk.click("dictate-a");
        desk.until(|desk| desk.has(words));
        desk.over();
        desk.pass(9.0);
        assert!(desk.has(words));
        desk.click("dictate-hide-a");
        assert!(!desk.has(words));
    }
    device::fails(Some(Trouble::Failed));
    let mut desk = Desk::new();
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.dictation_failed));
    // nothing was said: it starts again
    device::fails(None);
    desk.click("dictate-retry-a");
    desk.until(|_| device::any_open());
}

#[test]
fn a_microphone_unplugged_writes_what_it_heard() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(1.0);
    device::opened()[0].disconnect("unplugged");
    desk.pass(0.05);
    assert!(desk.has(t().composer.composer.transcribing));
    let asked = desk.sound();
    assert!((asked.seconds() - 1.1).abs() < 0.2, "{}", asked.seconds());
    asked.says("bonjour");
    desk.written("bonjour");
    desk.over();
}

#[test]
fn a_silence_is_said_for_a_moment_and_never_sent() {
    let mut desk = Desk::new();
    desk.level = 0.0;
    desk.dictate();
    desk.pass(6.0);
    desk.click("dictate-stop-a");
    desk.over();
    assert!(desk.has(t().composer.composer.dictation_empty));
    assert!(desk.server.heard.try_recv().is_err() && desk.text().is_empty());
    desk.pass(4.2);
    assert!(!desk.has(t().composer.composer.dictation_empty));
}

#[test]
fn nothing_understood_is_said_and_nothing_is_sent() {
    let mut desk = Desk::new();
    let left = desk.leaving();
    desk.dictate();
    desk.pass(1.0);
    desk.click("dictate-send-a");
    assert!(desk.has(t().composer.composer.transcribing_to_send));
    desk.sound().says("  ");
    desk.over();
    assert!(desk.has(t().composer.composer.dictation_empty));
    assert!(left.try_iter().all(|message| !message.contains(r#""t":"send""#)));
}

#[test]
fn a_missing_model_is_installed_on_request_then_tried() {
    let mut desk = Desk::on(Server::new(MISSING));
    let words = &t().composer.composer;
    desk.click("dictate-a");
    desk.until(|desk| desk.has(words.model_missing));
    desk.over();
    assert!(desk.has(&(words.model_help)(672.0)));
    assert!(!desk.server.called("POST /dictation/model"), "only when asked");
    desk.server.becomes(r#"{"state":"installing","total":1000000000,"canInstall":true,"received":400900000}"#);
    desk.click("dictate-install-a");
    desk.until(|desk| desk.has(words.model_installing));
    assert!(desk.server.called("POST /dictation/model"));
    assert!(desk.has(&(words.model_progress)(401.0, 1000.0)));
    assert!(desk.has(&format!("{}, 40 %", words.model_installing)));
    // the server is away a moment: the install is still looked at
    desk.server.becomes("");
    std::thread::sleep(Duration::from_millis(700));
    desk.pass(0.1);
    assert!(desk.has(words.model_installing));
    desk.server.becomes(READY);
    desk.until(|desk| desk.has(words.model_ready));
    assert!(!device::any_open(), "nothing listens by itself");
    desk.click("dictate-now-a");
    desk.until(|_| device::any_open());
    assert!(!desk.has(words.model_ready));
}

#[test]
fn an_install_is_given_up() {
    let installing = r#"{"state":"installing","total":1000000000,"canInstall":true,"received":1}"#;
    let mut desk = Desk::on(Server::new(installing));
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.model_installing));
    desk.server.becomes(MISSING);
    desk.click("dictate-install-stop-a");
    desk.until(|desk| desk.has(t().composer.composer.model_missing));
    assert!(desk.server.called("DELETE /dictation/model"));
}

#[test]
fn why_an_install_stopped_is_told() {
    let words = &t().composer.composer;
    for (problem, says) in [("network", words.model_network.to_owned()), ("disk", (words.model_disk)(672.0)), ("damaged", words.model_damaged.to_owned())] {
        let mut desk = Desk::on(Server::new(&format!(r#"{{"state":"missing","total":671607441,"canInstall":true,"problem":"{problem}"}}"#)));
        desk.click("dictate-a");
        desk.until(|desk| desk.has(words.model_failed));
        assert!(desk.has(&says), "{problem}");
        desk.click("dictate-install-a");
        desk.until(|desk| desk.server.called("POST /dictation/model"));
    }
}

#[test]
fn elsewhere_than_on_its_computer_the_model_is_not_installed() {
    let mut desk = Desk::on(Server::new(r#"{"state":"missing","total":671607441,"canInstall":false}"#));
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.model_elsewhere));
    assert!(desk.rt.find("dictate-install-a").is_none());
}

#[test]
fn a_computer_without_node_is_told_it_needs_one() {
    let words = &t().composer.composer;
    let mut desk = Desk::on(Server::new(r#"{"state":"missing","total":671607441,"canInstall":false,"problem":"node"}"#));
    desk.click("dictate-a");
    desk.until(|desk| desk.has(words.model_node));
    assert!(desk.has(words.model_node_help));
    assert!(desk.rt.find("dictate-install-a").is_none() && !desk.has(words.model_elsewhere) && !desk.has(words.model_failed));
}

#[test]
fn a_model_gone_during_a_dictation_is_told_and_asked_again() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(1.0);
    desk.server.becomes(MISSING);
    desk.click("dictate-stop-a");
    desk.sound().fails("503 Service Unavailable");
    desk.over();
    assert!(desk.has(t().composer.composer.model_missing));
    // it is not taken for ready any more
    desk.click("dictate-hide-a");
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.model_missing));
    assert!(!device::any_open());
}

#[test]
fn with_no_server_it_can_be_tried_again() {
    let mut desk = Desk::on(Server::new(""));
    desk.click("dictate-a");
    desk.until(|desk| desk.has(t().composer.composer.dictation_failed));
    desk.over();
    desk.server.becomes(READY);
    desk.click("dictate-retry-a");
    desk.until(|_| device::any_open());
}

#[test]
fn a_server_gone_in_the_middle_keeps_what_was_said() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(2.0);
    let link = desk.rt.state.link.take();
    desk.click("dictate-stop-a");
    desk.over();
    assert!(desk.has(t().composer.composer.dictation_failed));
    desk.rt.state.link = link;
    desk.click("dictate-retry-a");
    desk.sound().says("bonjour");
    desk.written("bonjour");
}

#[test]
fn held_it_records_until_it_is_let_go() {
    let mut desk = Desk::new();
    desk.down("dictate-a");
    assert!(!desk.has(t().composer.composer.dictate_release), "not held yet");
    desk.until(|_| device::any_open());
    desk.pass(1.0);
    assert!(desk.has(t().composer.composer.dictate_release));
    // let go away from the button
    desk.rt.pointer_move(400.0, 10.0);
    desk.up();
    assert!(desk.has(t().composer.composer.transcribing));
    assert!((desk.sound().seconds() - 1.2).abs() < 0.3);
}

#[test]
fn let_go_before_the_microphone_is_there_nothing_starts() {
    device::asks();
    let mut desk = Desk::new();
    desk.down("dictate-a");
    desk.pass(1.0);
    // the system asks for the microphone meanwhile
    desk.up();
    assert!(!desk.busy());
    device::answer();
    desk.pass(0.2);
    desk.over();
}

#[test]
fn escape_gives_it_up_and_nothing_else() {
    let mut desk = Desk::new();
    // the keyboard in the message, and the session at work: neither takes this Escape
    desk.click("message");
    desk.dictate();
    desk.pass(0.5);
    let left = desk.leaving();
    desk.key(Key::Escape);
    desk.over();
    assert!(left.try_iter().all(|message| !message.contains("interrupt")), "the session was interrupted");
    desk.pass(0.5);
    assert!(desk.server.heard.try_recv().is_err());
    // the next one is the session's again
    desk.key(Key::Escape);
    assert!(left.try_iter().any(|message| message.contains("interrupt")));
}

#[test]
fn escape_while_held_gives_it_up_and_letting_go_starts_nothing() {
    let mut desk = Desk::new();
    desk.down("dictate-a");
    desk.until(|_| device::any_open());
    desk.pass(1.0);
    desk.key(Key::Escape);
    desk.over();
    desk.up();
    desk.pass(0.2);
    desk.over();
    assert!(desk.server.heard.try_recv().is_err());
}

#[test]
fn the_cross_gives_it_up_while_it_listens_and_while_it_transcribes() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.click("dictate-cancel-a");
    desk.over();
    desk.dictate();
    desk.pass(0.5);
    desk.click("dictate-stop-a");
    let asked = desk.sound();
    desk.click("dictate-cancel-a");
    desk.over();
    // the answer comes all the same: nobody waits for it
    asked.says("late");
    std::thread::sleep(Duration::from_millis(100));
    desk.pass(0.5);
    assert_eq!(desk.text(), "");
}

#[test]
fn enter_writes_and_mod_enter_sends() {
    let mut desk = Desk::new();
    let left = desk.leaving();
    let sent = |left: &Receiver<String>| left.try_iter().filter(|message| message.contains(r#""t":"send""#)).collect::<Vec<_>>();
    desk.dictate();
    desk.pass(1.0);
    desk.key(Key::Enter);
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
    assert_eq!(sent(&left).len(), 0, "Enter only writes");
    desk.dictate();
    desk.pass(1.0);
    desk.press(Key::Enter, mod_enter());
    assert!(desk.has(t().composer.composer.transcribing_to_send));
    desk.sound().says("à tous");
    desk.over();
    let sent = sent(&left);
    assert!(sent.len() == 1 && sent[0].contains("bonjour à tous"), "{sent:?}");
    assert_eq!(desk.text(), "");
}

#[test]
fn enter_while_it_transcribes_sends_once_written() {
    let mut desk = Desk::new();
    let left = desk.leaving();
    desk.dictate();
    desk.pass(1.0);
    desk.key(Key::Enter);
    let asked = desk.sound();
    desk.key(Key::Enter);
    asked.says("bonjour");
    desk.over();
    assert!(left.try_iter().any(|message| message.contains(r#""t":"send""#) && message.contains("bonjour")));
}

#[test]
fn keys_typed_in_another_field_are_not_for_it() {
    let mut desk = Desk::new();
    desk.both();
    desk.dictate();
    desk.pass(0.5);
    desk.rt.update(|_, tx| tx.focus_in("s-b", "message", false));
    desk.pass(0.1);
    desk.types("ici");
    desk.press(Key::Enter, Mods { shift: true, ..Mods::NONE });
    desk.key(Key::Escape);
    assert!(desk.busy(), "it goes on");
    desk.click("dictate-stop-a");
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.pass(0.1);
    assert!(desk.focused().contains("s-b"), "the keyboard is left where one types: {}", desk.focused());
}

#[test]
fn one_dictation_at_a_time_the_first_is_written() {
    let mut desk = Desk::new();
    desk.both();
    desk.dictate();
    desk.pass(1.0);
    desk.click("dictate-b");
    desk.until(|_| device::opened().len() == 2);
    desk.pass(0.3);
    let open: Vec<bool> = device::opened().iter().map(rune::AudioInputFeeder::is_active).collect();
    assert_eq!(open, [false, true]);
    desk.sound().says("premier");
    desk.written("premier");
    assert!(busy(&desk.rt.state, "b"));
}

#[test]
fn one_note_at_a_time_the_last() {
    device::fails(Some(Trouble::Refused));
    let mut desk = Desk::new();
    desk.both();
    for id in ["a", "b"] {
        desk.click(&format!("dictate-{id}"));
        desk.until(|desk| desk.rt.find(&format!("dictate-hide-{id}")).is_some());
    }
    assert!(desk.rt.find("dictate-hide-a").is_none());
}

#[test]
fn after_thirty_minutes_it_transcribes_by_itself() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(1.0);
    let started = |desk: &mut Desk, minutes: f64| desk.rt.state.dictation.boxes.get_mut("a").expect("a dictation").started -= minutes * 60.0;
    started(&mut desk, 29.0);
    desk.pass(0.05);
    assert!(desk.has(&(t().composer.composer.dictating)("29:01")));
    started(&mut desk, 1.0);
    desk.pass(0.05);
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
}

#[test]
fn from_the_keyboard_it_starts_and_the_message_has_the_keyboard() {
    let mut desk = Desk::new();
    for key in [Key::Enter, Key::Text(" ".into())] {
        desk.rt.update(|_, tx| tx.focus("dictate-a", true));
        desk.pass(0.1);
        desk.key(key);
        desk.until(|_| device::any_open());
        desk.pass(1.0);
        assert!(desk.busy() && !desk.has(t().composer.composer.dictate_release));
        assert!(desk.focused().ends_with("message"), "{}", desk.focused());
        desk.key(Key::Enter);
        desk.sound().says("");
        desk.over();
    }
}

#[test]
fn a_box_that_goes_closes_the_microphone_and_keeps_the_words() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(1.0);
    desk.rt.update(|app, tx| app.close("a", tx));
    desk.pass(0.1);
    assert!(!device::any_open());
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
    assert_eq!(desk.rt.state.state.store.drafts().read("a"), "bonjour", "found again at the next start");
    desk.pass(0.1);
    assert!(!desk.focused().contains("s-a"));
}

#[test]
fn a_window_that_closes_closes_the_microphone_and_keeps_the_words() {
    let mut desk = Desk::new();
    desk.dictate();
    desk.pass(1.0);
    desk.rt.update(super::window_closed);
    assert!(!device::any_open(), "with no other frame: there may be no window left");
    desk.sound().says("bonjour");
    desk.written("bonjour");
}

/// The main window closed and opened again keeps what it shows: nothing is mounted a second time.
#[test]
fn a_main_window_opened_again_answers_the_shortcut_and_still_closes_the_microphone_under_a_page() {
    let mut desk = Desk::new();
    desk.both();
    desk.rt.update(super::window_closed);
    desk.pass(0.1);
    let mut did = false;
    desk.rt.update(|app, tx| did = super::toggle(app, Some("a"), tx));
    assert!(did, "the field is still there");
    desk.until(|_| device::any_open());
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, None, None)));
    desk.pass(0.2);
    assert!(!device::any_open(), "nothing goes on listening where it is not seen");
}

#[test]
fn the_shortcut_starts_one_and_stops_the_one_that_runs() {
    let mut desk = Desk::new();
    desk.both();
    let toggle = |desk: &mut Desk, id: &str| {
        let mut did = false;
        desk.rt.update(|app, tx| did = super::toggle(app, Some(id), tx));
        desk.pass(0.05);
        did
    };
    assert!(toggle(&mut desk, "a"));
    desk.until(|_| device::any_open());
    desk.pass(1.0);
    assert!(toggle(&mut desk, "b"), "from another field too");
    assert!(!busy(&desk.rt.state, "b"));
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
}

#[test]
fn it_is_written_in_the_field_of_the_room_of_a_pipeline() {
    let mut desk = Desk::new();
    let run = json!({ "id": "r1", "teamId": "t", "teamName": "Release", "at": 1, "task": "Ship it", "leadSessionId": "a", "feed": [], "members": [] });
    desk.hears(&json!({ "t": "teams", "state": { "teams": [], "runs": [run] } }));
    desk.rt.update(|app, tx| super::start(app, &super::message("run:r1"), tx));
    desk.until(|_| device::any_open());
    desk.pass(1.0);
    desk.rt.update(|app, tx| super::stop(app, "run:r1", super::Ending::Write, tx));
    desk.sound().says("bonjour");
    desk.until(|desk| desk.rt.state.message_box.text("run:r1") == "bonjour");
    assert_eq!(desk.text(), "");
}

#[test]
fn every_button_has_a_name() {
    let mut desk = Desk::new();
    let words = &t().composer.composer;
    assert!(desk.has(words.dictate));
    desk.dictate();
    for name in [words.dictate_cancel, words.dictate_send, words.dictate_stop] {
        assert!(desk.has(name), "{name}");
    }
    desk.click("dictate-stop-a");
    assert!(desk.has(words.cancel_transcription));
}

/// What is said is never put in a file nor in a log.
#[test]
fn no_sound_is_kept() {
    let sources = [include_str!("mod.rs"), include_str!("send.rs"), include_str!("view.rs"), include_str!("../../../desktop/input.rs")];
    for source in sources {
        for keeps in ["fs::", "File", "print!", "println!", "dbg!", "log::", "to_file"] {
            assert!(!source.contains(keeps), "{keeps}");
        }
    }
}

/// The whole window, where a box folds under a panel and a session is taken out.
fn whole(size: (f32, f32), model: &str) -> Desk {
    let (outbox, _news) = nowhere();
    let (_, news) = unbounded();
    let server = Server::new(model);
    let app = crate::app(Snowkite::new(outbox, news, server.link.clone(), None)).on_key_capture(super::capture).on_close(super::window_closed);
    let mut desk = Desk { rt: app.headless_runtime(size, Env { system_dark: true, scale: 1.0 }), server, level: 0.2 };
    desk.rt.frame(0.0);
    let session = |id: &str| json!({ "id": id, "name": id, "title": null, "state": "wait", "turns": 1, "lastSeq": 1 });
    desk.hears(&json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
    desk
}

/// Its box under a panel, open and with the keyboard.
fn under_a_panel(model: &str) -> Desk {
    let mut desk = whole((800.0, 700.0), model);
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", PanelView::Changes)));
    desk.pass(1.0);
    desk.click("message");
    desk.pass(0.3);
    desk
}

/// The keyboard leaves the box for the panel: it folds.
fn fold(desk: &mut Desk) {
    desk.rt.pointer_move(400.0, 200.0);
    desk.rt.pointer_down(400.0, 200.0);
    desk.rt.pointer_up(400.0, 200.0);
    desk.pass(1.0);
    assert!(desk.rt.find("dictate-a").is_none(), "it is folded");
}

#[test]
fn a_folded_box_still_says_that_a_dictation_was_cancelled() {
    let mut desk = under_a_panel(READY);
    desk.dictate();
    desk.pass(5.0);
    desk.key(Key::Escape);
    desk.pass(0.3);
    fold(&mut desk);
    assert!(desk.has(t().composer.composer.dictation_cancelled));
    desk.click("dictate-recover-a");
    desk.sound().says("bonjour");
    desk.written("bonjour");
    desk.over();
}

#[test]
fn a_folded_box_still_says_how_the_install_goes() {
    let mut desk = under_a_panel(MISSING);
    let words = &t().composer.composer;
    desk.click("dictate-a");
    desk.until(|desk| desk.has(words.model_missing));
    fold(&mut desk);
    assert!(desk.has(words.model_missing));
    desk.server.becomes(r#"{"state":"installing","total":1000000000,"canInstall":true,"received":400900000}"#);
    desk.pass(0.2);
    desk.click("dictate-install-a");
    desk.until(|desk| desk.has(&format!("{}, 40 %", words.model_installing)));
    desk.server.becomes(READY);
    desk.until(|desk| desk.has(words.model_ready));
}

#[test]
fn a_box_shown_again_waits_for_the_words_before_it_sends() {
    let mut desk = whole((1200.0, 800.0), READY);
    let left = desk.leaving();
    let sent = |left: &Receiver<String>| left.try_iter().filter(|message| message.contains(r#""t":"send""#)).collect::<Vec<_>>();
    desk.click("message");
    desk.types("Start");
    desk.dictate();
    desk.pass(1.0);
    desk.rt.update(|app, tx| app.close("a", tx));
    desk.pass(0.5);
    let asked = desk.sound();
    desk.rt.update(|app, tx| app.show("a", tx));
    desk.pass(0.5);
    desk.click("message");
    desk.key(Key::Enter);
    assert_eq!(sent(&left).len(), 0, "the words are not there yet");
    asked.says("and the rest");
    desk.over();
    desk.pass(0.1);
    let sent = sent(&left);
    assert!(sent.len() == 1 && sent[0].contains("Start and the rest"), "{sent:?}");
    assert_eq!(desk.text(), "");
}

#[test]
fn a_session_taken_out_writes_what_it_heard_and_goes_on_in_its_window() {
    let mut desk = whole((1200.0, 800.0), READY);
    desk.dictate();
    desk.pass(1.0);
    let target = OutTarget::Session { session_id: "a".into() };
    desk.rt.update(|app, tx| app.act(tx, |desk| desk.pop_out(&target)));
    desk.pass(0.2);
    let turn = |desk: &mut Desk| {
        desk.rt.with_window("session:a", |out| {
            out.frame(1.0 / 60.0);
            out.settle_all();
        });
        desk.pass(0.05);
    };
    (0..4).for_each(|_| turn(&mut desk));
    assert!(!device::any_open());
    desk.sound().says("bonjour");
    let end = Instant::now() + Duration::from_secs(20);
    while desk.busy() {
        assert!(Instant::now() < end, "it never ends");
        std::thread::sleep(Duration::from_millis(5));
        turn(&mut desk);
    }
    assert_eq!(desk.text(), "bonjour");
}
