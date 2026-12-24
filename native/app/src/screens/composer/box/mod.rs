//! The message box of each session. Enter sends, Shift+Enter breaks the line, and each session has its own draft.

use std::collections::HashMap;

use atrium_core::state::thread::composer::{TOO_LONG, Typed, typed};
use atrium_core::state::{Change, desk};
use rune::tok::{self, type_};
use rune::{Cx, El, TextEdit, Tx, auto_grow, col, el, text, text_input};

use crate::{Atrium, Panel, Place};

/// Said above the box when there is no server to send to.
const NOT_SENT: &str = "Not sent: the server is not there.";
const REMOVED: &str = "That session was removed, with the text not sent.";

#[derive(Default)]
pub struct MessageBox {
    /// by the id of the session, or of whatever else is being written to; "" while no session is shown
    drafts: HashMap<String, Draft>,
    /// the sessions that had a box on screen at the last change
    shown: Vec<String>,
}

#[derive(Default)]
struct Draft {
    /// the text, with its undo
    edit: TextEdit,
    /// a line above the box: why what was typed did not go
    note: Option<&'static str>,
}

impl MessageBox {
    /// The text in the box of `id`.
    pub fn text(&self, id: &str) -> &str {
        self.drafts.get(id).map_or("", |draft| &draft.edit.text)
    }

    /// Empties the box of `id`: what it held was sent.
    pub fn clear(&mut self, id: &str) {
        if let Some(draft) = self.drafts.get_mut(id) {
            draft.edit.clear();
            draft.note = None;
        }
    }

    fn draft(&mut self, id: &str) -> &mut Draft {
        self.drafts.entry(id.to_owned()).or_default()
    }
}

/// A field for a message with this id's draft, that does `submit` on Enter: the box of a conversation, and where a
/// session is started or a run is spoken to.
pub fn field(app: &Atrium, id: &str, submit: fn(&mut Atrium, &str, &mut Tx), _: &mut Cx<Atrium>) -> El {
    let t = tok::theme(!app.look.theme.light);
    let empty = TextEdit::default();
    let draft = app.message_box.drafts.get(id);
    let (edited, changed, sent) = (id.to_owned(), id.to_owned(), id.to_owned());
    let field = text_input(draft.map_or(&empty, |draft| &draft.edit), type_::BODY)
        .key("message")
        .label("Message")
        // the system's checker, in the system's language; the field's menu offers its words
        .spellcheck(true)
        .w_full()
        .on_edit(move |app: &mut Atrium| &mut app.message_box.draft(&edited).edit)
        .on_input_change(move |app: &mut Atrium, _| app.message_box.draft(&changed).note = None)
        .on_submit(move |app: &mut Atrium, tx: &mut Tx| submit(app, &sent, tx));
    let mut view = col().key("composer").w_full().padding(8.0).gap(4.0);
    if let Some(note) = draft.and_then(|draft| draft.note) {
        view = view.child(col().role("status").label(note).child(text(note).font(type_::LABEL).color(t.text_secondary).a11y_hidden()));
    }
    view.child(col().w_full().padding(8.0).radius(8.0).fill(t.separator).child(auto_grow(field, 1, 8)))
}

/// Where what is dragged over a box can be dropped.
pub fn drop_overlay(_: &Atrium, _id: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// One of Atrium's own commands, typed in the palette; false when it is not one.
pub fn run_own_command(_: &mut Atrium, _command: &str, _: &mut Tx) -> bool {
    false
}

fn send(app: &mut Atrium, session: &str, _: &mut Tx) {
    if session.is_empty() {
        return;
    }
    let note = match typed(session, app.message_box.text(session)) {
        Typed::Nothing => return,
        Typed::TooLong => Some(TOO_LONG),
        // ponytail: a message queued as the connection drops is lost (the link keeps nothing); an answer from the server if that shows
        Typed::Send(message) if app.outbox.send(&message) => {
            app.message_box.clear(session);
            None
        }
        Typed::Send(_) => Some(NOT_SENT),
    };
    app.message_box.draft(session).note = note;
}

impl Place for MessageBox {
    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        if *change != Change::Desk(desk::Change::Shown) {
            return;
        }
        let shown = app.state.desk.held().to_vec();
        let boxes = &mut app.message_box;
        // what was typed while there was no session is for the first one
        if let Some(first) = app.state.opened()
            && !boxes.drafts.contains_key(first)
            && let Some(early) = boxes.drafts.remove("")
        {
            boxes.drafts.insert(first.to_owned(), early);
        }
        let mut lost = false;
        for left in std::mem::replace(&mut boxes.shown, shown.clone()) {
            if shown.contains(&left) {
                continue;
            }
            if app.state.sessions().iter().any(|session| session.id == left) {
                // left for another: it comes back without what was said above it
                if let Some(draft) = boxes.drafts.get_mut(&left) {
                    draft.note = None;
                }
            } else {
                lost |= boxes.drafts.remove(&left).is_some_and(|draft| !draft.edit.text.trim().is_empty());
            }
        }
        if lost {
            match app.state.opened() {
                Some(open) => boxes.draft(open).note = Some(REMOVED),
                // no box shows to say it above
                None => app.act(tx, |desk| desk.toast(desk::ToastKind::Error, REMOVED)),
            }
        }
    }
}

impl Panel for MessageBox {
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        field(app, id, send, cx)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{Window, nowhere};
    use atrium_core::net::link::{self, Link, News, Outbox};
    use futures::channel::mpsc::UnboundedReceiver;
    use rune::{Ime, Key};
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    /// A server that pairs, then keeps what it is sent: enough of a WebSocket to read it back.
    struct Server {
        outbox: Outbox,
        sends: Receiver<Value>,
        // the link stops once nobody listens to it
        _news: UnboundedReceiver<News>,
    }

    fn request(stream: &mut TcpStream) -> String {
        let mut request = vec![];
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") {
            stream.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        String::from_utf8(request).unwrap()
    }

    /// The answer a WebSocket handshake asks for: SHA-1 of the key, in base64.
    fn accept(key: &str) -> String {
        let mut data = format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").into_bytes();
        let bits = data.len() as u64 * 8;
        data.push(0x80);
        data.resize((data.len() + 8).next_multiple_of(64) - 8, 0);
        data.extend(bits.to_be_bytes());
        let mut h = [0x6745_2301u32, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
        for block in data.chunks(64) {
            let mut w = [0u32; 80];
            for i in 0..80 {
                w[i] = if i < 16 { u32::from_be_bytes(block[i * 4..i * 4 + 4].try_into().unwrap()) } else { (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1) };
            }
            let [mut a, mut b, mut c, mut d, mut e] = h;
            for (i, word) in w.into_iter().enumerate() {
                let (f, k) = match i / 20 {
                    0 => ((b & c) | (!b & d), 0x5A82_7999),
                    1 => (b ^ c ^ d, 0x6ED9_EBA1),
                    2 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                    _ => (b ^ c ^ d, 0xCA62_C1D6),
                };
                let next = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(word);
                (a, b, c, d, e) = (next, a, b.rotate_left(30), c, d);
            }
            for (sum, value) in h.iter_mut().zip([a, b, c, d, e]) {
                *sum = sum.wrapping_add(value);
            }
        }
        const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bytes: Vec<u8> = h.iter().flat_map(|word| word.to_be_bytes()).collect();
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n = chunk.iter().chain([0, 0].iter()).take(3).fold(0u32, |n, byte| n << 8 | u32::from(*byte));
            for i in 0..4 {
                out.push(if i <= chunk.len() { char::from(ABC[(n >> (18 - 6 * i) & 63) as usize]) } else { '=' });
            }
        }
        out
    }

    /// The next message of the client: one text frame, masked.
    fn frame(stream: &mut TcpStream) -> Option<String> {
        let mut head = [0; 2];
        stream.read_exact(&mut head).ok()?;
        let length = match head[1] & 0x7f {
            126 => {
                let mut long = [0; 2];
                stream.read_exact(&mut long).ok()?;
                u64::from(u16::from_be_bytes(long))
            }
            127 => {
                let mut long = [0; 8];
                stream.read_exact(&mut long).ok()?;
                u64::from_be_bytes(long)
            }
            short => u64::from(short),
        };
        let mut mask = [0; 4];
        stream.read_exact(&mut mask).ok()?;
        let mut text = vec![0; usize::try_from(length).ok()?];
        stream.read_exact(&mut text).ok()?;
        for (i, byte) in text.iter_mut().enumerate() {
            *byte ^= mask[i % 4];
        }
        String::from_utf8(text).ok()
    }

    impl Server {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let (heard, sends) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                request(&mut stream);
                write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k\r\nContent-Length: 0\r\n\r\n").unwrap();
                drop(stream);
                let mut stream = listener.accept().unwrap().0;
                let asked = request(&mut stream);
                let key = asked.lines().find_map(|line| line.split_once(": ").filter(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-key"))).expect("a key").1;
                write!(stream, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", accept(key)).unwrap();
                let hello = r#"{"t":"mods","mods":[]}"#;
                stream.write_all(&[0x81, hello.len() as u8]).unwrap();
                stream.write_all(hello.as_bytes()).unwrap();
                while let Some(message) = frame(&mut stream) {
                    let Ok(value) = serde_json::from_str::<Value>(&message) else { continue };
                    if value["t"] == "send" && heard.send(value).is_err() {
                        return;
                    }
                }
            });
            let (outbox, mut news) = link::start(Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=a"))).unwrap());
            // its first message: the link is up
            let until = Instant::now() + Duration::from_secs(10);
            while news.try_recv().is_err() {
                assert!(Instant::now() < until, "no link");
                std::thread::sleep(Duration::from_millis(5));
            }
            Self { outbox, sends, _news: news }
        }

        /// What was sent since the last call: the session and the text of each.
        fn sent(&self) -> Vec<(String, String)> {
            assert!(self.outbox.send(&json!({ "t": "send", "sessionId": "end", "text": "" })));
            let mut sent = vec![];
            loop {
                let value = self.sends.recv_timeout(Duration::from_secs(10)).expect("a message");
                let field = |name: &str| value[name].as_str().unwrap().to_owned();
                if value["sessionId"] == "end" {
                    return sent;
                }
                sent.push((field("sessionId"), field("text")));
            }
        }
    }

    /// The window on two sessions, "a" opened, and the keyboard in the box.
    fn window(outbox: &Outbox) -> Window {
        let mut window = Window::new(outbox.clone());
        let session = |id: &str| json!({ "id": id, "name": id, "title": null, "state": "wait" });
        window.hears(&json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        window.rt.click("message");
        window.frame();
        window
    }

    fn type_(window: &mut Window, text: &str) {
        for letter in text.chars() {
            window.key(Key::Text(letter.to_string()), false);
        }
    }

    fn ime(window: &mut Window, ime: Ime) {
        window.rt.ime(ime);
        window.frame();
    }

    fn text(window: &Window) -> String {
        let app = &window.rt.state;
        app.message_box.text(app.state.opened().unwrap_or_default()).to_owned()
    }

    fn one(session: &str, text: &str) -> Vec<(String, String)> {
        vec![(session.to_owned(), text.to_owned())]
    }

    /// The words the box says are misspelled.
    fn marked(window: &Window) -> Vec<String> {
        fn walk(node: &Value, marked: &mut Vec<String>) {
            marked.extend(node["spellingErrors"].as_array().into_iter().flatten().filter_map(|word| word.as_str().map(str::to_owned)));
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, marked));
        }
        let mut marked = vec![];
        walk(&serde_json::from_str(&window.rt.accessibility_json().to_string()).expect("a tree"), &mut marked);
        marked
    }

    #[test]
    fn a_misspelled_word_is_marked_until_it_is_replaced() {
        let _checker = rune::spell::with_test_misspelled(|text| text.match_indices("helo").map(|(at, word)| (at, at + word.len())).collect());
        let (outbox, _news) = nowhere();
        let mut window = window(&outbox);
        type_(&mut window, "helo ");
        assert_eq!(marked(&window), ["helo"]);
        window.key(Key::Backspace, false);
        window.key(Key::Backspace, false);
        type_(&mut window, "lo ");
        assert_eq!(text(&window), "hello ");
        assert!(marked(&window).is_empty());
    }

    #[test]
    fn without_a_system_checker_nothing_is_marked_and_the_message_goes() {
        let _checker = rune::spell::with_test_misspelled(|_| vec![]);
        let server = Server::start();
        let mut window = window(&server.outbox);
        type_(&mut window, "helo ");
        assert!(marked(&window).is_empty());
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "helo"));
    }

    #[test]
    fn the_box_is_named_message() {
        let (outbox, _news) = nowhere();
        assert_eq!(window(&outbox).names("multiline-text-input"), ["Message"]);
    }

    #[test]
    fn an_accent_typed_straight_or_with_a_dead_key_is_sent() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        type_(&mut window, "é à ");
        ime(&mut window, Ime::Preedit("^".into(), Some((1, 1)), vec![]));
        ime(&mut window, Ime::Preedit(String::new(), None, vec![]));
        ime(&mut window, Ime::Commit("ê".into()));
        assert_eq!(text(&window), "é à ê");
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "é à ê"));
        assert_eq!(text(&window), "");
    }

    #[test]
    fn enter_during_a_composition_does_not_send() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        ime(&mut window, Ime::Preedit("日本".into(), Some((6, 6)), vec![]));
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), []);
        ime(&mut window, Ime::Commit("日本".into()));
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "日本"));
    }

    #[test]
    fn shift_enter_makes_a_line_and_enter_sends_them_all() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        type_(&mut window, "one");
        window.key(Key::Enter, true);
        type_(&mut window, "two");
        assert_eq!(server.sent(), []);
        assert_eq!(text(&window), "one\ntwo");
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "one\ntwo"));
        assert_eq!(text(&window), "");
    }

    #[test]
    fn pasted_lines_are_sent_as_they_are() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        window.rt.paste("one\n  two\nthree");
        window.frame();
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "one\n  two\nthree"));
    }

    #[test]
    fn enter_on_an_empty_box_sends_nothing() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        window.key(Key::Enter, false);
        type_(&mut window, "  ");
        window.key(Key::Enter, true);
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), []);
    }

    #[test]
    fn a_draft_comes_back_when_its_session_is_opened_again() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        type_(&mut window, "for a");
        // one session at a time, so that "message" is the box of the one opened
        let alone = |window: &mut Window, id: &str| {
            window.rt.update(|app, tx| app.act(tx, |desk| desk.select(Some(id))));
            window.frame();
        };
        alone(&mut window, "b");
        assert_eq!(text(&window), "");
        window.rt.click("message");
        window.frame();
        type_(&mut window, "for b");
        alone(&mut window, "a");
        assert_eq!(text(&window), "for a");
        window.rt.click("message");
        window.frame();
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), one("a", "for a"));
        alone(&mut window, "b");
        assert_eq!(text(&window), "for b");
    }

    #[test]
    fn a_message_that_cannot_go_is_kept_and_said() {
        let (outbox, _news) = nowhere();
        let mut window = window(&outbox);
        type_(&mut window, "kept");
        window.key(Key::Enter, false);
        assert_eq!(text(&window), "kept");
        assert!(window.names("status").iter().any(|said| said == "Not sent: the server is not there."));
        type_(&mut window, "!");
        assert!(!window.names("status").iter().any(|said| said.starts_with("Not sent")));
    }

    #[test]
    fn a_message_too_long_for_the_server_is_kept_and_said() {
        let server = Server::start();
        let mut window = window(&server.outbox);
        // counted as the server does, in UTF-16 units: an emoji is two
        let long = "😀".repeat(250_001);
        window.rt.paste(long.clone());
        window.frame();
        window.key(Key::Enter, false);
        assert_eq!(server.sent(), []);
        assert_eq!(text(&window), long);
        assert!(window.names("status").iter().any(|said| said == atrium_core::state::thread::composer::TOO_LONG));
    }

    #[test]
    fn a_character_being_made_is_still_there_when_its_session_comes_back() {
        let (outbox, _news) = nowhere();
        let mut window = window(&outbox);
        type_(&mut window, "cafe ");
        ime(&mut window, Ime::Preedit("é".into(), Some((2, 2)), vec![]));
        window.rt.click("b");
        window.frame();
        assert_eq!(text(&window), "");
        window.rt.click("a");
        window.frame();
        assert_eq!(text(&window), "cafe é");
    }

    #[test]
    fn a_session_removed_while_its_box_has_text_is_said() {
        let (outbox, _news) = nowhere();
        let mut window = window(&outbox);
        type_(&mut window, "half a message");
        window.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
        assert!(window.rt.accessibility_json().to_string().contains("That session was removed, with the text not sent."));
    }
}
