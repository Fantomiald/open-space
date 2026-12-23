//! The list of sessions: the rows of `atrium_core::state::list` in a virtual list. The arrows move a cursor, Enter or a click
//! opens its session.

use std::borrow::Cow;

use atrium_core::state::list::{Row, Tone, rows};
use atrium_core::state::{Change, desk, store};
use rune::tok::{self, type_};
use rune::{Color, Cx, El, Key, KeyEvent, Mods, Tx, col, el, row, text};
use rune_kit::headless::listbox::{aria_listbox, aria_option};

use crate::{Atrium, Place};

/// Every row is as tall as this: only the ones on screen are built, so the others are only counted.
const ROW: f32 = 44.0;

#[derive(Default)]
pub struct Sessions {
    rows: Vec<Row>,
    /// the session the keyboard is on, followed when the list moves
    cursor: Option<String>,
    /// the keyboard was put on the list once, when it first had something in it
    focused: bool,
    /// the sessions changed since the rows were made
    stale: bool,
}

impl Sessions {
    fn at(&self) -> Option<usize> {
        self.rows.iter().position(|row| Some(&row.id) == self.cursor.as_ref())
    }

    /// Puts the cursor `step` rows from where it is, within the list.
    fn step(&mut self, step: isize, tx: &mut Tx) {
        let Some(last) = self.rows.len().checked_sub(1) else { return };
        let next = self.at().map_or(0, |at| at.saturating_add_signed(step).min(last));
        let id = self.rows[next].id.clone();
        tx.scroll_into_view(&id);
        self.cursor = Some(id);
    }
}

fn key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.mods != Mods::default() {
        return false;
    }
    match event.key {
        Key::Down => app.sessions.step(1, tx),
        Key::Up => app.sessions.step(-1, tx),
        Key::Enter => {
            if let Some(id) = app.sessions.cursor.clone() {
                app.show(&id, tx);
            }
        }
        _ => return false,
    }
    true
}

impl Place for Sessions {
    fn view(app: &Atrium, _: &mut Cx<Atrium>) -> El {
        let t = tok::theme(!app.look.theme.light);
        let list = &app.sessions;
        let rows = col().w_full().growth(rune::GrowthSpec::default()).virtual_rows(
            list.rows.len(),
            ROW,
            |app: &Atrium, index| Cow::Borrowed(app.sessions.rows[index].id.as_str()),
            move |app: &Atrium, index| {
                let (list, row_) = (&app.sessions, &app.sessions.rows[index]);
                let id = row_.id.clone();
                let under = list.cursor.as_ref() == Some(&row_.id);
                let dot = match row_.tone {
                    Tone::Ask => Color::srgb(0xffb866),
                    Tone::Done => Color::srgb(0x5fd39a),
                    Tone::Error => Color::srgb(0xff6b6b),
                    Tone::Work => Color::srgb(0x6ea8fe),
                    Tone::Idle => t.text_secondary,
                };
                let words = col()
                    .a11y_hidden()
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(row_.name.clone()).font(type_::BODY).color(t.text).truncate())
                    .child(text(row_.other.clone()).font(type_::LABEL).color(t.text_secondary).truncate());
                let line = row().w_full().h(ROW).px(12.0).gap(8.0).items_center().child(el().w(8.0).h(8.0).radius(4.0).fill(dot)).child(words);
                let line = if under { line.fill(t.separator) } else { line };
                let line = line.on_press(move |app: &mut Atrium, tx: &mut Tx| {
                    app.sessions.cursor = Some(id.clone());
                    app.show(&id, tx);
                });
                aria_option(line, Some(&row_.label()), under, under, false, Some((index + 1, list.rows.len())))
            },
        );
        let view = col().key("list").w_full().h_full().focusable(true).on_key(key).scroll(rune::ScrollSpec { stick_bottom: false }).child(rows);
        aria_listbox(view, Some("Sessions"), None, false, list.cursor.as_deref())
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Shown) => {
                if let Some(id) = app.state.opened().map(str::to_owned) {
                    tx.scroll_into_view(&id);
                    app.sessions.cursor = Some(id);
                }
            }
            Change::Store(store::Change::Sessions | store::Change::Session(_) | store::Change::Preferences) => {}
            _ => return,
        }
        app.sessions.stale = true;
    }

    // made here and not in `changed`: a backlog changes thousands of sessions before one frame
    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        if !std::mem::take(&mut app.sessions.stale) {
            return false;
        }
        app.sessions.rows = rows(app.state.sessions());
        // the arrows work before anything is clicked
        if !app.sessions.focused && !app.sessions.rows.is_empty() {
            app.sessions.focused = true;
            tx.focus_when_shown("list", false);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{Window, nowhere};
    use atrium_core::net::link::News;
    use rune::Key;
    use serde_json::{Value, json};

    /// A session that waits, all of it read, with what `more` says instead.
    fn session(id: &str, since: u64, more: Value) -> Value {
        let mut session = json!({ "id": id, "name": format!("Name {id}"), "title": format!("Title {id}"), "state": "wait", "turns": 3, "lastSeq": 5, "seenSeq": 5, "stateSince": since, "createdAt": since, "subagents": [], "permissions": [] });
        for (key, value) in more.as_object().expect("an object") {
            session[key] = value.clone();
        }
        session
    }

    /// However many sessions a backlog changes, the list is made again once: by the frame that draws it.
    #[test]
    fn a_backlog_of_sessions_makes_the_list_once_for_the_frame() {
        let mut window = shown(vec![session("a", 1, json!({})), session("b", 2, json!({}))]);
        let told = json!({ "t": "session", "session": session("c", 3, json!({})) });
        let told = atrium_core::protocol::parse(&told.to_string()).expect("a message");
        window.rt.update(|app, tx| app.hear(News::Message(Box::new(told)), tx));
        assert_eq!(window.rt.state.sessions.rows.len(), 2, "not made while the news is being heard");
        window.frame();
        assert_eq!(window.rt.state.sessions.rows.len(), 3);
    }

    fn shown(sessions: Vec<Value>) -> Window {
        let (outbox, _news) = nowhere();
        let mut window = Window::new(outbox);
        window.hears(&json!({ "t": "hello", "sessions": sessions }));
        window
    }

    fn many(count: u64) -> Vec<Value> {
        (0..count).map(|n| session(&n.to_string(), 10_000 - n, json!({}))).collect()
    }

    #[test]
    fn rows_are_named_and_in_the_order_of_the_browser_page() {
        let window = shown(vec![
            session("old", 100, json!({})),
            session("new", 200, json!({ "title": null })),
            session("works", 50, json!({ "state": "work" })),
            session("sleeps", 900, json!({ "resting": true })),
        ]);
        assert_eq!(window.names("list-box-option"), ["Title works, Name works, Working", "Name new, Ready", "Title old, Name old, Ready"]);
    }

    #[test]
    fn only_the_visible_rows_are_mounted() {
        let window = shown(many(2300));
        let rows = window.names("list-box-option");
        assert!(rows.len() > 5 && rows.len() < 100, "{} rows mounted", rows.len());
        assert_eq!(rows[0], "Title 0, Name 0, Ready");
    }

    #[test]
    fn the_arrows_then_enter_open_a_conversation() {
        let mut window = shown(many(3));
        assert_eq!(window.opened(), Some("0"));
        window.key(Key::Down, false);
        window.key(Key::Down, false);
        assert_eq!(window.opened(), Some("0"), "nothing opens before Enter");
        window.key(Key::Down, false);
        window.key(Key::Enter, false);
        assert_eq!(window.opened(), Some("2"), "the last row holds the keyboard");
        window.key(Key::Up, false);
        window.key(Key::Enter, false);
        assert_eq!(window.opened(), Some("1"));
    }

    #[test]
    fn the_list_follows_the_keyboard_past_what_is_on_screen() {
        let mut window = shown(many(2300));
        for _ in 0..60 {
            window.key(Key::Down, false);
        }
        window.key(Key::Enter, false);
        assert_eq!(window.opened(), Some("60"));
        assert!(window.names("list-box-option").iter().any(|row| row == "Title 60, Name 60, Ready"));
        let [_, top, _, height] = window.rt.presented("60").expect("its row is drawn").0;
        assert!(top >= 0.0 && top + height <= 800.0, "on screen: {top}");
    }

    #[test]
    fn the_keyboard_stays_on_its_session_when_the_list_moves() {
        let mut window = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))]);
        window.key(Key::Down, false);
        // "b" starts to work and goes to the top
        window.hears(&json!({ "t": "session", "session": session("b", 200, json!({ "state": "work", "busySince": 200 })) }));
        window.key(Key::Down, false);
        window.key(Key::Enter, false);
        assert_eq!(window.opened(), Some("a"));
    }

    #[test]
    fn a_click_opens_a_conversation() {
        let mut window = shown(vec![session("b", 200, json!({})), session("a", 300, json!({}))]);
        assert_eq!(window.opened(), Some("b"));
        window.rt.click("a");
        assert_eq!(window.opened(), Some("a"));
    }

    #[test]
    fn a_list_with_no_session_takes_the_keys_without_a_word() {
        let mut window = shown(vec![]);
        for key in [Key::Down, Key::Up, Key::Enter] {
            window.key(key, false);
        }
        assert_eq!(window.opened(), None);
        assert!(window.names("list-box-option").is_empty());
    }
}
