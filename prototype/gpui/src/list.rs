//! The list of sessions on screen: the rows of `atrium_core::list` in a virtual list.

use atrium_core::link::Outbox;
use atrium_core::list::{Row, Tone, rows};
use atrium_core::state::Change;
use gpui_kit::component::list::{ListDelegate, ListItem, ListState};
use gpui_kit::component::{ActiveTheme, IndexPath, h_flex, v_flex};
use gpui_kit::*;

use crate::window::{Changed, Model, change};

/// What the virtual list draws: it asks for the visible rows only.
pub struct Rows {
    rows: Vec<Row>,
    /// the session the keyboard is on, followed when the list moves
    cursor: Option<String>,
    model: Model,
    outbox: Outbox,
    #[cfg(test)]
    built: usize,
}

impl ListDelegate for Rows {
    type Item = ListItem;

    fn items_count(&self, _: usize, _: &App) -> usize {
        self.rows.len()
    }

    fn item_accessibility_label(&self, ix: IndexPath, _: &App) -> Option<SharedString> {
        self.rows.get(ix.row).map(|row| row.label().into())
    }

    fn render_item(&mut self, ix: IndexPath, _: &mut Window, cx: &mut Context<ListState<Self>>) -> Option<ListItem> {
        let row = self.rows.get(ix.row)?;
        #[cfg(test)]
        {
            self.built += 1;
        }
        let theme = cx.theme();
        let dot = match row.tone {
            Tone::Ask => theme.warning,
            Tone::Done => theme.success,
            Tone::Error => theme.danger,
            Tone::Work => theme.info,
            Tone::Idle => theme.muted_foreground,
        };
        // every row has the same height: an empty second line keeps it
        let other = if row.other.is_empty() { "\u{a0}".to_owned() } else { row.other.clone() };
        let text = v_flex().flex_1().min_w_0().child(div().truncate().child(row.name.clone())).child(div().truncate().text_xs().text_color(theme.muted_foreground).child(other));
        Some(ListItem::new(ix.row).child(h_flex().w_full().gap_2().child(div().flex_shrink_0().size(px(8.)).rounded_full().bg(dot)).child(text)))
    }

    fn set_selected_index(&mut self, ix: Option<IndexPath>, _: &mut Window, _: &mut Context<ListState<Self>>) {
        self.cursor = ix.and_then(|ix| self.rows.get(ix.row)).map(|row| row.id.clone());
    }

    fn confirm(&mut self, _: bool, _: &mut Window, cx: &mut Context<ListState<Self>>) {
        if let Some(id) = &self.cursor {
            change(&self.model, &self.outbox, cx, |state| state.open(id));
        }
    }
}

pub struct SessionList {
    model: Model,
    list: Entity<ListState<Rows>>,
}

impl SessionList {
    pub fn new(model: Model, outbox: Outbox, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let delegate = Rows {
            rows: vec![],
            cursor: None,
            model: model.clone(),
            outbox,
            #[cfg(test)]
            built: 0,
        };
        let list = cx.new(|cx| ListState::new(delegate, window, cx));
        cx.subscribe_in(&model, window, |this, _, Changed(change): &Changed, window, cx| match change {
            Change::Sessions | Change::Session(_) => this.refresh(false, window, cx),
            Change::Opened => this.refresh(true, window, cx),
            // the conversation, the mods and the server are not in the list
            _ => {}
        })
        .detach();
        // the arrows work before anything is clicked, and Tab can come back to it
        window.focus(&list.focus_handle(cx).tab_stop(true), cx);
        let mut this = Self { model, list };
        this.refresh(true, window, cx);
        this
    }

    /// Reads the sessions again; the list is drawn again only when what it shows changed. `opened`: put the keyboard on
    /// the conversation now shown.
    fn refresh(&mut self, opened: bool, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.model.read(cx);
        let rows = rows(state.sessions());
        let opened = opened.then(|| state.opened().map(str::to_owned)).flatten();
        self.list.update(cx, |list, cx| {
            if opened.is_none() && list.delegate().rows == rows {
                return;
            }
            let cursor = opened.or_else(|| list.delegate().cursor.clone());
            let at = rows.iter().position(|row| Some(&row.id) == cursor.as_ref()).map(IndexPath::new);
            list.delegate_mut().rows = rows;
            list.set_selected_index(at, window, cx);
            cx.notify();
        });
    }
}

impl Render for SessionList {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        // cached: text streaming beside it does not build the rows again
        AnyView::from(self.list.clone()).cached(StyleRefinement::default().size_full())
    }
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::SessionList;
    use crate::window::{Model, change};
    use atrium_core::link::{self, Link};
    use atrium_core::state::{self, State};
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use gpui_kit::{AppContext, Entity, Modifiers, Role, TestAppContext, VisualTestContext};
    use serde_json::{Value, json};

    /// A session that waits, all of it read, with what `more` says instead.
    fn session(id: &str, since: u64, more: Value) -> Value {
        let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": format!("Title {id}"), "state": "wait", "turns": 3, "lastSeq": 5, "seenSeq": 5, "stateSince": since, "createdAt": since, "subagents": [], "permissions": [] });
        for (key, value) in more.as_object().expect("an object") {
            session[key] = value.clone();
        }
        session
    }

    /// The list alone in a window, on a server that is not there.
    fn shown(sessions: Vec<Value>, cx: &mut TestAppContext) -> (Model, Entity<SessionList>, &mut VisualTestContext) {
        cx.update(gpui_kit::init);
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let model = cx.new(|_| State::default());
        let held = model.clone();
        let sender = outbox.clone();
        let (list, cx) = cx.add_window_view(move |window, cx| SessionList::new(held, sender, window, cx));
        cx.update(|_, cx| {
            let hello = state::parse(&json!({ "t": "hello", "sessions": sessions }).to_string()).expect("a hello");
            change(&model, &outbox, cx, |state| state.apply(hello));
        });
        cx.update(|window, cx| window.render_frame(cx));
        (model, list, cx)
    }

    fn update(model: &Model, session: Value, cx: &mut VisualTestContext) {
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        cx.update(|_, cx| {
            let message = state::parse(&json!({ "t": "session", "session": session }).to_string()).expect("a session");
            change(model, &outbox, cx, |state| state.apply(message));
        });
        cx.run_until_parked();
    }

    fn labels(cx: &mut VisualTestContext) -> Vec<String> {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find_all_by_role(Role::ListItem).iter().map(|row| row.label().unwrap_or_default().to_owned()).collect()
        })
    }

    #[gpui_kit::test]
    fn rows_are_list_items_with_a_label(cx: &mut TestAppContext) {
        let (_, _, cx) = shown(vec![session("old", 100, json!({})), session("new", 200, json!({ "title": null }))], cx);
        assert_eq!(labels(cx), ["Name new, Ready", "Title old, Name old, Ready"]);
    }

    #[gpui_kit::test]
    fn a_rename_changes_one_row(cx: &mut TestAppContext) {
        let (model, _, cx) = shown(vec![session("old", 100, json!({})), session("new", 200, json!({}))], cx);
        update(&model, session("old", 100, json!({ "title": "Renamed" })), cx);
        assert_eq!(labels(cx), ["Title new, Name new, Ready", "Renamed, Name old, Ready"]);
    }

    #[gpui_kit::test]
    fn the_arrows_then_enter_open_a_conversation(cx: &mut TestAppContext) {
        let sessions = vec![session("c", 100, json!({})), session("b", 200, json!({})), session("a", 300, json!({}))];
        let (model, _, cx) = shown(sessions, cx);
        // the window opened the first one the server said
        let opened = |cx: &mut VisualTestContext| model.read_with(cx, |state, _| state.opened().map(str::to_owned));
        assert_eq!(opened(cx).as_deref(), Some("c"));
        cx.simulate_keystrokes("up");
        assert_eq!(opened(cx).as_deref(), Some("c"), "nothing opens before Enter");
        cx.simulate_keystrokes("up enter");
        assert_eq!(opened(cx).as_deref(), Some("a"));
        cx.simulate_keystrokes("down enter");
        assert_eq!(opened(cx).as_deref(), Some("b"));
    }

    #[gpui_kit::test]
    fn the_keyboard_stays_on_its_session_when_the_list_moves(cx: &mut TestAppContext) {
        let (model, _, cx) = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))], cx);
        // "b" is the open one; it starts to work and goes to the top
        update(&model, session("b", 200, json!({ "state": "work", "busySince": 200 })), cx);
        cx.simulate_keystrokes("down enter");
        assert_eq!(model.read_with(cx, |state, _| state.opened().map(str::to_owned)).as_deref(), Some("a"));
    }

    #[gpui_kit::test]
    fn a_click_opens_a_conversation(cx: &mut TestAppContext) {
        let (model, _, cx) = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))], cx);
        let row = cx.update(|window, _| window.find_by_label("Title a, Name a, Ready").bounds().center());
        cx.simulate_click(row, Modifiers::none());
        assert_eq!(model.read_with(cx, |state, _| state.opened().map(str::to_owned)).as_deref(), Some("a"));
    }

    #[gpui_kit::test]
    fn only_the_visible_rows_are_built(cx: &mut TestAppContext) {
        let sessions = (0..2300).map(|n| session(&n.to_string(), 10_000 - n, json!({}))).collect();
        let (_, _, cx) = shown(sessions, cx);
        let built = labels(cx);
        assert!(built.len() > 5 && built.len() < 60, "{} rows built", built.len());
        assert_eq!(built[0], "Title 0, Name 0, Ready");
    }

    #[gpui_kit::test]
    fn the_rows_are_not_built_again_for_what_the_list_does_not_show(cx: &mut TestAppContext) {
        let (model, list, cx) = shown(vec![session("a", 300, json!({}))], cx);
        let built = |cx: &mut VisualTestContext| list.read_with(cx, |list, cx| list.list.read(cx).delegate().built);
        cx.run_until_parked();
        let before = built(cx);
        // another part of the window is drawn again, as with streamed text
        cx.update(|_, cx| list.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        // a session update that changes nothing the list shows
        update(&model, session("a", 300, json!({ "lastMessage": "More." })), cx);
        assert_eq!(built(cx), before);
        update(&model, session("a", 300, json!({ "title": "Renamed" })), cx);
        assert!(built(cx) > before);
    }
}
