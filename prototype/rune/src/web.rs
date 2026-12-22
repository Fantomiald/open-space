//! The page in a browser. A narrow one shows the window's places one screen at a time: the sessions, then the
//! conversation and its message box. A wide one is the window.

use std::cell::Cell;

use rune::tok::{self, type_};
use rune::{App, AppSpec, Cx, El, Tx, col, el, row, text};

use crate::composer::Composer;
use crate::feed::Feed;
use crate::list::List;
use crate::{Atrium, Place};

/// Under this width the three columns of the window have no room.
const NARROW: f32 = 700.0;
/// What names the session read, at the end of the address, as the React page's links do. The phone's own back gesture
/// then leaves the conversation, and a reload comes back to it.
const SESSION: &str = "#session=";

/// What picking a session does to the address, as the page last drawn had it.
#[derive(Clone, Copy)]
enum Pick {
    /// a narrow page leaves the list: a step the back gesture undoes
    Push,
    /// a wide page whose address already names a session
    Replace,
    /// nothing to keep in step; a window has no address
    Leave,
}

thread_local!(static PICK: Cell<Pick> = const { Cell::new(Pick::Leave) });

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
export function listBehind() {
    // a page opened straight on a session, by a link, has no list to go back to: one is put under it. A reload, or the
    // browser's back and forward, find the history as it was.
    const [entry] = performance.getEntriesByType('navigation');
    if (entry?.type !== 'navigate' || !location.hash.startsWith('#session=')) return;
    const hash = location.hash;
    history.replaceState(null, '', location.pathname);
    history.pushState(null, '', hash);
}
")]
extern "C" {
    #[wasm_bindgen(js_name = listBehind)]
    fn list_behind();
}

/// Called by the browser once the program is loaded.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    list_behind();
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
    let named = cx.current_url().and_then(|url| url.split_once(SESSION)).map(|(_, id)| id.to_owned());
    let narrow = cx.window_size().0 < NARROW;
    PICK.set(match (narrow, &named) {
        (true, _) => Pick::Push,
        (false, Some(_)) => Pick::Replace,
        (false, None) => Pick::Leave,
    });
    if !narrow {
        let window = crate::view(app, cx);
        return match named {
            Some(id) => window.child(follow(id)),
            None => window,
        };
    }
    let t = tok::theme(cx.system_dark());
    let [top, right, bottom, left] = cx.safe_area();
    let screen = match named {
        Some(id) => conversation(app, cx, id),
        None => col().w_full().grow(1.0).min_h(0.0).child(List::view(app, cx)),
    };
    col().w_full().h_full().pt(top).pr(right).pb(bottom).pl(left).fill(t.bg).child(crate::connection(app, cx)).child(screen)
}

/// Nothing to see: it opens the session the address names, each time the address names another one.
fn follow(id: String) -> El {
    el().key(format!("at-{id}")).on_mount(move |app: &mut Atrium, tx: &mut Tx| {
        // once the server has spoken, a session it does not have is not opened: nothing could be written to it
        if !spoken(app) || app.state.sessions().iter().any(|session| session.id == id) {
            app.open(&id, tx);
        }
    })
}

/// The server has said which sessions there are.
fn spoken(app: &Atrium) -> bool {
    app.connected || !app.state.sessions().is_empty()
}

/// A session was picked in the list: the address names it, so that a narrow page shows it, the one already open
/// included.
pub(crate) fn picked(id: &str, tx: &mut Tx) {
    let end = format!("{SESSION}{id}");
    // refused only for an address that is not one of a page: this is an end of this one
    let _ = match PICK.get() {
        Pick::Push => tx.push_url(&end),
        Pick::Replace => tx.replace_url(&end),
        Pick::Leave => Ok(()),
    };
}

fn conversation(app: &Atrium, cx: &mut Cx<Atrium>, id: String) -> El {
    let t = tok::theme(cx.system_dark());
    let session = app.state.sessions().iter().find(|session| session.id == id);
    let title = match session {
        Some(session) => session.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&session.name),
        None if spoken(app) => "That session is not there",
        None => "",
    };
    let back = row()
        .key("back")
        .role("button")
        .label("Sessions")
        .focusable(true)
        .h(44.0)
        .px(12.0)
        .items_center()
        .on_press(|_: &mut Atrium, tx: &mut Tx| tx.history_back())
        .child(text("‹ Sessions").font(type_::LABEL).color(t.text_secondary).a11y_hidden());
    let heading =
        row().key("title").role("heading").label(title.to_owned()).grow(1.0).min_w(0.0).child(text(title.to_owned()).font(type_::BODY).color(t.text).truncate().a11y_hidden());
    // never the conversation and the box of another session than the one named: none opened is one that was removed
    let shown = app.state.opened().is_none_or(|opened| opened == id);
    let mut all = col().key("reading").w_full().grow(1.0).min_h(0.0).child(follow(id)).child(row().w_full().items_center().gap(8.0).pr(12.0).child(back).child(heading));
    if shown {
        all = all.child(col().w_full().grow(1.0).min_h(0.0).child(Feed::view(app, cx))).child(Composer::view(app, cx));
    }
    all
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
        rt.set_current_url(Some("http://page.test/"));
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

    /// The browser is at this end of the page's address: a reload, its back or its forward.
    fn goes(window: &mut Window, end: &str) {
        window.rt.set_current_url(Some(&format!("http://page.test/{end}")));
        window.frame();
    }

    /// The button back, then what the browser does with the step it asks for.
    fn back(window: &mut Window) {
        tap(window, "back");
        assert_eq!(window.rt.take_history_back_requests(), 1);
        goes(window, "");
    }

    fn address(window: &Window) -> String {
        window.rt.current_url().unwrap_or_default().replace("http://page.test/", "")
    }

    #[test]
    fn the_button_back_steps_back_in_the_history_and_adds_nothing_to_it() {
        let mut window = shown(390.0);
        tap(&mut window, "b");
        assert_eq!(window.rt.take_history_requests().len(), 1);
        tap(&mut window, "back");
        assert_eq!(window.rt.take_history_back_requests(), 1);
        assert!(window.rt.take_history_requests().is_empty());
    }

    #[test]
    fn the_address_names_the_session_read() {
        let mut window = shown(390.0);
        tap(&mut window, "b");
        assert_eq!(address(&window), "#session=b");
    }

    #[test]
    fn a_page_loaded_on_a_sessions_address_shows_that_session() {
        let (outbox, _news) = nowhere();
        let (_, news) = unbounded();
        let mut rt = page(Atrium::new(outbox, news, None, None)).headless_runtime((390.0, 844.0), Env { system_dark: true, scale: 3.0 });
        // as after a reload: the address is there before the server has spoken
        rt.set_current_url(Some("http://page.test/#session=b"));
        rt.frame(0.0);
        let mut window = Window { rt };
        window.frame();
        let session = |id: &str| json!({ "id": id, "name": id, "title": format!("Title {id}"), "state": "wait" });
        window.hears(&json!({ "t": "hello", "sessions": [session("a"), session("b")] }));
        assert_eq!(places(&window), CONVERSATION);
        assert_eq!(window.opened(), Some("b"));
        assert_eq!(window.names("heading"), ["Title b"]);
    }

    #[test]
    fn the_browsers_back_and_forward_open_the_session_of_the_address() {
        let mut window = shown(390.0);
        tap(&mut window, "b");
        back(&mut window);
        tap(&mut window, "a");
        goes(&mut window, "#session=b");
        assert_eq!(window.opened(), Some("b"));
        assert_eq!(window.names("heading"), ["Title b"]);
    }

    #[test]
    fn the_address_of_a_session_that_is_gone_says_so_and_has_no_box() {
        let mut window = shown(390.0);
        goes(&mut window, "#session=gone");
        // the box would be another session's
        assert_eq!(places(&window), [false, false, false]);
        assert_eq!(window.names("heading"), ["That session is not there"]);
        back(&mut window);
        assert_eq!(places(&window), LIST);
    }

    #[test]
    fn a_wide_page_adds_nothing_to_the_history() {
        let mut window = shown(1200.0);
        tap(&mut window, "b");
        assert!(window.rt.take_history_requests().is_empty());
        // narrowed, then widened again: the address follows without a step more
        goes(&mut window, "#session=b");
        tap(&mut window, "a");
        assert_eq!(address(&window), "#session=a");
        let asked = window.rt.take_history_requests();
        assert!(asked.iter().all(|request| format!("{:?}", request.action).contains("Replace")), "{asked:?}");
    }

    #[test]
    fn a_tap_on_a_session_shows_its_conversation_and_back_the_sessions() {
        let mut window = shown(390.0);
        // the first one is opened before anything is tapped: a tap on it must show it all the same
        assert_eq!(window.opened(), Some("a"));
        tap(&mut window, "a");
        assert_eq!(places(&window), CONVERSATION);
        assert_eq!(window.names("heading"), ["Title a"]);
        back(&mut window);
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
        back(&mut window);
        assert_eq!(places(&window), LIST);
    }
}
