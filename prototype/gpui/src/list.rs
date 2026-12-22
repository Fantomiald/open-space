//! The list of sessions: the ones the browser page lists, in its order (src/state/list-groups.ts), in one flat list.
//! What waits for the user comes first, then who works, then the others, the latest first; what rests is left out.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use gpui_kit::component::list::{ListDelegate, ListItem, ListState};
use gpui_kit::component::{ActiveTheme, IndexPath, h_flex, v_flex};
use gpui_kit::*;
use serde_json::Value;

use crate::link::Outbox;
use crate::state::{Change, Session};
use crate::window::{Model, change};

/// The colour of a row's dot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tone {
    Ask,
    Done,
    Error,
    Work,
    Idle,
}

/// One line of the list: a session, or a whole pipeline run.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// the session a click opens
    pub id: String,
    /// its title, else its name; a run's own name
    pub name: String,
    /// the second line: the session's name, or what a run opens
    pub other: String,
    pub state: &'static str,
    pub tone: Tone,
}

impl Row {
    /// What a screen reader says of it.
    fn label(&self) -> String {
        [self.name.as_str(), &self.other, self.state].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")
    }
}

/// A rank and a row: the lower the rank, the higher in the list.
type Ranked = (bool, u8, Reverse<u64>, u64, Row);

/// Why a session waits for the user: its rank, the words, the colour (attentionKind, src/state/queue.ts).
type Attention = (u8, &'static str, Tone);

impl Session {
    /// As the page reads it: there, and neither null nor false.
    fn has(&self, key: &str) -> bool {
        !matches!(self.rest.get(key), None | Some(Value::Null | Value::Bool(false)))
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.rest.get(key).and_then(Value::as_f64).map(|number| number as u64)
    }

    fn items(&self, key: &str) -> &[Value] {
        self.rest.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// The pipeline run it is an agent of: the run, its name, the member.
    fn team(&self) -> Option<(&str, &str, &str)> {
        let team = self.rest.get("team")?;
        Some((team.get("runId")?.as_str()?, team.get("name")?.as_str()?, team.get("member")?.as_str()?))
    }

    fn title_or_name(&self) -> &str {
        self.title.as_deref().filter(|title| !title.is_empty()).unwrap_or(&self.name)
    }

    fn paused(&self) -> bool {
        self.state == "wait" && self.has("pausedUntil")
    }

    fn working(&self) -> bool {
        self.state == "work" || self.state == "starting" || (self.state == "wait" && (!self.items("subagents").is_empty() || self.has("background") || self.paused()))
    }

    fn attention(&self) -> Option<Attention> {
        let unseen = self.number("quietFrom").or_else(|| self.number("lastSeq")).unwrap_or(0) > self.number("seenSeq").unwrap_or(0);
        let asked = self.items("permissions").first();
        if self.state == "perm" || asked.is_some() {
            let question = asked.is_some_and(|asked| asked.get("questions").is_some() || asked.get("secrets").is_some());
            return Some((0, if question { "Question for you" } else { "Permission" }, Tone::Ask));
        }
        let finished = self.state == "wait" && self.number("turns").unwrap_or(0) > 0 && !self.paused() && unseen;
        match () {
            () if self.state == "error" && unseen => Some((2, "Error", Tone::Error)),
            () if finished && self.has("turnFailed") => Some((2, "Error", Tone::Error)),
            () if finished => Some((1, "Done, to review", Tone::Done)),
            () => None,
        }
    }

    /// Asleep, or stopped with nothing left to read: the page puts it away.
    fn at_rest(&self) -> bool {
        self.resting || (matches!(self.state.as_str(), "closed" | "done" | "error") && self.attention().is_none())
    }

    /// The words and the colour of its state (stateLabel, src/state/labels.ts).
    fn state_words(&self) -> (&'static str, Tone) {
        let attention = self.attention();
        let tone = match &attention {
            Some((_, _, tone)) => *tone,
            None if self.has("compacting") => Tone::Work,
            None if self.paused() => Tone::Idle,
            None if self.working() => Tone::Work,
            None => Tone::Idle,
        };
        let words = match attention {
            _ if self.state == "wait" && self.has("turnFailed") && !self.working() => "Failed",
            Some((_, words, _)) => words,
            None if self.has("compacting") => {
                if self.rest.get("compacting").and_then(Value::as_str) == Some("auto") {
                    "Auto-compacting"
                } else {
                    "Compacting"
                }
            }
            None if self.paused() => "Paused (usage limit)",
            None => match self.state.as_str() {
                "starting" => "Starting",
                "work" => "Working",
                "wait" if self.working() => "Working",
                "wait" => "Ready",
                "closed" => "Asleep",
                "done" => "Finished",
                "error" => "Error",
                _ => "Unknown",
            },
        };
        (words, tone)
    }

    fn ranked(&self, rank: u8, row: Row) -> Ranked {
        let since = self.working().then(|| self.number("busySince")).flatten().or_else(|| self.number("stateSince")).unwrap_or(0);
        (self.has("trigger"), rank, Reverse(since), self.number("createdAt").unwrap_or(0), row)
    }

    /// Its own row, unless it rests.
    fn row(&self) -> Option<Ranked> {
        if self.at_rest() {
            return None;
        }
        let rank = self.attention().map_or(if self.working() { 3 } else { 4 }, |(rank, _, _)| rank);
        let (state, tone) = self.state_words();
        let other = if self.title_or_name() == self.name { String::new() } else { self.name.clone() };
        Some(self.ranked(rank, Row { id: self.id.clone(), name: self.title_or_name().to_owned(), other, state, tone }))
    }
}

/// The one row of a pipeline run, from its agents that are not closed. What the run itself says is not read here: it is
/// shown waiting when none of them asks or works.
fn run_row(agents: &[&Session]) -> Option<Ranked> {
    let weight = |agent: &Session| {
        if agent.attention().is_some() {
            0
        } else if agent.working() {
            1
        } else {
            2
        }
    };
    let lead = |agent: &Session| agent.team().is_some_and(|(_, _, member)| member == "lead");
    let front = *agents.iter().min_by_key(|agent| (weight(agent), !lead(agent), Reverse(agent.number("stateSince"))))?;
    let asks = agents.iter().filter_map(|agent| agent.attention()).find(|(rank, _, _)| *rank == 0);
    let works = agents.iter().any(|agent| agent.working());
    if asks.is_none() && !works && front.at_rest() {
        return None;
    }
    let (rank, state, tone) = match asks {
        Some(asks) => asks,
        None if works => (3, "Working", Tone::Work),
        None => (3, "Waiting", Tone::Idle),
    };
    let target = agents.iter().copied().find(|agent| lead(agent)).unwrap_or(front);
    let name = front.team()?.1.to_owned();
    Some(front.ranked(rank, Row { id: target.id.clone(), name, other: target.title_or_name().to_owned(), state, tone }))
}

fn rows(sessions: &[Session]) -> Vec<Row> {
    let mut ranked = vec![];
    let mut runs: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    for session in sessions {
        if session.has("hidden") && session.state != "perm" && session.state != "error" {
            continue;
        }
        match session.team() {
            None => ranked.extend(session.row()),
            Some((run, _, _)) if session.state != "closed" => runs.entry(run).or_default().push(session),
            Some(_) => {}
        }
    }
    ranked.extend(runs.values().filter_map(|agents| run_row(agents)));
    ranked.sort_by_key(|(trigger, rank, since, created, _)| (*trigger, *rank, *since, *created));
    ranked.into_iter().map(|(.., row)| row).collect()
}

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
        cx.subscribe_in(&model, window, |this, _, change: &Change, window, cx| match change {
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
    use super::{Row, SessionList, Tone, rows};
    use crate::link::{self, Link};
    use crate::state::{self, Session, State};
    use crate::window::{Model, change};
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

    fn member(id: &str, since: u64, run: &str, member: &str, state: &str) -> Value {
        session(id, since, json!({ "state": state, "team": { "runId": run, "teamId": "t", "name": format!("Flow {run}"), "member": member } }))
    }

    fn made_up() -> Vec<Value> {
        vec![
            session("old", 100, json!({})),
            session("resting", 990, json!({ "resting": true, "state": "closed" })),
            session("new", 200, json!({})),
            session("asleep", 980, json!({ "state": "closed" })),
            session("hidden", 970, json!({ "hidden": true })),
            session("auto", 960, json!({ "trigger": { "id": "x" } })),
            session("busy", 10, json!({ "state": "work", "busySince": 60 })),
            session("paused", 50, json!({ "pausedUntil": 9999 })),
            session("broke", 20, json!({ "state": "error", "seenSeq": 1 })),
            session("turn", 30, json!({ "turnFailed": true, "seenSeq": 1 })),
            session("done", 5, json!({ "seenSeq": 1 })),
            session("asks", 1, json!({ "state": "perm", "permissions": [{ "questions": [] }] })),
            session("allow", 2, json!({ "state": "perm", "permissions": [{ "tool": "Bash" }] })),
            member("m1", 45, "0", "m1", "wait"),
            member("lead", 40, "0", "lead", "wait"),
            member("over", 950, "1", "lead", "closed"),
            member("over1", 940, "1", "m1", "closed"),
        ]
    }

    fn parsed(sessions: Vec<Value>) -> Vec<Session> {
        sessions.into_iter().map(|session| serde_json::from_value(session).expect("a session")).collect()
    }

    fn names(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|row| row.name.as_str()).collect()
    }

    #[test]
    fn what_waits_comes_first_then_who_works_then_the_latest() {
        assert_eq!(
            names(&rows(&parsed(made_up()))),
            ["Title allow", "Title asks", "Title done", "Title turn", "Title broke", "Title busy", "Title paused", "Flow 0", "Title new", "Title old", "Title auto"]
        );
    }

    #[test]
    fn a_row_has_the_name_the_title_and_the_state_in_words() {
        let rows = rows(&parsed(made_up()));
        let said: Vec<(&str, &str, Tone)> = rows.iter().map(|row| (row.id.as_str(), row.state, row.tone)).collect();
        assert_eq!(
            said,
            [
                ("allow", "Permission", Tone::Ask),
                ("asks", "Question for you", Tone::Ask),
                ("done", "Done, to review", Tone::Done),
                ("turn", "Failed", Tone::Error),
                ("broke", "Error", Tone::Error),
                ("busy", "Working", Tone::Work),
                ("paused", "Paused (usage limit)", Tone::Idle),
                ("lead", "Waiting", Tone::Idle),
                ("new", "Ready", Tone::Idle),
                ("old", "Ready", Tone::Idle),
                ("auto", "Ready", Tone::Idle),
            ]
        );
        assert_eq!((rows[9].name.as_str(), rows[9].other.as_str()), ("Title old", "Name old"));
        let untitled = super::rows(&parsed(vec![session("a", 1, json!({ "title": null }))]));
        assert_eq!((untitled[0].name.as_str(), untitled[0].other.as_str()), ("Name a", ""));
    }

    #[test]
    fn a_pipeline_run_is_one_row_on_its_lead_unless_a_member_needs_more() {
        let run = |more: Value| {
            let mut m1 = member("m1", 45, "0", "m1", "wait");
            for (key, value) in more.as_object().unwrap() {
                m1[key] = value.clone();
            }
            rows(&parsed(vec![member("lead", 40, "0", "lead", "wait"), m1]))
        };
        let one = |row: &Row| (row.id.clone(), row.state);
        assert_eq!(run(json!({})).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Waiting")]);
        assert_eq!(run(json!({ "state": "work" })).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Working")]);
        assert_eq!(run(json!({ "state": "perm", "permissions": [{ "tool": "Bash" }] })).iter().map(one).collect::<Vec<_>>(), [("lead".into(), "Permission")]);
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
