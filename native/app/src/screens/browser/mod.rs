//! The live browser picture: the newest picture of the session's browser (or of the Mac app it uses), and the
//! clicks, drags, scrolls, keys and accents over it sent back to the page. The stream, the decoding and where the
//! pointer is on the page are in `atrium_core::state::workspace::picture`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use atrium_core::Part;
use atrium_core::state::Change;
use atrium_core::state::workspace::picture::{Button as Pressed, Hands, Seen, Source, Stage, Watch, watch};
use rune::tok::{self, type_};
use rune::{Cx, Drag, El, Ime, Key, KeyEvent, Mods, Phase, PhysicalInput, Pixels, PointerButton, PointerEvent, SurfaceFit, Tx, WheelEvent, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Value, json};

use crate::{Atrium, Panel, Place};

/// The element that shows the picture and takes what the user does.
const SCREEN: &str = "screen";

#[derive(Default)]
pub struct Browser {
    /// the picture of the Mac apps is looked at instead of the browser's
    computer: bool,
    live: Option<Live>,
    said: Status,
    hands: Hands,
    /// the size the screen was last laid out at, in points
    area: (f64, f64),
    /// the keyboard goes to the page
    focused: bool,
    since: Option<Instant>,
}

/// One view being watched. Its own pixels and words: a view left behind writes to nobody.
struct Live {
    source: Source,
    pixels: Pixels,
    heard: Arc<Mutex<Option<Status>>>,
    _watch: Watch,
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Status {
    #[default]
    Waiting,
    Shown,
    Unreadable,
    Ended(String),
}

impl Browser {
    /// The pixels and the size of the picture, for the tests and the measures.
    pub fn size(&self) -> (u32, u32) {
        self.live.as_ref().map_or((0, 0), |live| live.pixels.size())
    }

    fn stage(&self, area: (f32, f32)) -> Stage {
        Stage { area: (f64::from(area.0), f64::from(area.1)), picture: self.size() }
    }

    fn now(&mut self) -> f64 {
        self.since.get_or_insert_with(Instant::now).elapsed().as_secs_f64()
    }
}

/// Sends what the user did to the browser watched: nothing for the Mac apps, and nothing kept for later.
fn send(app: &Atrium, input: impl IntoIterator<Item = Value>) {
    let Some(live) = &app.browser.live else { return };
    for one in input {
        if let Some(message) = live.source.input(one) {
            app.outbox.send(&message);
        }
    }
}

fn let_go(app: &mut Atrium) {
    let held = app.browser.hands.let_go();
    send(app, held);
}

/// Watches the view of the session that is open, when this part is the one shown; `again` even if it is already.
fn follow(app: &mut Atrium, again: bool) {
    let wanted = app.state.opened().filter(|_| app.part == Some(Part::Picture)).map(|session| {
        let session = session.to_owned();
        if app.browser.computer { Source::Computer { session } } else { Source::Browser { session, lane: 0 } }
    });
    if !again && wanted.as_ref() == app.browser.live.as_ref().map(|live| &live.source) {
        return;
    }
    let_go(app);
    app.browser.live = None;
    app.browser.said = Status::Waiting;
    let (Some(source), Some(link)) = (wanted, app.link.clone()) else { return };
    let pixels = Pixels::new();
    let heard: Arc<Mutex<Option<Status>>> = Arc::default();
    let (drawn, told, waker) = (pixels.clone(), heard.clone(), app.waker.clone());
    let mut last = Status::Waiting;
    let watch = watch(link, source.clone(), move |seen| {
        let (status, spare) = match seen {
            // drawn by the next frame, without the view being built again
            Seen::Picture(frame) => (Status::Shown, drawn.replace(frame.width, frame.height, frame.rgba)),
            Seen::Unreadable => (Status::Unreadable, Vec::new()),
            Seen::Ended(why) => (Status::Ended(why), Vec::new()),
        };
        if status != last {
            last = status.clone();
            *told.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(status);
            if let Some(wake) = &waker {
                wake();
            }
        }
        spare
    });
    app.browser.live = Some(Live { source, pixels, heard, _watch: watch });
}

/// The key as a browser names it (KeyboardEvent.key and .code); None for one a page has no use for. The code is the one
/// of a US keyboard, empty for what is neither a letter nor a digit: it counts only when Rune gives no physical key.
fn named(key: &Key) -> Option<(String, String)> {
    let typed = |text: String| {
        let mut letters = text.chars();
        let code = match (letters.next(), letters.next()) {
            (Some(' '), None) => "Space".to_owned(),
            (Some(letter), None) if letter.is_ascii_alphabetic() => format!("Key{}", letter.to_ascii_uppercase()),
            (Some(digit), None) if digit.is_ascii_digit() => format!("Digit{digit}"),
            _ => String::new(),
        };
        Some((text, code))
    };
    let name = match key {
        Key::Text(text) => return typed(text.clone()),
        Key::Command(letter) => return typed(letter.to_string()),
        Key::Function(number) => return Some((format!("F{number}"), format!("F{number}"))),
        Key::Enter => "Enter",
        Key::Backspace => "Backspace",
        Key::Delete => "Delete",
        Key::Left => "ArrowLeft",
        Key::Right => "ArrowRight",
        Key::Up => "ArrowUp",
        Key::Down => "ArrowDown",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Insert => "Insert",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        _ => return None,
    };
    Some((name.to_owned(), name.to_owned()))
}

/// The bits of CDP: alt 1, ctrl 2, meta 4, shift 8.
fn modifiers(mods: Mods) -> u8 {
    // off macOS `cmd` is the Control key, which `ctrl` says already
    let meta = mods.logo || (mods.cmd && !mods.ctrl);
    u8::from(mods.alt) | u8::from(mods.ctrl) << 1 | u8::from(meta) << 2 | u8::from(mods.shift) << 3
}

/// Quit, close, hide and minimise stay the app's; paste comes back as the text of the clipboard.
fn kept_by_app(event: &KeyEvent) -> bool {
    event.mods.cmd && matches!(event.key, Key::Command('q' | 'w' | 'h' | 'm' | 'v'))
}

fn key_down(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    if kept_by_app(event) {
        return false;
    }
    let Some((name, code)) = named(&event.key) else { return false };
    let code = tx.physical_key().and_then(rune::dom_code).unwrap_or(&code);
    let input = app.browser.hands.key_down(&name, code, modifiers(event.mods));
    send(app, [input]);
    true
}

/// The release of a physical key. `on_key_up` alone would miss some: a key let go after shift can come up as a dead one,
/// which has no name.
fn physical(app: &mut Atrium, event: &PhysicalInput, _: &mut Tx) -> bool {
    let PhysicalInput::Key { key, mods, pressed: false, .. } = event else { return false };
    let Some(code) = rune::dom_code(*key) else { return false };
    let input = app.browser.hands.key_up("", code, modifiers(*mods));
    let taken = input.is_some();
    send(app, input);
    taken
}

/// The release of a key Rune gives no physical code for.
fn key_up(app: &mut Atrium, event: &KeyEvent, _: &mut Tx) -> bool {
    let Some((name, code)) = named(&event.key) else { return false };
    let input = app.browser.hands.key_up(&name, &code, modifiers(event.mods));
    let taken = input.is_some();
    send(app, input);
    taken
}

fn drag(app: &mut Atrium, drag: &mut Drag, tx: &mut Tx) {
    let stage = app.browser.stage((drag.w, drag.h));
    let at = (f64::from(drag.x), f64::from(drag.y));
    let held = modifiers(tx.mods());
    let input = match drag.phase {
        Phase::Down => {
            tx.focus(SCREEN, false);
            let button = match tx.button() {
                PointerButton::Secondary => Pressed::Right,
                PointerButton::Middle => Pressed::Middle,
                _ => Pressed::Left,
            };
            app.browser.hands.press(&stage, at, button, drag.clicks, held)
        }
        Phase::Move => {
            let now = app.browser.now();
            app.browser.hands.drag(&stage, at, held, now)
        }
        Phase::Up => app.browser.hands.release(&stage, at, drag.clicks, held),
    };
    send(app, input);
}

fn hover(app: &mut Atrium, pointer: PointerEvent, tx: &mut Tx) {
    let stage = app.browser.stage((pointer.w, pointer.h));
    let now = app.browser.now();
    let input = app.browser.hands.hover(&stage, (f64::from(pointer.x), f64::from(pointer.y)), modifiers(tx.mods()), now);
    send(app, input);
    // nothing of the window changes
    tx.live_only();
}

fn wheel(app: &mut Atrium, wheel: WheelEvent, _: &mut Tx) -> bool {
    let stage = Stage { area: app.browser.area, picture: app.browser.size() };
    // Rune says where the content goes, a browser where the page scrolls to
    let delta = (0.0 - f64::from(wheel.dx), 0.0 - f64::from(wheel.dy));
    if delta != (0.0, 0.0) {
        send(app, app.browser.hands.wheel(&stage, (f64::from(wheel.x), f64::from(wheel.y)), delta));
    }
    true
}

impl Place for Browser {
    fn changed(app: &mut Atrium, _: &Change, _: &mut Tx) {
        follow(app, false);
    }

    fn poll(app: &mut Atrium, _: f64, _: &mut Tx) -> bool {
        let Some(status) = app.browser.live.as_ref().and_then(|live| live.heard.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()) else { return false };
        app.browser.said = status;
        true
    }

    /// What a dead key or an input method composed (`App::on_ime`).
    fn ime(app: &mut Atrium, ime: &Ime, _: &mut Tx) -> bool {
        if !app.browser.focused {
            return false;
        }
        if let Ime::Commit(words) = ime
            && !words.is_empty()
        {
            send(app, [json!({ "kind": "text", "text": words })]);
        }
        true
    }

    /// The clipboard, pasted while the page has the keyboard (the window's root hears it).
    fn paste(app: &mut Atrium, words: &str, _: &mut Tx) -> bool {
        if app.part != Some(Part::Picture) || !app.browser.focused || words.is_empty() {
            return false;
        }
        send(app, [json!({ "kind": "text", "text": words })]);
        true
    }
}

impl Panel for Browser {
    // ponytail: one picture at a time, the focused session's; a map by session when two are watched side by side
    fn of(app: &Atrium, _: &str, _: &mut Cx<Atrium>) -> El {
        let me = &app.browser;
        let dark = !app.look.theme.light;
        let t = tok::theme(dark);
        let kit = Kit::neutral(dark);
        let source = |key: &str, words: &str, computer: bool| {
            let shown = me.computer == computer;
            Button::new(words).variant(if shown { ButtonVariant::Neutral } else { ButtonVariant::Ghost }).build(&kit).key(key).role("tab").a11y_selected(shown).on_press(
                move |app: &mut Atrium, _: &mut Tx| {
                    app.browser.computer = computer;
                    follow(app, false);
                },
            )
        };
        let words = match &me.said {
            _ if me.live.is_none() => "No session is open.",
            Status::Waiting => "Waiting for the picture.",
            Status::Shown => "",
            Status::Unreadable => "A picture could not be read: the one before stays.",
            Status::Ended(why) => why,
        };
        let mut header = row().w_full().gap(8.0).items_center().child(source("source-browser", "Browser", false)).child(source("source-computer", "Mac apps", true));
        if !words.is_empty() {
            header = header.child(row().key("picture-status").role("status").label(words.to_owned()).child(text(words.to_owned()).font(type_::BODY).color(t.text_secondary)));
        }
        if matches!(me.said, Status::Ended(_)) {
            header = header.child(Button::new("Show again").build(&kit).key("show-again").on_press(|app: &mut Atrium, _: &mut Tx| follow(app, true)));
        }
        let mut body = col().w_full().grow(1.0).min_h(0.0);
        if let Some(live) = &me.live {
            let screen = el().key(SCREEN).w_full().grow(1.0).min_h(0.0).pixels_fit(&live.pixels, SurfaceFit::Fit).on_layout(|app: &mut Atrium, [_, _, width, height]| {
                app.browser.area = (f64::from(width), f64::from(height));
            });
            let screen = match live.source {
                Source::Computer { .. } => screen.role("image").label("The app the session's agent uses"),
                Source::Browser { .. } => {
                    let screen = screen
                        .role("application")
                        .label("The session's browser: click, type and scroll in the page")
                        .focusable(true)
                        .pointer_buttons([PointerButton::Primary, PointerButton::Secondary, PointerButton::Middle])
                        .on_drag(drag)
                        .on_pointer_move_local(hover)
                        .on_wheel(wheel)
                        .on_key(key_down)
                        .on_key_up(key_up)
                        .on_physical_input(physical)
                        .on_focus_change(|app: &mut Atrium, focused, _: &mut Tx| {
                            app.browser.focused = focused;
                            if !focused {
                                let_go(app);
                            }
                        });
                    // turns the input method on, for dead keys and compositions
                    if me.focused { screen.child(el().size(1.0, 1.0).ime_cursor()) } else { screen }
                }
            };
            body = body.child(screen);
        }
        col().key("picture").role("region").label("Picture").w_full().grow(1.0).min_h(0.0).padding(12.0).gap(8.0).child(header).child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app as app_of;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::time::{Duration, Instant};

    use atrium_core::net::link::{self, Link};
    use rune::{Env, Ime, Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, PointerButton, Runtime};
    use serde_json::{Value, json};

    /// 2 × 1: a red pixel, a blue one.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248,
        207, 0, 4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    /// A server with one session: it pairs, talks on the WebSocket and streams the views.
    struct Fake {
        /// the request line of each view asked for, and where its bytes are written
        views: Receiver<(String, Sender<Vec<u8>>)>,
        /// what the window sent
        sent: Receiver<Value>,
    }

    fn fake() -> (Link, Fake) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let (view, views) = channel();
        let (message, sent) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (view, message) = (view.clone(), message.clone());
                std::thread::spawn(move || serve(stream, &view, &message));
            }
        });
        (link, Fake { views, sent })
    }

    fn serve(mut stream: TcpStream, view: &Sender<(String, Sender<Vec<u8>>)>, message: &Sender<Value>) {
        let mut head = [0; 2048];
        let read = stream.peek(&mut head).unwrap_or(0);
        let head_text = String::from_utf8_lossy(&head[..read]).into_owned();
        if head_text.starts_with("GET /ws ") {
            let mut socket = tungstenite::accept(stream).unwrap();
            let hello = json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] });
            socket.send(tungstenite::Message::text(hello.to_string())).unwrap();
            while let Ok(one) = socket.read() {
                if let tungstenite::Message::Text(text) = one {
                    let value: Value = serde_json::from_str(&text).unwrap();
                    if value["t"] == "browserInput" {
                        let _ = message.send(value);
                    }
                }
            }
            return;
        }
        assert!(stream.read(&mut head).unwrap() > 0);
        if head_text.starts_with("GET /pair") {
            let _ = write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let (write, writes) = channel::<Vec<u8>>();
        let _ = view.send((head_text.lines().next().unwrap_or_default().to_owned(), write));
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n--frame\r\nContent-Type: image/png\r\n\r\n");
        for bytes in writes {
            if stream.write_all(&bytes).is_err() {
                return;
            }
        }
    }

    fn picture(data: &[u8]) -> Vec<u8> {
        [data, b"\r\n--frame\r\nContent-Type: image/png\r\n\r\n"].concat()
    }

    fn window() -> (Runtime<Atrium>, Fake) {
        let (link, fake) = fake();
        let (outbox, news) = link::start(link.clone());
        let mut rt = app_of(Atrium::new(outbox, news, Some(link), Some(Part::Picture))).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        (rt, fake)
    }

    fn until(rt: &mut Runtime<Atrium>, what: &str, done: impl Fn(&Runtime<Atrium>, &str) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            rt.frame(1.0 / 60.0);
            let tree = rt.accessibility_json().to_string();
            if done(rt, &tree) {
                return;
            }
            assert!(Instant::now() < end, "{what}: {tree}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The window with a picture shown, the server's end of its view, and where the picture is: its middle and
    /// its left, top, width and height (2:1, centred in the screen).
    struct Shown {
        rt: Runtime<Atrium>,
        fake: Fake,
        view: Sender<Vec<u8>>,
        middle: (f32, f32),
        rect: [f32; 4],
    }

    fn shown() -> Shown {
        let (mut rt, fake) = window();
        let mut asked = None;
        let end = Instant::now() + Duration::from_secs(10);
        while asked.is_none() {
            rt.frame(1.0 / 60.0);
            asked = fake.views.recv_timeout(Duration::from_millis(5)).ok();
            assert!(Instant::now() < end, "no view asked for");
        }
        let (request, view) = asked.unwrap();
        assert_eq!(request, "GET /browser/a/view?lane=0 HTTP/1.0");
        view.send(picture(PNG)).unwrap();
        until(&mut rt, "the picture", |rt, tree| rt.state.browser.size() == (2, 1) && !tree.contains("Waiting for the picture"));
        rt.frame(1.0 / 60.0);
        let [x, y, w, h] = rt.presented("screen").expect("the screen").0;
        let height = w / 2.0;
        assert!(height < h, "bands above and under: {w} × {h}");
        Shown { rt, fake, view, middle: (x + w / 2.0, y + h / 2.0), rect: [x, y + (h - height) / 2.0, w, height] }
    }

    impl Shown {
        /// What the window sent since the last time: the inputs only.
        fn sent(&mut self) -> Vec<Value> {
            self.rt.frame(1.0 / 60.0);
            let mut sent = Vec::new();
            while let Ok(one) = self.fake.sent.recv_timeout(Duration::from_millis(200)) {
                assert_eq!((&one["sessionId"], &one["lane"]), (&json!("a"), &json!(0)));
                sent.push(one["input"].clone());
                self.rt.frame(1.0 / 60.0);
            }
            sent
        }

        fn click(&mut self, x: f32, y: f32) {
            self.rt.pointer_down(x, y);
            self.rt.frame(1.0 / 60.0);
            self.rt.pointer_up(x, y);
            self.rt.frame(1.0 / 60.0);
        }
    }

    fn brief(input: &Value) -> String {
        match input["kind"].as_str().unwrap() {
            "mouse" => format!("{} {} {} {} {}", input["type"].as_str().unwrap(), input["button"].as_str().unwrap(), input["clicks"], input["x"], input["y"]),
            "key" => format!("{} {} {} {}", input["type"].as_str().unwrap(), input["key"].as_str().unwrap(), input["code"].as_str().unwrap(), input["modifiers"]),
            "text" => format!("text {}", input["text"].as_str().unwrap()),
            _ => format!("wheel {} {} {} {}", input["x"], input["y"], input["dx"], input["dy"]),
        }
    }

    fn briefs(sent: Vec<Value>) -> Vec<String> {
        sent.iter().map(brief).filter(|one| !one.starts_with("mouseMoved none")).collect()
    }

    fn key(key: Key) -> KeyEvent {
        KeyEvent { key, mods: Mods::NONE }
    }

    #[test]
    fn a_key_of_the_window_is_named_as_a_browser_names_it() {
        let named = |key| named(&key).map(|(name, code)| format!("{name}/{code}"));
        for (given, want) in [
            (Key::Text("a".into()), "a/KeyA"),
            (Key::Text("A".into()), "A/KeyA"),
            (Key::Text("é".into()), "é/"),
            (Key::Text("1".into()), "1/Digit1"),
            (Key::Text(" ".into()), " /Space"),
            (Key::Command('c'), "c/KeyC"),
            (Key::Enter, "Enter/Enter"),
            (Key::Backspace, "Backspace/Backspace"),
            (Key::Left, "ArrowLeft/ArrowLeft"),
            (Key::Down, "ArrowDown/ArrowDown"),
            (Key::PageDown, "PageDown/PageDown"),
            (Key::Escape, "Escape/Escape"),
            (Key::Tab, "Tab/Tab"),
            (Key::Function(5), "F5/F5"),
        ] {
            assert_eq!(named(given.clone()).as_deref(), Some(want), "{given:?}");
        }
        assert_eq!(named(Key::CapsLock), None);
    }

    #[test]
    fn the_modifiers_are_counted_as_chrome_counts_them() {
        let with = |mods: Mods| modifiers(mods);
        assert_eq!(with(Mods::NONE), 0);
        assert_eq!(with(Mods { alt: true, ..Mods::NONE }), 1);
        assert_eq!(with(Mods { ctrl: true, ..Mods::NONE }), 2);
        assert_eq!(with(Mods { cmd: true, logo: true, shift: true, ..Mods::NONE }), 12);
        // off macOS, `cmd` is Control
        assert_eq!(with(Mods { cmd: true, ctrl: true, ..Mods::NONE }), 2);
    }

    #[test]
    fn the_picture_fills_the_part_and_says_what_it_waits_for() {
        let (mut rt, fake) = window();
        until(&mut rt, "asked", |_, tree| tree.contains("Waiting for the picture"));
        let (_, view) = fake.views.recv_timeout(Duration::from_secs(10)).unwrap();
        view.send(picture(PNG)).unwrap();
        until(&mut rt, "shown", |_, tree| !tree.contains("Waiting for the picture"));
        let [_, top, width, height] = rt.presented("screen").unwrap().0;
        assert!(width > 1100.0 && height > 600.0 && top + height <= 800.0, "{width} × {height} at {top}");
        view.send(picture(b"spoilt")).unwrap();
        until(&mut rt, "unreadable", |_, tree| tree.contains("A picture could not be read"));
        view.send(picture(PNG)).unwrap();
        until(&mut rt, "read again", |_, tree| !tree.contains("A picture could not be read"));
    }

    #[test]
    fn a_click_a_double_click_a_right_click_and_a_drag_reach_the_page() {
        let mut it = shown();
        let (x, y) = it.middle;
        it.click(x, y);
        it.click(x, y);
        assert_eq!(briefs(it.sent()), ["mousePressed left 1 0.5 0.5", "mouseReleased left 1 0.5 0.5", "mousePressed left 2 0.5 0.5", "mouseReleased left 2 0.5 0.5"]);
        std::thread::sleep(Duration::from_millis(600));
        it.rt.button_down(x, y, PointerButton::Secondary);
        it.rt.frame(1.0);
        it.rt.button_up(x, y, PointerButton::Secondary);
        assert_eq!(briefs(it.sent()), ["mousePressed right 1 0.5 0.5", "mouseReleased right 1 0.5 0.5"]);
        let [left, top, width, _] = it.rect;
        it.rt.pointer_down(x, y);
        it.rt.frame(1.0);
        it.rt.pointer_move(left + width * 0.75, y);
        it.rt.frame(1.0);
        // let go outside the picture
        it.rt.pointer_up(left + width * 0.75, top - 4.0);
        assert_eq!(briefs(it.sent()), ["mousePressed left 1 0.5 0.5", "mouseMoved left 0 0.75 0.5", "mouseReleased left 1 0.75 0.0"]);
        // over a band, nothing is pressed
        it.click(x, top - 4.0);
        assert!(briefs(it.sent()).is_empty());
    }

    #[test]
    fn the_wheel_scrolls_the_page() {
        let mut it = shown();
        let (x, y) = it.middle;
        // the fingers move the content up: the page goes down
        it.rt.wheel_xy(x, y, 0.0, -120.0);
        assert_eq!(briefs(it.sent()), ["wheel 0.5 0.5 0.0 120.0"]);
    }

    #[test]
    fn keys_accents_and_pastes_reach_the_page_once_the_picture_is_clicked() {
        let mut it = shown();
        let (x, y) = it.middle;
        it.click(x, y);
        it.sent();
        for one in [Key::Text("é".into()), Key::Enter, Key::Tab, Key::Escape] {
            it.rt.key(key(one.clone()));
            it.rt.frame(1.0 / 60.0);
            it.rt.key_up(key(one));
            it.rt.frame(1.0 / 60.0);
        }
        assert_eq!(
            briefs(it.sent()),
            [
                "keyDown é  0",
                "keyUp é  0",
                "keyDown Enter Enter 0",
                "keyUp Enter Enter 0",
                "keyDown Tab Tab 0",
                "keyUp Tab Tab 0",
                "keyDown Escape Escape 0",
                "keyUp Escape Escape 0"
            ]
        );
        // what a dead key or a Japanese keyboard composes comes through the input method
        it.rt.ime(Ime::Preedit("^".into(), None, Vec::new()));
        it.rt.ime(Ime::Commit("ê".into()));
        assert_eq!(briefs(it.sent()), ["text ê"]);
        it.rt.paste("two words");
        assert_eq!(briefs(it.sent()), ["text two words"]);
    }

    #[test]
    fn a_shifted_key_is_let_go_even_when_shift_went_up_first() {
        let mut it = shown();
        let (x, y) = it.middle;
        it.click(x, y);
        it.sent();
        let shift = Mods { shift: true, ..Mods::NONE };
        let release = |code| PhysicalInput::Key { key: code, mods: Mods::NONE, pressed: false, repeat: false, text: None, consumed_mods: Mods::NONE };
        // a US keyboard: ! comes back up as 1
        it.rt.key_with(KeyEvent { key: Key::Text("!".into()), mods: shift }, PhysicalKeyCode::Digit1, Some('1'));
        it.rt.frame(1.0 / 60.0);
        it.rt.physical_key_input(release(PhysicalKeyCode::Digit1), key(Key::Text("1".into())), Some('1'));
        assert_eq!(briefs(it.sent()), ["keyDown ! Digit1 8", "keyUp ! Digit1 0"]);
        // a German one: ° comes back up as a dead ^, which has no name
        it.rt.key_with(KeyEvent { key: Key::Text("°".into()), mods: shift }, PhysicalKeyCode::Backquote, None);
        it.rt.frame(1.0 / 60.0);
        it.rt.physical_input(release(PhysicalKeyCode::Backquote));
        assert_eq!(briefs(it.sent()), ["keyDown ° Backquote 8", "keyUp ° Backquote 0"]);
        // one that was not pressed over the picture
        it.rt.physical_input(release(PhysicalKeyCode::KeyE));
        assert!(briefs(it.sent()).is_empty());
    }

    #[test]
    fn the_apps_own_shortcuts_stay_with_the_app() {
        let mut it = shown();
        let (x, y) = it.middle;
        it.click(x, y);
        it.sent();
        let command = |c| KeyEvent { key: Key::Command(c), mods: Mods { cmd: true, logo: true, ..Mods::NONE } };
        for c in ['q', 'w', 'h', 'm'] {
            it.rt.key(command(c));
            it.rt.frame(1.0 / 60.0);
        }
        assert!(briefs(it.sent()).is_empty());
        it.rt.key(command('a'));
        assert_eq!(briefs(it.sent()), ["keyDown a KeyA 4"]);
        // ⌘V is Rune's: it reads the clipboard, which comes back through `paste`
        it.rt.key(command('v'));
        assert!(briefs(it.sent()).is_empty());
    }

    #[test]
    fn leaving_the_picture_lets_go_of_what_is_held() {
        let mut it = shown();
        let (x, y) = it.middle;
        it.rt.pointer_down(x, y);
        it.rt.frame(1.0 / 60.0);
        it.rt.key(key(Key::Text("a".into())));
        it.rt.frame(1.0 / 60.0);
        // the window loses the pointer, then the keyboard goes elsewhere
        it.rt.cancel_pointer();
        assert_eq!(briefs(it.sent()), ["mousePressed left 1 0.5 0.5", "keyDown a KeyA 0", "mouseReleased left 1 0.5 0.5"]);
        let [bx, by, bw, bh] = it.rt.presented("source-browser").expect("the button").0;
        it.click(bx + bw / 2.0, by + bh / 2.0);
        assert_eq!(briefs(it.sent()), ["keyUp a KeyA 0"]);
        it.rt.key(key(Key::Text("b".into())));
        assert!(briefs(it.sent()).is_empty(), "no key goes to the page once it is left");
    }

    #[test]
    fn a_closed_browser_is_said_and_shown_again_when_asked() {
        let mut it = shown();
        drop(std::mem::replace(&mut it.view, channel().0));
        until(&mut it.rt, "stopped", |_, tree| tree.contains("The picture stopped"));
        // nothing is asked again by itself
        std::thread::sleep(Duration::from_millis(300));
        it.rt.frame(1.0);
        assert!(it.fake.views.try_recv().is_err());
        let [x, y, w, h] = it.rt.presented("show-again").expect("the button").0;
        it.click(x + w / 2.0, y + h / 2.0);
        let (request, view) = it.fake.views.recv_timeout(Duration::from_secs(10)).expect("asked again");
        assert_eq!(request, "GET /browser/a/view?lane=0 HTTP/1.0");
        view.send(picture(PNG)).unwrap();
        until(&mut it.rt, "shown again", |_, tree| !tree.contains("The picture stopped") && !tree.contains("Waiting"));
    }

    #[test]
    fn the_picture_of_the_mac_apps_is_looked_at_only() {
        let mut it = shown();
        let [x, y, w, h] = it.rt.presented("source-computer").expect("the button").0;
        it.click(x + w / 2.0, y + h / 2.0);
        let (request, view) = it.fake.views.recv_timeout(Duration::from_secs(10)).expect("asked");
        assert_eq!(request, "GET /computer/a/view HTTP/1.0");
        view.send(picture(PNG)).unwrap();
        until(&mut it.rt, "shown", |_, tree| !tree.contains("Waiting"));
        let (x, y) = it.middle;
        it.click(x, y);
        it.rt.key(key(Key::Enter));
        it.rt.wheel_xy(x, y, 0.0, -10.0);
        assert!(it.sent().is_empty());
    }

    // What follows needs a throwaway server (native/tools/serve.ts) and the Chrome it starts headless, on a made up
    // page of this computer. ATRIUM_PAIR='<its link>', then:
    //   cargo test --release -p atrium-rune --features tooling --lib real_browser -- --ignored --nocapture

    /// The made up pages; what they say comes back as words.
    fn site() -> (String, Receiver<String>) {
        const PAGE: &str = r#"<!doctype html><meta charset=utf-8><title>Made up page</title>
<style>body{margin:0;height:3000px;font:40px sans-serif;background:#fff}div,button,input{position:absolute;box-sizing:border-box}
button{left:100px;top:100px;width:600px;height:200px;font-size:60px}input{left:100px;top:400px;width:900px;height:150px;font-size:80px}
#d{left:1100px;top:100px;width:600px;height:400px;background:#cde}</style>
<button id=b>Count</button><input id=i autocomplete=off><div id=d>drag</div>
<script>const say=w=>fetch('/said?'+encodeURIComponent(w)),b=document.getElementById('b'),i=document.getElementById('i'),d=document.getElementById('d');let n=0,from=null;
b.onclick=e=>say('click '+(++n)+' detail '+e.detail);b.ondblclick=()=>say('double');b.oncontextmenu=e=>{e.preventDefault();say('context')};
i.oninput=()=>say('value '+i.value);i.onkeydown=e=>{if(e.key==='Enter')say('enter '+i.value)};
i.onkeyup=e=>{if(e.key==='!')say('up '+e.code)};
d.onmousedown=e=>from=e.clientX;document.onmouseup=e=>{if(from!==null)say('dragged '+Math.round((e.clientX-from)/10)*10);from=null};
addEventListener('scrollend',()=>say('scrolled '+(scrollY>0)));say('loaded')</script>"#;
        // a page that redraws at every frame, with the time it was drawn in black and white blocks at the top
        const MOVING: &str = r#"<!doctype html><title>Moving</title><body style=margin:0><canvas id=c width=1920 height=1080></canvas>
<script>const g=c.getContext('2d');function draw(){const now=Date.now();g.fillStyle='#fff';g.fillRect(0,0,1920,1080);
for(let k=0;k<300;k++){g.fillStyle=`hsl(${(k*37+now/20)%360},70%,50%)`;g.fillRect((k*97+now/3)%1900,60+(k*53+now/5)%1000,60,40);g.fillStyle='#000';g.fillText('line '+k,(k*97+now/3)%1900,60+(k*53+now/5)%1000)}
for(let bit=0;bit<42;bit++){g.fillStyle=Math.floor(now/2**bit)%2?'#000':'#fff';g.fillRect(bit*40,0,40,40)}requestAnimationFrame(draw)}draw();fetch('/said?loaded')</script>"#;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://127.0.0.1:{}/", listener.local_addr().unwrap().port());
        let (say, said) = channel();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let say = say.clone();
                std::thread::spawn(move || {
                    let mut head = [0; 4096];
                    let Ok(read) = stream.read(&mut head) else { return };
                    let path = String::from_utf8_lossy(&head[..read]).split_whitespace().nth(1).unwrap_or_default().to_owned();
                    if let Some(words) = path.strip_prefix("/said?") {
                        let _ = say.send(decoded(words));
                    }
                    let body = match path.as_str() {
                        "/" => PAGE,
                        "/moving" => MOVING,
                        _ => "",
                    };
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        (address, said)
    }

    /// What `encodeURIComponent` wrote.
    fn decoded(words: &str) -> String {
        let mut bytes = Vec::new();
        let mut rest = words.bytes();
        while let Some(byte) = rest.next() {
            if byte == b'%' {
                let hex: String = rest.by_ref().take(2).map(char::from).collect();
                bytes.push(u8::from_str_radix(&hex, 16).unwrap());
            } else {
                bytes.push(byte);
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn navigate(state: &Atrium, url: &str) {
        let session = state.state.opened().expect("a session");
        assert!(state.outbox.send(&json!({ "t": "browser", "sessionId": session, "lane": 0, "action": { "kind": "navigate", "url": url } })));
    }

    fn real() -> (Atrium, Link) {
        let link = Link::pair().expect("ATRIUM_PAIR: the link of native/tools/serve.ts");
        let (outbox, news) = link::start(link.clone());
        (Atrium::new(outbox, news, Some(link.clone()), Some(Part::Picture)), link)
    }

    #[test]
    #[ignore = "needs a throwaway server and Chrome"]
    fn a_real_browser_takes_what_the_window_sends() {
        let (address, said) = site();
        let (atrium, _) = real();
        let mut rt = app_of(atrium).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        until(&mut rt, "the first picture", |rt, _| rt.state.browser.size().0 > 0);
        navigate(&rt.state, &address);
        let heard = |rt: &mut Runtime<Atrium>, want: &str| {
            let end = Instant::now() + Duration::from_secs(20);
            let mut others = Vec::new();
            loop {
                rt.frame(1.0 / 60.0);
                match said.recv_timeout(Duration::from_millis(5)) {
                    Ok(words) if words == want => return println!("the page: {words}"),
                    Ok(words) => others.push(words),
                    Err(_) => assert!(Instant::now() < end, "the page did not say {want:?}, only {others:?}"),
                }
            }
        };
        heard(&mut rt, "loaded");
        until(&mut rt, "a picture of the page", |rt, tree| rt.state.browser.size() == (1920, 1080) && !tree.contains("Waiting"));
        let [x, y, w, h] = rt.presented("screen").unwrap().0;
        let scale = (w / 1920.0).min(h / 1080.0);
        let at = |px: f32, py: f32| (x + (w - 1920.0 * scale) / 2.0 + px * scale, y + (h - 1080.0 * scale) / 2.0 + py * scale);
        let press = |rt: &mut Runtime<Atrium>, (x, y): (f32, f32)| {
            rt.pointer_down(x, y);
            rt.frame(1.0 / 60.0);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        let tap = |rt: &mut Runtime<Atrium>, one: Key| {
            rt.key(key(one.clone()));
            rt.frame(1.0 / 60.0);
            rt.key_up(key(one));
            rt.frame(1.0 / 60.0);
        };
        press(&mut rt, at(400.0, 200.0));
        heard(&mut rt, "click 1 detail 1");
        press(&mut rt, at(400.0, 200.0));
        heard(&mut rt, "double");
        let (bx, by) = at(400.0, 200.0);
        rt.button_down(bx, by, PointerButton::Secondary);
        rt.frame(1.0 / 60.0);
        rt.button_up(bx, by, PointerButton::Secondary);
        heard(&mut rt, "context");
        let (from, to) = (at(1150.0, 300.0), at(1450.0, 300.0));
        rt.pointer_down(from.0, from.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_move(to.0, to.1);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(to.0, to.1);
        rt.frame(1.0 / 60.0);
        heard(&mut rt, "dragged 300");
        press(&mut rt, at(500.0, 475.0));
        tap(&mut rt, Key::Text("é".into()));
        heard(&mut rt, "value é");
        rt.ime(Ime::Commit("ê".into()));
        heard(&mut rt, "value éê");
        // shift goes up first, and the key comes back up as 1
        rt.key_with(KeyEvent { key: Key::Text("!".into()), mods: Mods { shift: true, ..Mods::NONE } }, PhysicalKeyCode::Digit1, Some('1'));
        heard(&mut rt, "value éê!");
        rt.physical_input(PhysicalInput::Key { key: PhysicalKeyCode::Digit1, mods: Mods::NONE, pressed: false, repeat: false, text: None, consumed_mods: Mods::NONE });
        heard(&mut rt, "up Digit1");
        tap(&mut rt, Key::Backspace);
        heard(&mut rt, "value éê");
        rt.paste(" and more");
        heard(&mut rt, "value éê and more");
        tap(&mut rt, Key::Enter);
        heard(&mut rt, "enter éê and more");
        let (sx, sy) = at(960.0, 800.0);
        rt.wheel_xy(sx, sy, 0.0, -600.0);
        heard(&mut rt, "scrolled true");
        // the browser is closed under the window's feet
        let session = rt.state.state.opened().unwrap().to_owned();
        rt.state.outbox.send(&json!({ "t": "browser", "sessionId": session, "lane": 0, "action": { "kind": "stop" } }));
        until(&mut rt, "the browser closed", |_, tree| tree.contains("The picture stopped"));
        println!("closed browser: said");
    }

    /// When the page drew this picture, from the blocks at its top.
    #[cfg(feature = "tooling")]
    fn drawn_at(pixels: &rune::Pixels) -> Option<u128> {
        pixels.with_rgba(|width, _, rgba| (width == 1920).then(|| (0..42).fold(0_u128, |time, bit| time | u128::from(rgba[(20 * 1920 + bit * 40 + 20) * 4] < 128) << bit)))?
    }

    #[test]
    #[ignore = "needs a throwaway server and Chrome"]
    #[cfg(feature = "tooling")]
    fn a_real_browser_streams_for_a_minute() {
        use rune::tooling::HeadlessStepperConfig;
        let (address, said) = site();
        let (atrium, _) = real();
        // on the GPU, as under a window: each step uploads the picture and draws it
        let config = HeadlessStepperConfig { size: Some((1200., 800.)), scale: 2.0, ..HeadlessStepperConfig::default() };
        let mut window = app_of(atrium).headless_stepper(config).expect("a GPU");
        let end = Instant::now() + Duration::from_secs(20);
        while window.state().picture.size().0 == 0 {
            window.step_by(1.0 / 60.0).unwrap();
            std::thread::sleep(Duration::from_millis(5));
            assert!(Instant::now() < end, "no picture");
        }
        navigate(window.state(), &format!("{address}moving"));
        assert_eq!(said.recv_timeout(Duration::from_secs(20)).as_deref(), Ok("loaded"));
        let start = Instant::now();
        let (mut steps, mut ages) = (Vec::new(), Vec::new());
        // its memory is read from outside: `top -l 1 -pid <this> -stats mem`, the GPU's included
        println!("process {}", std::process::id());
        let (mut last, mut stepped) = (None, Instant::now());
        while start.elapsed() < Duration::from_secs(62) {
            let drawn = window.state().picture.live.as_ref().and_then(|live| drawn_at(&live.pixels));
            if drawn == last || drawn.is_none() {
                std::thread::sleep(Duration::from_millis(1));
                continue;
            }
            last = drawn;
            let from = Instant::now();
            window.step_by((from - stepped).as_secs_f64()).unwrap();
            stepped = from;
            // the first two seconds: Chrome is still loading the page
            if start.elapsed() > Duration::from_secs(2) {
                steps.push(from.elapsed().as_secs_f64() * 1000.0);
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
                ages.push(now.saturating_sub(drawn.unwrap()) as f64);
            }
        }
        let figures = |what: &str, mut all: Vec<f64>| {
            all.sort_by(f64::total_cmp);
            let over = all.iter().filter(|one| **one > 50.0).count();
            println!("{what}: median {:.1} ms, 95th {:.1} ms, worst {:.1} ms, {over} over 50 ms", all[all.len() / 2], all[all.len() * 95 / 100], all[all.len() - 1]);
            all[all.len() - 1]
        };
        println!("{} pictures in 60 s", steps.len());
        let step = figures("drawing a new picture", steps);
        figures("from the page's drawing to the window's", ages);
        assert!(step < 50.0, "a frame took {step} ms");
    }
}
