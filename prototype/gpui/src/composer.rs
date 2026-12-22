//! The message box. Enter sends, Shift+Enter makes a line, and each session has its own draft.

use std::collections::HashMap;

use gpui_kit::component::ActiveTheme;
use gpui_kit::component::input::{Enter, InputEvent, Textarea, TextareaState};
use gpui_kit::*;
use serde_json::json;

use crate::link::Outbox;
use crate::state::Change;
use crate::window::Model;

/// The longest message the server takes (MAX_TEXT in shared/protocol.ts): a longer one it drops without a word.
const MAX_TEXT: usize = 500_000;

pub struct Composer {
    /// the text being typed, for the session shown
    pub input: Entity<TextareaState>,
    session: Option<String>,
    /// the boxes of the other sessions, each with its text and its undo
    drafts: HashMap<String, Entity<TextareaState>>,
    /// a line above the box: why what was pasted or typed did not go
    note: Option<&'static str>,
    model: Model,
    outbox: Outbox,
}

impl Composer {
    pub fn new(model: Model, outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.subscribe_in(&model, window, |this, _, change: &Change, window, cx| {
            if *change == Change::Opened {
                this.follow(window, cx);
            }
        })
        .detach();
        let input = Self::textarea(window, cx);
        let session = model.read(cx).opened().map(str::to_owned);
        Self { input, session, drafts: HashMap::new(), note: None, model, outbox }
    }

    fn textarea(window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8));
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.note = None;
                cx.notify();
            }
        })
        .detach();
        input
    }

    /// Puts the box of the opened session in place.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opened = self.model.read(cx).opened().map(str::to_owned);
        if opened == self.session {
            return;
        }
        let next = match opened.as_ref().and_then(|id| self.drafts.remove(id)) {
            Some(draft) => draft,
            // there was no session: what was typed is for this one
            None if self.session.is_none() => {
                self.session = opened;
                return;
            }
            None => Self::textarea(window, cx),
        };
        let focused = self.input.focus_handle(cx).is_focused(window);
        let left = std::mem::replace(&mut self.input, next);
        if let Some(id) = std::mem::replace(&mut self.session, opened) {
            self.drafts.insert(id, left);
        }
        if focused {
            self.input.update(cx, |input, cx| input.focus(window, cx));
        }
        self.note = None;
        cx.notify();
    }

    /// Enter, taken before the text field sees it. Shift+Enter is left to it: a new line.
    fn enter(&mut self, action: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if action.shift {
            return;
        }
        cx.stop_propagation();
        // the key came through an input method that is still making a character: it only validates it
        let composing = self.input.update(cx, |input, cx| {
            let composing = input.marked_text_range(window, cx).is_some();
            if composing {
                input.unmark_text(window, cx);
            }
            composing
        });
        let value = self.input.read(cx).value();
        let text = value.trim();
        let Some(session) = &self.session else { return };
        // counted as the server does, in UTF-16 units
        if !composing && text.encode_utf16().count() > MAX_TEXT {
            self.note = Some("This message is over 500,000 characters: it was not sent.");
            cx.notify();
            return;
        }
        // ponytail: a message queued as the connection drops is lost (the link keeps nothing); an answer from the server if that shows
        if !composing && !text.is_empty() && self.outbox.send(&json!({ "t": "send", "sessionId": session, "text": text })) {
            self.input.update(cx, |input, cx| input.set_value("", window, cx));
            self.note = None;
            cx.notify();
        }
    }
}

impl Render for Composer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let composer = cx.entity().downgrade();
        let textarea = Textarea::new(&self.input).aria_label("Message").on_paste(move |item, _, cx| {
            if item.text().is_none() && item.entries().iter().any(|entry| matches!(entry, ClipboardEntry::Image(_))) {
                composer
                    .update(cx, |this, cx| {
                        this.note = Some("Pictures are not handled by this prototype.");
                        cx.notify();
                    })
                    .ok();
            }
            false // text is pasted as usual
        });
        let note = self.note.map(|note| div().id("composer-note").test_support().role(Role::Status).text_sm().text_color(cx.theme().muted_foreground).child(note));
        div().w_full().p_2().capture_action(cx.listener(Self::enter)).children(note).child(textarea)
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::Composer;
    use crate::link::{self, Link, News, Outbox};
    use crate::state::{self, State};
    use crate::window::{Model, change};
    use futures::channel::mpsc::UnboundedReceiver;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, ClipboardItem, Entity, EntityInputHandler, Focusable, Image, ImageFormat, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::Receiver;
    use std::time::{Duration, Instant};

    /// A server that pairs, then passes on the messages it is sent to deliver.
    struct Server {
        outbox: Outbox,
        sends: Receiver<Value>,
        // the link stops once nobody listens to it
        _news: UnboundedReceiver<News>,
    }

    impl Server {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let (heard, sends) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                assert!(stream.read(&mut [0; 2048]).unwrap() > 0);
                write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k\r\nContent-Length: 0\r\n\r\n").unwrap();
                drop(stream);
                let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
                socket.send(tungstenite::Message::text(r#"{"t":"mods","mods":[]}"#)).unwrap();
                while let Ok(message) = socket.read() {
                    let Ok(value) = serde_json::from_str::<Value>(&message.to_string()) else { continue };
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

    /// An outbox with no server behind it: what it is given is not sent.
    fn nowhere() -> (Outbox, UnboundedReceiver<News>) {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        link::start(Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=a"))).unwrap())
    }

    /// The box alone in a window, on two sessions, "a" opened, and the keyboard in it.
    fn window<'a>(outbox: &Outbox, cx: &'a mut TestAppContext) -> (Entity<Composer>, Model, &'a mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let model = cx.new(|_| State::default());
        let (composer, cx) = cx.add_window_view({
            let (model, outbox) = (model.clone(), outbox.clone());
            move |window, cx| Composer::new(model, outbox, window, cx)
        });
        let session = |id: &str| json!({ "id": id, "name": id, "title": null, "state": "wait" });
        let hello = json!({ "t": "hello", "sessions": [session("a"), session("b")] });
        cx.update(|_, cx| change(&model, outbox, cx, |state| state.apply(state::parse(&hello.to_string()).unwrap())));
        cx.update(|window, cx| {
            let input = composer.read(cx).input.clone();
            input.focus_handle(cx).focus(window, cx);
        });
        cx.run_until_parked();
        (composer, model, cx)
    }

    fn text(composer: &Entity<Composer>, cx: &mut VisualTestContext) -> String {
        cx.update(|_, cx| composer.read(cx).input.read(cx).value().to_string())
    }

    /// What an input method does while a character is being made.
    fn mark(composer: &Entity<Composer>, marked: &str, cx: &mut VisualTestContext) {
        let input = composer.read_with(cx, |composer, _| composer.input.clone());
        let end = marked.encode_utf16().count();
        input.update_in(cx, |input, window, cx| input.replace_and_mark_text_in_range(None, marked, Some(end..end), window, cx));
        cx.run_until_parked();
    }

    /// What it does once the character is chosen.
    fn commit(composer: &Entity<Composer>, last: &str, cx: &mut VisualTestContext) {
        let input = composer.read_with(cx, |composer, _| composer.input.clone());
        input.update_in(cx, |input, window, cx| input.replace_text_in_range(None, last, window, cx));
        cx.run_until_parked();
    }

    fn composing(composer: &Entity<Composer>, cx: &mut VisualTestContext) -> bool {
        let input = composer.read_with(cx, |composer, _| composer.input.clone());
        input.update_in(cx, |input, window, cx| input.marked_text_range(window, cx).is_some())
    }

    fn open(model: &Model, outbox: &Outbox, id: &str, cx: &mut VisualTestContext) {
        cx.update(|_, cx| change(model, outbox, cx, |state| state.open(id)));
        cx.run_until_parked();
    }

    fn paste(item: ClipboardItem, cx: &mut VisualTestContext) {
        cx.write_to_clipboard(item);
        cx.simulate_keystrokes("cmd-v");
    }

    fn one(session: &str, text: &str) -> Vec<(String, String)> {
        vec![(session.to_owned(), text.to_owned())]
    }

    #[gpui_kit::test]
    fn an_accent_typed_straight_or_with_a_dead_key_is_sent(cx: &mut TestAppContext) {
        let server = Server::start();
        let (composer, _, cx) = window(&server.outbox, cx);
        cx.simulate_input("é à ç ");
        mark(&composer, "^", cx);
        commit(&composer, "ê", cx);
        assert_eq!(text(&composer, cx), "é à ç ê");
        // the dead key and its letter are one step
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(text(&composer, cx), "é à ç ");
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), one("a", "é à ç"));
        assert_eq!(text(&composer, cx), "");
    }

    #[gpui_kit::test]
    fn enter_during_a_composition_only_validates_it(cx: &mut TestAppContext) {
        let server = Server::start();
        let (composer, _, cx) = window(&server.outbox, cx);
        for step in ["n", "に", "にほん", "日本"] {
            mark(&composer, step, cx);
        }
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), []);
        assert_eq!(text(&composer, cx), "日本");
        assert!(!composing(&composer, cx));
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), one("a", "日本"));
    }

    #[gpui_kit::test]
    fn shift_enter_makes_a_line_and_enter_sends_them_all(cx: &mut TestAppContext) {
        let server = Server::start();
        let (composer, _, cx) = window(&server.outbox, cx);
        cx.simulate_input("one");
        cx.simulate_keystrokes("shift-enter");
        cx.simulate_input("two");
        assert_eq!(server.sent(), []);
        assert_eq!(text(&composer, cx), "one\ntwo");
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), one("a", "one\ntwo"));
        assert_eq!(text(&composer, cx), "");
    }

    #[gpui_kit::test]
    fn pasted_lines_are_sent_as_lines(cx: &mut TestAppContext) {
        let server = Server::start();
        let (_, _, cx) = window(&server.outbox, cx);
        paste(ClipboardItem::new_string("one\n  two\nthree".into()), cx);
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), one("a", "one\n  two\nthree"));
    }

    #[gpui_kit::test]
    fn all_is_selected_cut_copied_and_put_back(cx: &mut TestAppContext) {
        let (outbox, _news) = nowhere();
        let (composer, _, cx) = window(&outbox, cx);
        paste(ClipboardItem::new_string("one\ntwo".into()), cx);
        cx.simulate_keystrokes("cmd-a cmd-x");
        assert_eq!(text(&composer, cx), "");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("one\ntwo".into()));
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(text(&composer, cx), "one\ntwo");
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        cx.simulate_keystrokes("cmd-a cmd-c");
        assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("one\ntwo".into()));
    }

    #[gpui_kit::test]
    fn an_empty_box_sends_nothing(cx: &mut TestAppContext) {
        let server = Server::start();
        let (_, _, cx) = window(&server.outbox, cx);
        cx.simulate_keystrokes("enter");
        cx.simulate_input("  ");
        cx.simulate_keystrokes("shift-enter enter");
        assert_eq!(server.sent(), []);
    }

    #[gpui_kit::test]
    fn each_session_keeps_its_draft(cx: &mut TestAppContext) {
        let server = Server::start();
        let (composer, model, cx) = window(&server.outbox, cx);
        cx.simulate_input("for a");
        open(&model, &server.outbox, "b", cx);
        assert_eq!(text(&composer, cx), "");
        // nothing of the other one comes back by undoing
        cx.simulate_keystrokes("cmd-z");
        assert_eq!(text(&composer, cx), "");
        // the keyboard stays in the box
        cx.simulate_input("for b");
        open(&model, &server.outbox, "a", cx);
        assert_eq!(text(&composer, cx), "for a");
        cx.simulate_keystrokes("enter");
        assert_eq!(server.sent(), one("a", "for a"));
        open(&model, &server.outbox, "b", cx);
        assert_eq!(text(&composer, cx), "for b");
    }

    #[gpui_kit::test]
    fn a_failed_sending_keeps_the_text(cx: &mut TestAppContext) {
        let (outbox, _news) = nowhere();
        let (composer, _, cx) = window(&outbox, cx);
        cx.simulate_input("kept");
        cx.simulate_keystrokes("enter");
        assert_eq!(text(&composer, cx), "kept");
    }

    #[gpui_kit::test]
    fn a_message_too_long_for_the_server_is_kept_and_said(cx: &mut TestAppContext) {
        let server = Server::start();
        let (composer, _, cx) = window(&server.outbox, cx);
        let fill = |value: &str, cx: &mut VisualTestContext| {
            let input = composer.read_with(cx, |composer, _| composer.input.clone());
            input.update_in(cx, |input, window, cx| input.set_value(value.to_owned(), window, cx));
            cx.run_until_parked();
            cx.simulate_keystrokes("enter");
        };
        // counted as the server does, in UTF-16 units: an emoji is two
        let long = "😀".repeat(250_001);
        fill(&long, cx);
        assert_eq!(server.sent(), []);
        assert_eq!(text(&composer, cx), long);
        cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("composer-note").is_some());
        });
        let most = "a".repeat(500_000);
        fill(&most, cx);
        assert_eq!(server.sent(), one("a", &most));
        assert_eq!(text(&composer, cx), "");
    }

    #[gpui_kit::test]
    fn a_picture_is_said_not_to_be_handled(cx: &mut TestAppContext) {
        let (outbox, _news) = nowhere();
        let (composer, _, cx) = window(&outbox, cx);
        let said = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| {
                window.render_frame(cx);
                window.try_find("composer-note").is_some()
            })
        };
        assert!(!said(cx));
        paste(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1])), cx);
        assert_eq!(text(&composer, cx), "");
        assert!(said(cx));
        cx.simulate_input("x");
        assert!(!said(cx));
    }
}
