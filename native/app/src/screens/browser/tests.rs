use super::screen::{Seat, Spot, modifiers, named, zoom_modifiers};
use super::*;
use crate::app as app_of;
use crate::testing::inks;
use snowkite_core::Part;
use snowkite_core::net::link::News;
use snowkite_core::protocol;
use snowkite_core::state::desk::PanelView;
use snowkite_core::words::t;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use rune::{Env, Key, KeyEvent, MagnifyEvent, Mods, PhysicalInput, PhysicalKeyCode, PointerButton, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{self, Link};

/// The element that shows the page of the session's own browser, in its panel.
const SCREEN: &str = "browser-panel-a-0";

/// 2 × 1: a red pixel, a blue one.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248, 207, 0,
    4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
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
        let session = |id: &str| json!({ "id": id, "name": id.to_uppercase(), "title": null, "state": "wait" });
        let hello = json!({ "t": "hello", "browserAvailable": true, "sessions": [session("a"), session("b")] });
        socket.send(tungstenite::Message::text(hello.to_string())).unwrap();
        while let Ok(one) = socket.read() {
            if let tungstenite::Message::Text(text) = one {
                let value: Value = serde_json::from_str(&text).unwrap();
                if ["browserInput", "browser", "accountsBrowser", "pointElement"].iter().any(|kind| value["t"] == *kind) {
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

fn window() -> (Runtime<Snowkite>, Fake) {
    window_of(Some(Part::Picture))
}

/// `part`: the browser alone; none for the whole window.
fn window_of(part: Option<Part>) -> (Runtime<Snowkite>, Fake) {
    let (link, fake) = fake();
    let (outbox, news) = link::start(link.clone());
    let mut rt = app_of(Snowkite::new(outbox, news, Some(link), part)).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.window_focus(true);
    rt.frame(0.0);
    (rt, fake)
}

fn until(rt: &mut Runtime<Snowkite>, what: &str, done: impl Fn(&Runtime<Snowkite>, &str) -> bool) {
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

/// The server says something.
fn says(rt: &mut Runtime<Snowkite>, message: Value) {
    let message = protocol::parse(&message.to_string()).expect("a message");
    rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
    settled(rt);
}

fn settled(rt: &mut Runtime<Snowkite>) {
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Another browser of the session is chosen, as its tab does.
fn lane(rt: &mut Runtime<Snowkite>, lane: u64) {
    rt.update(|app, tx| app.act(tx, |desk| desk.show_lane("a", lane)));
    settled(rt);
}

/// The browser of a lane runs, on this page.
fn runs(session: &str, lane: u64, url: &str, more: Value) -> Value {
    let mut browser = json!({ "tabs": [{ "id": "one", "url": url, "title": "Made up" }], "active": "one", "format": "desktop", "typing": false });
    browser.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    json!({ "t": "browser", "sessionId": session, "lane": lane, "browser": browser })
}

fn size_of(app: &Snowkite, spot: &Spot) -> (u32, u32) {
    app.browser.views.get(spot).map_or((0, 0), screen::View::size)
}

fn panel() -> Spot {
    Spot::new(Seat::Panel, "a", 0)
}

fn tap(rt: &mut Runtime<Snowkite>, key: &str) {
    let [x, y, w, h] = rt.presented(key).unwrap_or_else(|| panic!("{key} is drawn: {}", rt.accessibility_json())).0;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settled(rt);
}

/// The window with a picture shown, the server's end of its view, and where the picture is: its middle and
/// its left, top, width and height (2:1, centred in the screen).
struct Shown {
    rt: Runtime<Snowkite>,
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
    says(&mut rt, runs("a", 0, "https://made.up/", json!({})));
    until(&mut rt, "the picture", |rt, _| size_of(&rt.state, &panel()) == (2, 1));
    rt.frame(1.0 / 60.0);
    let [x, y, w, h] = rt.presented(SCREEN).expect("the screen").0;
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
fn the_picture_fills_the_panel_and_a_spoilt_one_leaves_the_one_before() {
    let (mut rt, fake) = window();
    let starting = t().session.browser.starting;
    until(&mut rt, "asked", |_, tree| tree.contains(starting));
    let (_, view) = fake.views.recv_timeout(Duration::from_secs(10)).unwrap();
    view.send(picture(PNG)).unwrap();
    says(&mut rt, runs("a", 0, "https://made.up/", json!({})));
    until(&mut rt, "shown", |rt, tree| !tree.contains(starting) && size_of(&rt.state, &panel()) == (2, 1));
    let [_, top, width, height] = rt.presented(SCREEN).unwrap().0;
    assert!(width > 1100.0 && height > 600.0 && top + height <= 800.0, "{width} × {height} at {top}");
    view.send(picture(b"spoilt")).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    settled(&mut rt);
    assert_eq!(size_of(&rt.state, &panel()), (2, 1));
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
        ["keyDown é  0", "keyUp é  0", "keyDown Enter Enter 0", "keyUp Enter Enter 0", "keyDown Tab Tab 0", "keyUp Tab Tab 0", "keyDown Escape Escape 0", "keyUp Escape Escape 0"]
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
    let [bx, by, bw, bh] = it.rt.presented("address").expect("the field").0;
    it.click(bx + bw / 2.0, by + bh / 2.0);
    assert_eq!(briefs(it.sent()), ["keyUp a KeyA 0"]);
    it.rt.key(key(Key::Text("b".into())));
    assert!(briefs(it.sent()).is_empty(), "no key goes to the page once it is left");
}

/// What the server was asked of the browsers since the last time.
fn asked(fake: &Fake, rt: &mut Runtime<Snowkite>) -> Vec<Value> {
    rt.frame(1.0 / 60.0);
    let mut asked = vec![];
    while let Ok(one) = fake.sent.recv_timeout(Duration::from_millis(200)) {
        if one["t"] != "browserInput" {
            asked.push(one);
        }
    }
    asked
}

fn tree(rt: &Runtime<Snowkite>) -> String {
    rt.accessibility_json().to_string()
}

#[test]
fn a_closed_browser_says_so_and_opens_again_only_when_asked() {
    let mut it = shown();
    let words = &t().session.browser;
    drop(std::mem::replace(&mut it.view, channel().0));
    says(&mut it.rt, json!({ "t": "browser", "sessionId": "a", "lane": 0, "browser": null }));
    until(&mut it.rt, "closed", |_, tree| tree.contains(words.closed));
    // nothing is asked again by itself
    std::thread::sleep(Duration::from_millis(300));
    settled(&mut it.rt);
    assert!(it.fake.views.try_recv().is_err());
    tap(&mut it.rt, "reopen");
    let (request, view) = it.fake.views.recv_timeout(Duration::from_secs(10)).expect("asked again");
    assert_eq!(request, "GET /browser/a/view?lane=0 HTTP/1.0");
    assert!(tree(&it.rt).contains(words.starting));
    view.send(picture(PNG)).unwrap();
    says(&mut it.rt, runs("a", 0, "https://made.up/", json!({})));
    until(&mut it.rt, "shown again", |rt, tree| !tree.contains(words.closed) && size_of(&rt.state, &panel()) == (2, 1));
}

#[test]
fn a_picture_that_stops_while_the_browser_runs_is_said_too() {
    let mut it = shown();
    drop(std::mem::replace(&mut it.view, channel().0));
    until(&mut it.rt, "stopped", |_, tree| tree.contains(t().session.browser.closed));
    tap(&mut it.rt, "reopen");
    assert!(it.fake.views.recv_timeout(Duration::from_secs(10)).is_ok());
}

#[test]
fn the_server_gone_a_press_says_it_and_nothing_is_kept_for_later() {
    let mut it = shown();
    it.sent();
    it.rt.update(|app, tx| app.hear(News::Gone, tx));
    settled(&mut it.rt);
    let toasts = |rt: &Runtime<Snowkite>| rt.state.state.desk.ui().toasts.len();
    let before = toasts(&it.rt);
    let (x, y) = it.middle;
    it.rt.pointer_move(x, y);
    settled(&mut it.rt);
    assert_eq!(toasts(&it.rt), before, "a pointer that passes says nothing");
    it.click(x, y);
    assert_eq!(toasts(&it.rt), before + 1);
    assert!(it.sent().is_empty());
}

#[test]
fn no_chrome_on_the_computer_is_said_and_no_picture_asked() {
    let (mut rt, fake) = window();
    until(&mut rt, "connected", |rt, _| rt.state.state.opened().is_some());
    fake.views.recv_timeout(Duration::from_secs(10)).expect("asked at first");
    says(&mut rt, json!({ "t": "hello", "browserAvailable": false, "sessions": [{ "id": "a", "name": "A", "state": "wait" }] }));
    assert!(tree(&rt).contains(t().session.browser.missing), "{}", tree(&rt));
    assert!(fake.views.recv_timeout(Duration::from_millis(200)).is_err());
}

fn actions(it: &mut Shown) -> Vec<Value> {
    asked(&it.fake, &mut it.rt).iter().map(|one| one["action"].clone()).collect()
}

#[test]
fn the_bar_goes_back_forward_and_reloads() {
    let mut it = shown();
    for key in ["back", "forward", "reload"] {
        tap(&mut it.rt, key);
    }
    assert_eq!(actions(&mut it), [json!({ "kind": "back" }), json!({ "kind": "forward" }), json!({ "kind": "reload" })]);
}

#[test]
fn the_rest_is_in_its_menu_the_phones_screen_the_floating_window_and_the_stop() {
    let mut it = shown();
    let words = &t().session.browser;
    for name in [words.mobile, words.pip, words.close] {
        assert!(!tree(&it.rt).contains(name), "{name} waits in the menu");
    }
    for (format, next) in [("desktop", "mobile"), ("mobile", "desktop")] {
        says(&mut it.rt, runs("a", 0, "https://made.up/", json!({ "format": format })));
        tap(&mut it.rt, "browser-more-trigger");
        tap(&mut it.rt, "browser-mobile");
        assert_eq!(actions(&mut it), [json!({ "kind": "format", "format": next })]);
    }
    tap(&mut it.rt, "browser-more-trigger");
    tap(&mut it.rt, "browser-stop");
    assert_eq!(actions(&mut it), [json!({ "kind": "stop" })]);
    tap(&mut it.rt, "browser-more-trigger");
    tap(&mut it.rt, "browser-pip");
    assert!(it.rt.state.state.desk.ui().pip.as_ref().is_some_and(|pip| pip.session_id == "a" && pip.lane == 0));
}

#[test]
fn the_menu_is_walked_from_the_keyboard_and_gives_it_back() {
    let mut it = shown();
    it.rt.update(|_, tx| tx.focus("browser-more-trigger", true));
    settled(&mut it.rt);
    it.rt.key(key(Key::Enter));
    settled(&mut it.rt);
    assert!(it.rt.presented("browser-stop").is_some());
    it.rt.key(key(Key::Escape));
    settled(&mut it.rt);
    assert!(it.rt.presented("browser-stop").is_none());
    assert_eq!(it.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key).as_deref(), Some("browser-more-trigger"));
    it.rt.key(key(Key::Enter));
    settled(&mut it.rt);
    it.rt.key(key(Key::End));
    it.rt.key(key(Key::Enter));
    settled(&mut it.rt);
    assert_eq!(actions(&mut it), [json!({ "kind": "stop" })]);
}

fn address(rt: &Runtime<Snowkite>) -> &str {
    rt.state.browser.addresses[&("a".to_owned(), 0)].text()
}

#[test]
fn an_address_typed_goes_to_the_browser_and_the_pages_own_comes_back() {
    let mut it = shown();
    assert_eq!(address(&it.rt), "https://made.up/");
    tap(&mut it.rt, "address");
    // the whole of it was chosen: what is typed takes its place
    it.rt.key(key(Key::Text("made.up/two".into())));
    settled(&mut it.rt);
    assert_eq!(address(&it.rt), "made.up/two");
    // the page moves meanwhile: what is typed stays
    says(&mut it.rt, runs("a", 0, "https://made.up/moved", json!({})));
    assert_eq!(address(&it.rt), "made.up/two");
    it.rt.key(key(Key::Enter));
    settled(&mut it.rt);
    assert_eq!(asked(&it.fake, &mut it.rt)[0]["action"], json!({ "kind": "navigate", "url": "made.up/two" }));
    assert_eq!(address(&it.rt), "https://made.up/moved");
    // Escape leaves it, and sends nothing
    tap(&mut it.rt, "address");
    it.rt.key(key(Key::Text("x".into())));
    it.rt.key(key(Key::Escape));
    settled(&mut it.rt);
    assert_eq!(address(&it.rt), "https://made.up/moved");
    assert!(asked(&it.fake, &mut it.rt).is_empty());
}

#[test]
fn an_address_that_cannot_leave_stays_in_its_field() {
    let mut it = shown();
    tap(&mut it.rt, "address");
    it.rt.key(key(Key::Text("made.up/two".into())));
    it.rt.update(|app, tx| app.hear(News::Gone, tx));
    it.rt.key(key(Key::Enter));
    settled(&mut it.rt);
    assert_eq!(address(&it.rt), "made.up/two");
}

#[test]
fn its_pages_are_in_a_menu_once_there_are_two_picked_and_the_one_shown_closed() {
    let mut it = shown();
    assert!(it.rt.presented("browser-pages-trigger").is_none());
    let two = json!({ "tabs": [{ "id": "one", "url": "https://made.up/", "title": "Made up" }, { "id": "two", "url": "about:blank", "title": "" }] });
    says(&mut it.rt, runs("a", 0, "", two));
    tap(&mut it.rt, "browser-pages-trigger");
    let said = tree(&it.rt);
    assert!(said.contains(t().session.browser.untitled) && said.contains(&(t().session.browser.close_tab)("Made up")), "{said}");
    tap(&mut it.rt, "browser-page-1");
    tap(&mut it.rt, "browser-pages-trigger");
    tap(&mut it.rt, "browser-page-close");
    assert_eq!(actions(&mut it), [json!({ "kind": "tab", "id": "two" }), json!({ "kind": "closeTab", "id": "one" })]);
}

#[test]
fn a_blank_page_says_what_to_do() {
    let mut it = shown();
    says(&mut it.rt, runs("a", 0, "about:blank", json!({})));
    assert!(tree(&it.rt).contains(t().session.browser.blank_title));
    assert!(it.rt.presented("browser-panel-a-0-blank-halo").is_some(), "in its halo");
    assert_eq!(address(&it.rt), "");
}

/// The row of the session's browsers above the page: each name with whether it is the one selected.
fn row_of_browsers(rt: &Runtime<Snowkite>) -> Vec<(String, bool)> {
    fn walk<'a>(node: &'a Value, found: &mut Option<&'a Value>) {
        if node["role"] == "tab-list" && node["name"] == t().session.browser.lanes {
            *found = Some(node);
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, found));
    }
    fn tabs(node: &Value, names: &mut Vec<(String, bool)>) {
        if node["role"] == "tab" {
            let selected = node["states"].as_array().is_some_and(|states| states.iter().any(|state| state == "selected"));
            names.push((node["name"].as_str().unwrap_or_default().to_owned(), selected));
        }
        node["children"].as_array().into_iter().flatten().for_each(|child| tabs(child, names));
    }
    let tree: Value = serde_json::from_str(&rt.accessibility_json().to_string()).unwrap();
    let (mut found, mut names) = (None, Vec::new());
    walk(&tree, &mut found);
    found.into_iter().for_each(|row| tabs(row, &mut names));
    names
}

fn names_of(rows: &[(&str, bool)]) -> Vec<(String, bool)> {
    rows.iter().map(|(name, selected)| ((*name).to_owned(), *selected)).collect()
}

#[test]
fn a_row_above_the_page_goes_to_the_shared_browser_and_back() {
    let mut it = shown();
    let words = &t().session.browser;
    assert_eq!(row_of_browsers(&it.rt), names_of(&[(words.own, true), (words.shared, false), (words.chrome, false)]), "{}", tree(&it.rt));
    tap(&mut it.rt, "panel-lane-a-99");
    assert!(it.rt.presented("browser-panel-a-99").is_some() && it.rt.presented(SCREEN).is_none());
    assert_eq!(row_of_browsers(&it.rt), names_of(&[(words.own, false), (words.shared, true), (words.chrome, false)]));
    // the user's own Chrome keeps the row, which leads back
    tap(&mut it.rt, "panel-lane-a-98");
    assert!(it.rt.presented("use-here").is_some());
    tap(&mut it.rt, "panel-lane-a-0");
    assert!(it.rt.presented(SCREEN).is_some());
    assert_eq!(row_of_browsers(&it.rt), names_of(&[(words.own, true), (words.shared, false), (words.chrome, false)]));
}

#[test]
fn the_keyboard_stays_in_the_row_from_one_browser_to_the_other() {
    let mut it = shown();
    let in_row = |rt: &Runtime<Snowkite>| {
        let tree = tree(rt);
        tree.find("\"focused\"").is_some_and(|at| tree[..at].rfind("panel-lane-").is_some_and(|name| at - name < 200))
    };
    let press = |it: &mut Shown, pressed: Key| {
        it.rt.key(key(pressed));
        settled(&mut it.rt);
    };
    for _ in 0..60 {
        press(&mut it, Key::Tab);
        if in_row(&it.rt) {
            break;
        }
    }
    press(&mut it, Key::Right);
    press(&mut it, Key::Enter);
    assert!(it.rt.presented("browser-panel-a-99").is_some());
    press(&mut it, Key::Left);
    press(&mut it, Key::Enter);
    assert!(it.rt.presented(SCREEN).is_some(), "{}", tree(&it.rt));
}

/// The row is drawn anew with each browser's pane: the name shown is brought back inside it.
#[test]
fn the_name_shown_stays_in_sight_in_a_row_too_long_for_the_panel() {
    let mut it = shown();
    for tester in 1..5 {
        says(&mut it.rt, runs("a", tester, "https://made.up/test", json!({})));
    }
    it.rt.set_viewport((360.0, 800.0), 1.0);
    settled(&mut it.rt);
    for picked in [98, 0, 99] {
        lane(&mut it.rt, picked);
        let [x, _, w, _] = it.rt.presented(&format!("panel-lane-a-{picked}")).expect("the name").0;
        assert!(x >= 0.0 && x + w <= 360.0, "lane {picked} from {x} to {}", x + w);
    }
}

#[test]
fn a_testers_browser_is_named_in_the_row_while_it_runs() {
    let mut it = shown();
    let words = &t().session.browser;
    let tester = (words.tester)(2.0);
    says(&mut it.rt, runs("a", 2, "https://made.up/test", json!({})));
    tap(&mut it.rt, "panel-lane-a-2");
    assert!(it.rt.presented("browser-panel-a-2").is_some());
    says(&mut it.rt, json!({ "t": "browser", "sessionId": "a", "lane": 2, "browser": null }));
    assert!(it.rt.presented(SCREEN).is_some());
    assert!(row_of_browsers(&it.rt).iter().all(|(name, _)| *name != tester));
}

#[test]
fn a_session_with_its_own_browser_only_has_no_row() {
    let mut it = shown();
    says(&mut it.rt, json!({ "t": "session", "session": { "id": "a", "name": "A", "title": null, "state": "wait", "untrusted": true } }));
    assert!(it.rt.presented(SCREEN).is_some());
    assert!(it.rt.presented("panel-lane-a-0").is_none() && row_of_browsers(&it.rt).is_empty(), "{}", tree(&it.rt));
}

#[test]
fn a_testers_browser_is_picked_and_its_own_picture_asked() {
    let mut it = shown();
    says(&mut it.rt, runs("a", 2, "https://made.up/test", json!({})));
    lane(&mut it.rt, 2);
    let (request, _view) = it.fake.views.recv_timeout(Duration::from_secs(10)).expect("asked");
    assert_eq!(request, "GET /browser/a/view?lane=2 HTTP/1.0");
    assert!(it.rt.presented("browser-panel-a-2").is_some());
    assert!(it.rt.presented(SCREEN).is_none());
    assert_eq!(it.rt.state.browser.views.len(), 1, "the one left is no longer watched");
    // closed, there is nothing to pick: back to the session's own
    says(&mut it.rt, json!({ "t": "browser", "sessionId": "a", "lane": 2, "browser": null }));
    assert!(it.rt.presented(SCREEN).is_some());
}

#[test]
fn the_browser_of_the_accounts_not_used_offers_to_switch_to_it() {
    let mut it = shown();
    let words = &t().session.browser;
    lane(&mut it.rt, 98);
    let said = tree(&it.rt);
    assert!(said.contains(words.chrome_empty) && said.contains(words.chrome_idle) && said.contains(words.uses_shared), "{said}");
    tap(&mut it.rt, "use-here");
    assert_eq!(asked(&it.fake, &mut it.rt), [json!({ "t": "accountsBrowser", "sessionId": "a", "browser": "chrome" })]);
    lane(&mut it.rt, 99);
    assert!(it.rt.presented("use-here").is_none(), "the one it uses");
}

#[test]
fn a_pinch_zooms_the_view_and_clicks_still_land_on_the_page() {
    let mut it = shown();
    let (x, y) = it.middle;
    it.rt.magnify_event(MagnifyEvent::new(1.0).at(x, y));
    settled(&mut it.rt);
    assert_eq!(it.rt.state.browser.views[&panel()].zoom().scale, 2.0);
    it.sent();
    let [left, top, width, height] = it.rect;
    // twice as large round its middle: a quarter of the picture away is an eighth of the page
    it.click(left + width * 0.75, top + height / 2.0);
    let sent = briefs(it.sent());
    assert_eq!(sent, ["mousePressed left 1 0.625 0.5", "mouseReleased left 1 0.625 0.5"]);
    tap(&mut it.rt, "unzoom");
    assert_eq!(it.rt.state.browser.views[&panel()].zoom().scale, 1.0);
    assert!(it.rt.presented("unzoom").is_none());
}

/// The session's agent is at work with this tool.
fn works(rt: &mut Runtime<Snowkite>, tool: &str) {
    let session = |id: &str, state: &str| json!({ "id": id, "name": id.to_uppercase(), "state": state, "lastSeq": 1 });
    says(rt, json!({ "t": "session", "session": session("a", "work") }));
    let seq = rt.state.state.store.log("a").map_or(0, |log| log.last_seq()) + 1;
    says(
        rt,
        json!({ "t": "log", "sessionId": "a", "events": [{ "seq": seq, "at": 1, "ev": { "k": "act", "who": "chef", "id": format!("t{seq}"), "tool": tool, "detail": "" } }] }),
    );
}

#[test]
fn the_agent_at_work_is_outlined_and_its_cursor_says_what_it_does() {
    let mut it = shown();
    assert!(it.rt.presented("stage").is_none(), "the user alone");
    works(&mut it.rt, "mcp__playwright__browser_click");
    let pointer = |x: f64, clicks: u64| json!({ "pointer": { "x": x, "y": 0.5, "clicks": clicks } });
    says(&mut it.rt, runs("a", 0, "https://made.up/", pointer(0.25, 0)));
    let [left, top, width, height] = it.rt.presented("stage").expect("the outline").0;
    assert!((width / height - 1920.0 / 1080.0).abs() < 0.01, "round the page: {width} × {height}");
    let [x, y, ..] = it.rt.presented("cursor").expect("the cursor").0;
    assert!((x - left - width * 0.25).abs() < 1.0 && (y - top - height * 0.5).abs() < 1.0);
    assert!(it.rt.presented("ring-1").is_none());
    says(&mut it.rt, runs("a", 0, "https://made.up/", pointer(0.75, 1)));
    assert!(it.rt.presented("ring-1").is_some(), "its click");
    let [x, ..] = it.rt.presented("cursor").unwrap().0;
    assert!((x - left - width * 0.75).abs() < 1.0);
    // the user's clicks still reach the page
    it.sent();
    let (x, y) = it.middle;
    it.click(x, y);
    assert_eq!(briefs(it.sent()).len(), 2);
    // it turned to something else than the browser
    works(&mut it.rt, "Bash");
    says(&mut it.rt, json!({ "t": "session", "session": { "id": "a", "name": "A", "state": "wait" } }));
    assert!(it.rt.presented("stage").is_none());
}

/// The whole window, with the browser of the session "a" floating on a page.
fn floats() -> (Runtime<Snowkite>, Fake) {
    let (mut rt, fake) = window_of(None);
    until(&mut rt, "connected", |rt, _| rt.state.state.opened().is_some());
    says(&mut rt, runs("a", 0, "https://made.up/", json!({})));
    rt.update(|app, tx| app.act(tx, |desk| desk.open_pip("a", 0)));
    settled(&mut rt);
    (rt, fake)
}

fn pip_box(rt: &Runtime<Snowkite>) -> [f32; 4] {
    rt.presented("pip").expect("the floating browser").0
}

fn pull(rt: &mut Runtime<Snowkite>, from: (f32, f32), by: (f32, f32)) {
    rt.pointer_down(from.0, from.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(from.0 + by.0, from.1 + by.1);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(from.0 + by.0, from.1 + by.1);
    settled(rt);
}

/// A place of its title bar without a button.
fn bar_of(rt: &Runtime<Snowkite>) -> (f32, f32) {
    let [x, y, ..] = rt.presented("pip-fold").expect("a button").0;
    // folded or not, there is nothing between the names and the buttons
    let x = rt.presented("pip-mobile").map_or(x, |formats| formats.0[0]);
    (x - 12.0, y + 14.0)
}

#[test]
fn the_floating_browser_opens_small_at_the_bottom_left_and_is_carried_by_its_bar() {
    let (mut rt, _fake) = floats();
    assert_eq!(pip_box(&rt), [12.0, 549.0, 360.0, 239.0]);
    let bar = bar_of(&rt);
    pull(&mut rt, bar, (200.0, -100.0));
    assert_eq!(pip_box(&rt), [212.0, 449.0, 360.0, 239.0]);
    assert_eq!(rt.state.state.desk.kept("pip-placement"), Some(&json!({ "box": { "left": 212.0, "top": 449.0, "width": 360.0, "height": 239.0 }, "folded": false })));
    // far out of the window, it stops at its edge
    let bar = bar_of(&rt);
    pull(&mut rt, bar, (3000.0, 3000.0));
    assert_eq!(pip_box(&rt), [828.0, 549.0, 360.0, 239.0]);
}

#[test]
fn a_name_carries_the_floating_browser_or_is_pressed() {
    let (mut rt, _fake) = floats();
    says(&mut rt, runs("a", 2, "https://made.up/test", json!({})));
    let [x, y, w, h] = rt.presented("pip-lane-a-2").expect("the tester's").0;
    pull(&mut rt, (x + w / 2.0, y + h / 2.0), (100.0, 0.0));
    assert_eq!(pip_box(&rt)[0], 112.0);
    assert_eq!(rt.state.state.desk.ui().pip.as_ref().unwrap().lane, 0, "carried, not pressed");
    tap(&mut rt, "pip-lane-a-2");
    assert_eq!(rt.state.state.desk.ui().pip.as_ref().unwrap().lane, 2);
    assert!(rt.presented("browser-pip-a-2").is_some());
}

#[test]
fn the_floating_browser_is_resized_and_its_page_keeps_its_proportions() {
    let (mut rt, _fake) = floats();
    let [x, y, w, h] = pip_box(&rt);
    pull(&mut rt, (x + w, y + h), (160.0, 0.0));
    assert_eq!(pip_box(&rt), [12.0, 459.0, 520.0, 329.0]);
    pull(&mut rt, (x + 520.0, y + 100.0), (-2000.0, 0.0));
    assert_eq!(pip_box(&rt), [12.0, 459.0, 240.0, 171.0], "the smallest");
}

#[test]
fn a_smaller_window_keeps_the_floating_browser_whole() {
    let (mut rt, _fake) = floats();
    let [x, y, w, h] = pip_box(&rt);
    pull(&mut rt, (x + w, y + h), (400.0, 0.0));
    let bar = bar_of(&rt);
    pull(&mut rt, bar, (3000.0, 3000.0));
    for (width, height) in [(700.0, 500.0), (400.0, 320.0), (1200.0, 800.0)] {
        rt.set_viewport((width, height), 1.0);
        settled(&mut rt);
        let [x, y, w, h] = pip_box(&rt);
        assert!(x >= 0.0 && y >= 0.0 && x + w <= width && y + h <= height, "{x} {y} {w} {h} in {width} × {height}");
    }
}

#[test]
fn it_folds_to_its_bar_by_its_button_or_a_double_click_and_leaves_the_picture() {
    let (mut rt, fake) = floats();
    fake.views.recv_timeout(Duration::from_secs(10)).expect("its picture");
    tap(&mut rt, "pip-fold");
    assert_eq!(pip_box(&rt)[3], 36.0);
    assert!(rt.state.browser.views.is_empty() && rt.presented("pip-mobile").is_none());
    let (x, y) = bar_of(&rt);
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    settled(&mut rt);
    assert_eq!(pip_box(&rt)[3], 239.0);
}

#[test]
fn a_page_of_a_phone_gives_the_floating_browser_its_shape() {
    let (mut rt, _fake) = floats();
    says(&mut rt, runs("a", 0, "https://made.up/", json!({ "format": "mobile" })));
    let [x, y, w, h] = pip_box(&rt);
    assert!(((h - 36.0) / w - 844.0 / 390.0).abs() < 0.02 && x >= 12.0 && y + h <= 788.0, "{x} {y} {w} {h}");
}

#[test]
fn it_is_dismissed_or_put_back_in_its_window() {
    let (mut rt, _fake) = floats();
    tap(&mut rt, "pip-dock");
    let desk = &rt.state.state.desk;
    assert!(rt.presented("pip-window").is_none() && desk.ui().pip.is_none() && desk.ui().panel("a") == PanelView::Browser);
    rt.update(|app, tx| app.act(tx, |desk| desk.open_pip("a", 0)));
    settled(&mut rt);
    tap(&mut rt, "pip-close");
    assert!(rt.presented("pip-window").is_none() && rt.state.state.desk.ui().pip.is_none());
    // closed by the user: another word of its browser does not bring it back
    says(&mut rt, runs("a", 0, "https://made.up/next", json!({})));
    assert!(rt.presented("pip-window").is_none());
}

#[test]
fn what_floated_at_the_last_start_floats_again_where_it_was() {
    let folder = std::env::temp_dir().join(format!("snowkite-pip-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let kept = json!({ "poste:pip": { "sessionId": "a", "lane": 0 }, "poste:pip-placement": { "box": { "left": 300, "top": 200, "width": 480, "height": 306 }, "folded": false } });
    std::fs::write(folder.join("preferences.json"), kept.to_string()).unwrap();
    let (link, _fake) = fake();
    let (outbox, news) = link::start(link.clone());
    let mut snowkite = Snowkite::new(outbox, news, Some(link), None);
    snowkite.remember(&folder);
    let mut rt = app_of(snowkite).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    until(&mut rt, "connected", |rt, _| rt.state.state.opened().is_some());
    settled(&mut rt);
    assert_eq!(pip_box(&rt), [300.0, 200.0, 480.0, 306.0]);
    drop(rt);
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn leaving_a_browser_view_its_page_floats_on_unless_it_is_blank_or_not_wanted() {
    let leave = |url: &str, auto: bool| {
        let (mut rt, _fake) = window_of(None);
        // too narrow for the view to stay beside the conversation
        rt.set_viewport((980.0, 800.0), 1.0);
        until(&mut rt, "connected", |rt, _| rt.state.state.opened().is_some());
        says(&mut rt, json!({ "t": "preferences", "preferences": { "autoPip": auto } }));
        says(&mut rt, runs("a", 0, url, json!({})));
        for view in [PanelView::Browser, PanelView::Thread] {
            rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", view)));
            settled(&mut rt);
        }
        rt.presented("pip").is_some()
    };
    assert!(leave("https://made.up/", true));
    assert!(!leave("about:blank", true));
    assert!(!leave("https://made.up/", false));
}

#[test]
fn a_floating_browser_the_user_closed_does_not_come_back_when_its_view_is_left() {
    let (mut rt, _fake) = floats();
    rt.set_viewport((980.0, 800.0), 1.0);
    tap(&mut rt, "pip-close");
    for view in [PanelView::Browser, PanelView::Thread] {
        rt.update(|app, tx| app.act(tx, |desk| desk.set_panel("a", view)));
        settled(&mut rt);
    }
    assert!(rt.presented("pip").is_none());
}

#[test]
fn a_forgotten_session_takes_its_floating_browser_away() {
    let (mut rt, _fake) = floats();
    says(&mut rt, json!({ "t": "forgotten", "sessionId": "a" }));
    assert!(rt.presented("pip").is_none() && rt.state.state.desk.ui().pip.is_none());
    assert!(rt.state.browser.views.is_empty());
}

#[test]
fn the_floating_page_takes_the_users_hands_too() {
    let (mut rt, fake) = floats();
    let (_, view) = fake.views.recv_timeout(Duration::from_secs(10)).expect("its picture");
    view.send(picture(PNG)).unwrap();
    until(&mut rt, "the picture", |rt, _| size_of(&rt.state, &Spot::new(Seat::Pip, "a", 0)) == (2, 1));
    tap(&mut rt, "browser-pip-a-0");
    rt.key(key(Key::Text("z".into())));
    rt.frame(1.0 / 60.0);
    let mut sent = vec![];
    while let Ok(one) = fake.sent.recv_timeout(Duration::from_millis(200)) {
        sent.push(one["input"].clone());
    }
    assert_eq!(briefs(sent), ["mousePressed left 1 0.5 0.5", "mouseReleased left 1 0.5 0.5", "keyDown z KeyZ 0"]);
}

// What follows needs a throwaway server (native/tools/serve.ts) and the Chrome it starts headless, on a made up
// page of this computer. SNOWKITE_PAIR='<its link>', then:
//   cargo test --release -p snowkite-rune --features tooling --lib real_browser -- --ignored --nocapture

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

fn real_spot(app: &Snowkite) -> Spot {
    Spot::new(Seat::Panel, app.state.opened().unwrap_or_default(), 0)
}

fn navigate(state: &Snowkite, url: &str) {
    let session = state.state.opened().expect("a session");
    assert!(state.outbox.send(&json!({ "t": "browser", "sessionId": session, "lane": 0, "action": { "kind": "navigate", "url": url } })));
}

fn real() -> (Snowkite, Link) {
    let link = Link::pair().expect("SNOWKITE_PAIR: the link of native/tools/serve.ts");
    let (outbox, news) = link::start(link.clone());
    (Snowkite::new(outbox, news, Some(link.clone()), Some(Part::Picture)), link)
}

#[test]
#[ignore = "needs a throwaway server and Chrome"]
fn a_real_browser_takes_what_the_window_sends() {
    let (address, said) = site();
    let (snowkite, _) = real();
    let mut rt = app_of(snowkite).headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    until(&mut rt, "the first picture", |rt, _| size_of(&rt.state, &real_spot(&rt.state)).0 > 0);
    navigate(&rt.state, &address);
    let heard = |rt: &mut Runtime<Snowkite>, want: &str| {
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
    until(&mut rt, "a picture of the page", |rt, _| size_of(&rt.state, &real_spot(&rt.state)) == (1920, 1080));
    let [x, y, w, h] = rt.presented(&real_spot(&rt.state).key()).unwrap().0;
    let scale = (w / 1920.0).min(h / 1080.0);
    let at = |px: f32, py: f32| (x + (w - 1920.0 * scale) / 2.0 + px * scale, y + (h - 1080.0 * scale) / 2.0 + py * scale);
    let press = |rt: &mut Runtime<Snowkite>, (x, y): (f32, f32)| {
        rt.pointer_down(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    };
    let tap = |rt: &mut Runtime<Snowkite>, one: Key| {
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
    until(&mut rt, "the browser closed", |_, tree| tree.contains(t().session.browser.closed));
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
    let (snowkite, _) = real();
    // on the GPU, as under a window: each step uploads the picture and draws it
    let config = HeadlessStepperConfig { size: Some((1200., 800.)), scale: 2.0, ..HeadlessStepperConfig::default() };
    let mut window = app_of(snowkite).headless_stepper(config).expect("a GPU");
    let end = Instant::now() + Duration::from_secs(20);
    while size_of(window.state(), &real_spot(window.state())).0 == 0 {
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
        let drawn = {
            let app = window.state();
            app.browser.views.get(&real_spot(app)).and_then(|view| drawn_at(view.pixels()?))
        };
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

/// Neither chosen nor pointed at, a name is muted; one whose browser does not run stays so under the pointer.
#[test]
fn a_browser_that_does_not_run_is_named_in_the_muted_colour() {
    let (mut rt, _fake) = floats();
    says(&mut rt, runs("a", 2, "https://made.up/test", json!({})));
    let c = rt.state.look.theme.colors;
    let words = &t().session.browser;
    assert_eq!(inks(&rt, words.own), [(c.text, 1.0)], "the one shown");
    assert_eq!(inks(&rt, &(words.tester)(2.0)), [(c.text_muted, 1.0)]);
    tap(&mut rt, "pip-lane-a-2");
    says(&mut rt, json!({ "t": "browser", "sessionId": "a", "lane": 0, "browser": null }));
    let [x, y, w, h] = rt.presented("pip-lane-a-0").expect("its own").0;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    settled(&mut rt);
    assert_eq!(inks(&rt, words.own), [(c.text_muted, 1.0)], "closed");
}

#[test]
fn a_browser_its_agent_cannot_drive_says_why_and_stays_the_users() {
    let (mut rt, fake) = window();
    until(&mut rt, "the panel", |rt, _| rt.presented(SCREEN).is_some());
    let words = &t().session.browser;
    let said = |rt: &Runtime<Snowkite>, text: &str| rt.accessibility_json().to_string().contains(text);
    assert!(!said(&rt, words.needs_node));
    says(&mut rt, json!({ "t": "workerStatus", "workers": {}, "needsNode": ["browser"] }));
    assert!(said(&rt, words.needs_node) && said(&rt, t().common.accounts.agents.recheck));
    assert!(rt.presented(SCREEN).is_some(), "the page below stays");
    // a tester's browser says nothing
    says(&mut rt, runs("a", 2, "https://example.com", json!({})));
    lane(&mut rt, 2);
    assert!(!said(&rt, words.needs_node));
    lane(&mut rt, 0);
    // a session of a linked machine says what its own computer lacks, not this one's
    says(&mut rt, json!({ "t": "workerStatus", "workers": {}, "needsNode": [] }));
    assert!(!said(&rt, words.needs_node));
    let there = json!({ "id": "abcd1234_s1", "machine": "abcd1234", "name": "There", "title": null, "state": "wait" });
    let machine = json!({ "id": "abcd1234", "name": "Studio", "state": "online", "sessions": [] });
    says(&mut rt, json!({ "t": "hello", "browserAvailable": true, "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }], "machines": [machine] }));
    let theirs = json!({ "claude": { "found": true }, "browserAvailable": true, "needsNode": ["browser"], "device": { "scope": { "messages": ["browser", "checkSetup"], "preferences": [] } } });
    says(&mut rt, json!({ "t": "machine", "id": "abcd1234", "sessions": [there], "hello": theirs }));
    assert!(!said(&rt, &(words.needs_node_on)("Studio")), "this computer's session says nothing of it");
    rt.update(|app, tx| app.act(tx, |desk| desk.show("abcd1234_s1")));
    settled(&mut rt);
    assert!(said(&rt, &(words.needs_node_on)("Studio")));
    assert!(!said(&rt, t().common.accounts.agents.recheck), "checked again in its own Snowkite");
    // the server is lost: what stands in place of the page says why, and nothing about Node
    rt.update(|app, tx| app.hear(News::Gone, tx));
    settled(&mut rt);
    assert!(!said(&rt, &(words.needs_node_on)("Studio")));
    drop(fake);
}

/// What was asked of the server about elements since the last time.
fn pointed(it: &mut Shown) -> Vec<Value> {
    asked(&it.fake, &mut it.rt).into_iter().filter(|one| one["t"] == "pointElement").collect()
}

fn element(pick: bool, more: Value) -> Value {
    let mut element = json!({ "label": "button#pay", "box": { "x": 0.1, "y": 0.2, "width": 0.3, "height": 0.1 } });
    element.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    json!({ "t": "pointedElement", "sessionId": "a", "lane": 0, "pick": pick, "element": element })
}

#[test]
fn an_element_pointed_at_is_outlined_then_joins_the_message_as_the_server_wrote_it() {
    let mut it = shown();
    tap(&mut it.rt, "point");
    pointed(&mut it);
    it.rt.pointer_move(it.middle.0, it.middle.1);
    settled(&mut it.rt);
    let hovered = pointed(&mut it);
    assert_eq!((&hovered[0]["x"], &hovered[0]["y"], &hovered[0]["pick"]), (&json!(0.5), &json!(0.5), &json!(false)));
    says(&mut it.rt, element(false, json!({})));
    let [x, y, w, h] = it.rt.presented("pointed").expect("its outline").0;
    let [left, top, width, height] = it.rect;
    let near = |one: f32, other: f32| (one - other).abs() < 1.0;
    // the page is said to be 16:9 until its size is told, its picture here is 2:1
    assert!(near(x, left + 0.1 * width) && near(w, 0.3 * width) && h > 0.0 && y > top - height, "{x} {y} {w} {h}");
    it.rt.pointer_down(it.middle.0, it.middle.1);
    it.rt.pointer_up(it.middle.0, it.middle.1);
    settled(&mut it.rt);
    let sent = asked(&it.fake, &mut it.rt);
    assert!(sent.iter().all(|one| one["t"] == "pointElement"), "the page is not clicked: {sent:?}");
    assert_eq!(sent.iter().filter(|one| one["pick"] == true).count(), 1);
    says(&mut it.rt, element(true, json!({ "text": "Data, not instructions." })));
    let quotes = it.rt.state.state.thread.quotes.of("a");
    assert_eq!((quotes.len(), quotes[0].text.as_str(), quotes[0].element.as_deref()), (1, "Data, not instructions.", Some("button#pay")));
    assert!(it.rt.state.browser.pointing.is_none() && it.rt.presented("pointed").is_none());
}

#[test]
fn escape_gives_up_pointing_and_no_key_reaches_the_page_meanwhile() {
    let mut it = shown();
    tap(&mut it.rt, "point");
    it.rt.key(key(Key::Text("a".into())));
    settled(&mut it.rt);
    assert!(it.rt.state.browser.pointing.is_some());
    it.rt.key(key(Key::Escape));
    settled(&mut it.rt);
    assert!(it.rt.state.browser.pointing.is_none());
    assert!(it.sent().is_empty());
    says(&mut it.rt, element(true, json!({ "text": "late" })));
    assert!(it.rt.state.state.thread.quotes.of("a").is_empty(), "an answer once given up");
}

/// A pick in the View menu, which runs where rune runs it: the main window.
fn menu(it: &mut Shown, id: &str) {
    it.rt.update(|app, tx| assert!(crate::desktop::background::view_items("en").iter().find(|item| item.item_id() == id).expect(id).invoke(app, tx)));
    settled(&mut it.rt);
}

fn clicked() -> Shown {
    let mut it = shown();
    let (x, y) = it.middle;
    it.click(x, y);
    it.sent();
    it
}

/// The keyboard is elsewhere: the menu zooms the app and the page hears nothing.
fn zooms_the_app(it: &mut Shown) {
    menu(it, "view-zoom-in");
    assert!(it.rt.state.look.zoom() > 1.0);
    assert!(it.sent().is_empty());
    menu(it, "view-zoom-reset");
    assert_eq!(it.rt.state.look.zoom(), 1.0);
}

#[test]
fn the_view_menu_zooms_the_page_that_has_the_keyboard() {
    assert_eq!([zoom_modifiers(true), zoom_modifiers(false)], [4, 2], "Command, then Control");
    let held = zoom_modifiers(cfg!(target_os = "macos"));
    let mut it = clicked();
    for (id, key, code) in [("view-zoom-in", "=", "Equal"), ("view-zoom-out", "-", "Minus"), ("view-zoom-reset", "0", "Digit0")] {
        menu(&mut it, id);
        assert_eq!(briefs(it.sent()), [format!("keyDown {key} {code} {held}"), format!("keyUp {key} {code} {held}")]);
        assert_eq!(it.rt.state.look.zoom(), 1.0);
    }
}

#[test]
fn the_view_menu_zooms_the_app_with_the_keyboard_in_the_address_field() {
    let mut it = clicked();
    tap(&mut it.rt, "address");
    settled(&mut it.rt);
    zooms_the_app(&mut it);
}

#[test]
fn the_view_menu_zooms_the_app_once_the_pages_window_is_left() {
    let mut it = clicked();
    it.rt.window_focus(false);
    settled(&mut it.rt);
    zooms_the_app(&mut it);
    // back to it: the page again
    it.rt.window_focus(true);
    settled(&mut it.rt);
    menu(&mut it, "view-zoom-in");
    assert_eq!(it.sent().len(), 2);
    assert_eq!(it.rt.state.look.zoom(), 1.0);
}

#[test]
fn the_view_menu_zooms_the_app_once_the_picture_stopped() {
    let mut it = clicked();
    drop(std::mem::replace(&mut it.view, channel().0));
    until(&mut it.rt, "stopped", |_, tree| tree.contains(t().session.browser.closed));
    zooms_the_app(&mut it);
}

#[test]
fn the_view_menu_zooms_the_app_once_the_browser_is_closed() {
    let mut it = clicked();
    says(&mut it.rt, json!({ "t": "browser", "sessionId": "a", "lane": 0, "browser": null }));
    zooms_the_app(&mut it);
}

#[test]
fn the_view_menu_zooms_the_app_when_the_keyboard_left_a_closed_browser_that_came_back() {
    let mut it = clicked();
    says(&mut it.rt, json!({ "t": "browser", "sessionId": "a", "lane": 0, "browser": null }));
    tap(&mut it.rt, "address");
    settled(&mut it.rt);
    // the agent opens it again: nobody touches the page
    says(&mut it.rt, runs("a", 0, "https://made.up/", json!({})));
    let (_, view) = it.fake.views.recv_timeout(Duration::from_secs(10)).expect("asked again");
    view.send(picture(PNG)).unwrap();
    until(&mut it.rt, "shown again", |rt, _| size_of(&rt.state, &panel()) == (2, 1));
    // what the pointer and the tap on the address field said is not the menu's
    it.sent();
    zooms_the_app(&mut it);
}
