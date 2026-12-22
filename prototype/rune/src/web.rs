//! The page in a browser. A narrow one shows the window's places one screen at a time: the sessions, then the
//! conversation and its message box. A wide one is the window.

use rune::tok::{self, type_};
use rune::{App, AppSpec, Cx, El, Tx, col, row, text};

use crate::composer::Composer;
use crate::feed::Feed;
use crate::list::List;
use crate::{Atrium, Place};

/// Under this width the three columns of the window have no room.
const NARROW: f32 = 700.0;
/// What the address ends with while a conversation is shown, so that the phone's own back gesture leaves it.
const READING: &str = "#conversation";

/// Called by the browser once the program is loaded.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    let (outbox, news) = atrium_core::link_web::start();
    page(Atrium::new(outbox, news, None, None)).run();
}

/// The app a browser page starts.
pub fn page(atrium: Atrium) -> App<Atrium> {
    let mut spec = AppSpec::<Atrium>::without_init("Atrium (Rune prototype)", (390., 844.), view);
    spec.setup = Some(crate::setup);
    spec.poll = Some(crate::poll);
    spec.with_state(atrium)
}

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    if cx.window_size().0 >= NARROW {
        return crate::view(app, cx);
    }
    let t = tok::theme(cx.system_dark());
    let [top, right, bottom, left] = cx.safe_area();
    let screen = if cx.current_url().is_some_and(|url| url.ends_with(READING)) { conversation(app, cx) } else { col().w_full().grow(1.0).min_h(0.0).child(List::view(app, cx)) };
    col().w_full().h_full().pt(top).pr(right).pb(bottom).pl(left).fill(t.bg).child(crate::connection(app, cx)).child(screen)
}

/// A session was picked in the list: a narrow page shows it, the one already open included. A window has no address:
/// nothing happens there.
pub(crate) fn picked(tx: &mut Tx) {
    show(tx, READING);
}

/// Puts `end` at the end of the address. An empty `#` is no fragment: the sessions.
fn show(tx: &mut Tx, end: &str) {
    // refused only for an address that is not one of a page: these are ends of this one
    let _ = tx.push_url(end);
}

fn conversation(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let t = tok::theme(cx.system_dark());
    let opened = app.state.sessions().iter().find(|session| Some(session.id.as_str()) == app.state.opened());
    let title = opened.map_or("No session", |session| session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name));
    let back = row()
        .key("back")
        .role("button")
        .label("Sessions")
        .focusable(true)
        .h(44.0)
        .px(12.0)
        .items_center()
        .on_press(|_: &mut Atrium, tx: &mut Tx| show(tx, "#"))
        .child(text("‹ Sessions").font(type_::LABEL).color(t.text_secondary).a11y_hidden());
    let heading =
        row().key("title").role("heading").label(title.to_owned()).grow(1.0).min_w(0.0).child(text(title.to_owned()).font(type_::BODY).color(t.text).truncate().a11y_hidden());
    col()
        .key("reading")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(row().w_full().items_center().gap(8.0).pr(12.0).child(back).child(heading))
        .child(col().w_full().grow(1.0).min_h(0.0).child(Feed::view(app, cx)))
        .child(Composer::view(app, cx))
}

#[cfg(test)]
mod tests {
    use super::page;
    use crate::Atrium;
    use crate::list::tests::{Window, nowhere};
    use futures::channel::mpsc::unbounded;
    use rune::{Env, Key};
    use serde_json::{Value, json};

    /// The page of a phone, or wider, on two sessions.
    fn shown(width: f32) -> Window {
        let (outbox, _news) = nowhere();
        let (_, news) = unbounded();
        let mut rt = page(Atrium::new(outbox, news, None, None)).headless_runtime((width, 844.), Env { system_dark: true, scale: 3.0 });
        rt.frame(0.0);
        let mut window = Window { rt };
        let session = |id: &str| json!({ "id": id, "name": id, "title": format!("Title {id}"), "state": "wait" });
        window.hears(&json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        window
    }

    fn tap(window: &mut Window, key: &str) {
        window.rt.click(key);
        window.frame();
    }

    /// Which of the sessions, the conversation and the message box are on the page.
    fn places(window: &Window) -> [bool; 3] {
        ["list", "conversation", "message"].map(|place| window.rt.find(place).is_some())
    }

    const LIST: [bool; 3] = [true, false, false];
    const CONVERSATION: [bool; 3] = [false, true, true];

    #[test]
    fn a_phone_starts_on_the_sessions_alone() {
        let window = shown(390.0);
        assert_eq!(places(&window), LIST);
        assert_eq!(window.names("list-box-option").len(), 2);
    }

    #[test]
    fn a_tap_on_a_session_shows_its_conversation_and_back_the_sessions() {
        let mut window = shown(390.0);
        // the first one is opened before anything is tapped: a tap on it must show it all the same
        assert_eq!(window.opened(), Some("a"));
        tap(&mut window, "a");
        assert_eq!(places(&window), CONVERSATION);
        assert_eq!(window.names("heading"), ["Title a"]);
        tap(&mut window, "back");
        assert_eq!(places(&window), LIST);
        tap(&mut window, "b");
        assert_eq!(places(&window), CONVERSATION);
        assert_eq!(window.names("heading"), ["Title b"]);
    }

    #[test]
    fn enter_on_the_list_shows_the_conversation_too() {
        let mut window = shown(390.0);
        window.key(Key::Down, false);
        window.key(Key::Enter, false);
        assert_eq!(places(&window), CONVERSATION);
    }

    #[test]
    fn a_wide_page_keeps_the_places_side_by_side() {
        assert_eq!(places(&shown(1200.0)), [true, true, true]);
    }

    #[test]
    fn a_session_removed_while_it_is_read_is_said_and_back_still_works() {
        let mut window = shown(390.0);
        tap(&mut window, "a");
        tap(&mut window, "message");
        window.key(Key::Text("x".into()), false);
        window.hears(&json!({ "t": "forgotten", "sessionId": "a" }));
        let tree: Value = window.rt.accessibility_json().to_string().parse().expect("a tree");
        assert!(tree.to_string().contains("That session was removed, with the text not sent."), "{tree}");
        tap(&mut window, "back");
        assert_eq!(places(&window), LIST);
    }
}
