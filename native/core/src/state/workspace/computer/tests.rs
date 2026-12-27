use serde_json::{Value, json};

use super::*;
use crate::protocol::{ComputerApp, ComputerCard, Session};
use crate::state::desk::PanelView;
use crate::state::workspace::testing::{connected, hear};

fn session(more: Value) -> Session {
    let mut session = json!({ "id": "s", "name": "Ada" });
    for (key, value) in more.as_object().unwrap() {
        session[key] = value.clone();
    }
    serde_json::from_value(session).unwrap()
}

fn on() -> ComputerState {
    ComputerState { on: true, phase: ComputerPhase::Ready, host: "Snowkite".into(), ..ComputerState::default() }
}

fn phase(phase: ComputerPhase) -> ComputerState {
    ComputerState { phase, ..on() }
}

fn missing(missing: &[ComputerMissing]) -> ComputerState {
    ComputerState { missing: missing.to_vec(), ..phase(ComputerPhase::Missing) }
}

fn card() -> ComputerCard {
    ComputerCard { id: "c".into(), app: ComputerApp { bundle_id: "com.apple.TextEdit".into(), name: "TextEdit".into() }, ..ComputerCard::default() }
}

fn held(phase: ComputerPhase, holder: &str, card: Option<ComputerCard>) -> ComputerState {
    ComputerState { holder: Some(holder.into()), card, ..self::phase(phase) }
}

fn view(state: ComputerState) -> ComputerView {
    computer_view(&ComputerSupport::Yes, Some(&state))
}

/// a session the user opened
#[test]
fn a_session_the_user_opened() {
    assert!(may_switch(&session(json!({}))));
}

/// not a trigger’s, a pipeline’s, another agent’s, one on another agent, one of another computer, nor in an untrusted folder
#[test]
fn not_the_others() {
    for more in [
        json!({ "trigger": {} }),
        json!({ "team": {} }),
        json!({ "spawned": true }),
        json!({ "fromRun": true }),
        json!({ "provider": "codex" }),
        json!({ "machine": "abcdefgh" }),
        json!({ "untrusted": true }),
    ] {
        assert!(!may_switch(&session(more.clone())), "{more}");
    }
}

/// shows the tab on a Mac only, an old one included
#[test]
fn shows_the_tab_on_a_mac_only() {
    let plain = session(json!({}));
    assert!(has_computer_tab(&ComputerSupport::Yes, &plain));
    assert!(has_computer_tab(&ComputerSupport::OldMac, &plain));
    assert!(!has_computer_tab(&ComputerSupport::NotMac, &plain));
    assert!(!has_computer_tab(&ComputerSupport::Yes, &session(json!({ "untrusted": true }))));
    assert!(!has_computer_tab(&ComputerSupport::Yes, &session(json!({ "machine": "abcdefgh" }))), "the apps are those of this Mac");
}

/// one view for each state
#[test]
fn one_view_for_each_state() {
    use ComputerView::*;
    let off = ComputerState { on: false, ..phase(ComputerPhase::Off) };
    let failed = |state: ComputerState| ComputerState { failure: Some("it died".into()), ..state };
    let hidden = |state: ComputerState| ComputerState { hidden: Some("password".into()), ..state };
    assert_eq!(computer_view(&ComputerSupport::OldMac, Some(&on())), OldMac);
    assert_eq!(computer_view(&ComputerSupport::Yes, None), Off);
    assert_eq!(view(off.clone()), Off);
    assert_eq!(view(failed(off)), Failure);
    assert_eq!(view(failed(on())), Failure);
    assert_eq!(view(missing(&[ComputerMissing::Screen])), Setup);
    assert_eq!(view(phase(ComputerPhase::Installing)), Setup);
    assert_eq!(view(hidden(phase(ComputerPhase::Paused))), Paused);
    assert_eq!(view(phase(ComputerPhase::Waiting)), Waiting);
    assert_eq!(view(hidden(on())), Hidden);
    assert_eq!(view(on()), Live);
    assert_eq!(view(phase(ComputerPhase::Acting)), Live);
}

/// never draws a picture the server withholds
#[test]
fn never_draws_a_picture_the_server_withholds() {
    use ComputerView::*;
    assert!(shows_picture(Live, Some(&on())));
    assert!(shows_picture(Paused, Some(&on())));
    assert!(!shows_picture(Paused, Some(&ComputerState { hidden: Some("password".into()), ..on() })));
    for view in [Off, OldMac, Setup, Waiting, Hidden, Failure] {
        assert!(!shows_picture(view, Some(&on())), "{view:?}");
    }
}

/// is shown while something is missing, a failure included
#[test]
fn the_guide_is_shown_while_something_is_missing() {
    let failed = |state: ComputerState| ComputerState { failure: Some("no network".into()), ..state };
    assert_eq!(view(failed(missing(&[ComputerMissing::Install]))), ComputerView::Setup);
    assert_eq!(view(failed(phase(ComputerPhase::Installing))), ComputerView::Setup);
}

fn statuses(state: &ComputerState) -> Vec<String> {
    setup_steps(state)
        .iter()
        .map(|step| {
            let id = match step.id {
                StepId::Install => "install",
                StepId::Screen => "screen",
                StepId::Accessibility => "accessibility",
            };
            let status = match step.status {
                StepStatus::Todo => "todo",
                StepStatus::Doing => "doing",
                StepStatus::Done => "done",
            };
            format!("{id} {status}{}", if step.open { " open" } else { "" })
        })
        .collect()
}

/// knows nothing of the permissions before the driver is there
#[test]
fn knows_nothing_of_the_permissions_before_the_driver() {
    use ComputerMissing::*;
    assert_eq!(statuses(&missing(&[Install])), ["install todo open", "screen todo", "accessibility todo"]);
    assert_eq!(statuses(&missing(&["npm".into(), Install])), ["install todo open", "screen todo", "accessibility todo"]);
    let installing = ComputerState { missing: vec![Install], ..phase(ComputerPhase::Installing) };
    assert_eq!(statuses(&installing), ["install doing open", "screen todo", "accessibility todo"]);
}

/// then has one permission under way, the only one at hand
#[test]
fn then_has_one_permission_under_way() {
    use ComputerMissing::*;
    assert_eq!(statuses(&missing(&[Screen, Accessibility])), ["install done", "screen doing open", "accessibility todo"]);
    assert_eq!(statuses(&missing(&[Accessibility])), ["install done", "screen done", "accessibility doing open"]);
}

/// asks again while a permission is under way, not during the install nor over a failure
#[test]
fn asks_again_while_a_permission_is_under_way() {
    use ComputerMissing::*;
    assert!(waits_for_permission(&missing(&[Screen])));
    assert!(waits_for_permission(&missing(&[Accessibility])));
    assert!(!waits_for_permission(&missing(&[Install])));
    assert!(!waits_for_permission(&ComputerState { missing: vec![Install], ..phase(ComputerPhase::Installing) }));
    assert!(!waits_for_permission(&ComputerState { failure: Some("it died".into()), ..missing(&[Screen]) }));
}

/// the session is not shown waiting for the mouse it holds
#[test]
fn is_not_shown_waiting_for_the_mouse_it_holds() {
    let asking = held(ComputerPhase::Waiting, "s", Some(card()));
    assert_eq!(view(asking.clone()), ComputerView::Live);
    assert_eq!(phase_word(&asking), PhaseWord::Asking);
    assert_eq!(phase_word(&held(ComputerPhase::Waiting, "other", None)), PhaseWord::Phase(ComputerPhase::Waiting));
    assert_eq!(phase_word(&held(ComputerPhase::Paused, "s", Some(card()))), PhaseWord::Phase(ComputerPhase::Paused));
    assert_eq!(phase_word(&phase(ComputerPhase::Acting)), PhaseWord::Phase(ComputerPhase::Acting));
}

fn computers(list: Vec<(&str, ComputerState)>) -> std::collections::BTreeMap<String, ComputerState> {
    list.into_iter().map(|(id, state)| (id.to_owned(), state)).collect()
}

/// none while nobody has the mouse, is paused or asks
#[test]
fn no_bar_while_nobody_has_the_mouse() {
    let off = ComputerState { on: false, ..phase(ComputerPhase::Off) };
    assert_eq!(bar_session(&computers(vec![])), None);
    assert_eq!(bar_session(&computers(vec![("a", on()), ("b", off)])), None);
}

/// the one with the mouse, not the one waiting for it
#[test]
fn the_bar_is_the_one_with_the_mouse() {
    let list = computers(vec![("a", held(ComputerPhase::Waiting, "b", None)), ("b", held(ComputerPhase::Acting, "b", None))]);
    assert_eq!(bar_session(&list), Some("b"));
}

/// the paused one, even without the mouse, and the one that asks before it
#[test]
fn the_bar_is_the_paused_one_and_the_one_that_asks_first() {
    assert_eq!(bar_session(&computers(vec![("a", phase(ComputerPhase::Paused))])), Some("a"));
    let list = computers(vec![("a", phase(ComputerPhase::Paused)), ("b", held(ComputerPhase::Waiting, "b", Some(card())))]);
    assert_eq!(bar_session(&list), Some("b"));
}

struct Desk {
    done: Vec<&'static str>,
    /// where "show" leaves the keyboard: a session in a window of its own is shown there
    lands: &'static str,
}

impl ToComputer for Desk {
    fn close_settings(&mut self) {
        self.done.push("settings closed");
    }
    fn close_launcher(&mut self) {
        self.done.push("launcher closed");
    }
    fn show_sessions(&mut self) {
        self.done.push("sessions in sight");
    }
    fn show(&mut self, _: &str) {
        self.done.push("shown");
    }
    fn selected(&self) -> Option<&str> {
        Some(self.lands)
    }
    fn open_computer_panel(&mut self) {
        self.done.push("apps of the Mac");
    }
}

/// shows the session’s Mac apps, whatever lies over the sessions
#[test]
fn a_click_on_the_bar_shows_the_sessions_mac_apps() {
    let mut desk = Desk { done: vec![], lands: "s" };
    go_to_computer("s", &mut desk);
    assert_eq!(desk.done, ["settings closed", "launcher closed", "sessions in sight", "shown", "apps of the Mac"]);
    let mut desk = Desk { done: vec![], lands: "other" };
    go_to_computer("s", &mut desk);
    assert_eq!(desk.done.last(), Some(&"shown"), "a session in a window of its own is shown there, not here");
}

#[test]
fn what_the_server_says_of_the_mac_apps_is_kept() {
    let mut state = connected();
    assert_eq!(state.workspace.computers.support(), &ComputerSupport::NotMac);
    hear(&mut state, json!({ "t": "hello", "sessions": [], "computerSupport": "yes", "computers": { "a": { "on": true } } }));
    assert_eq!(state.workspace.computers.support(), &ComputerSupport::Yes);
    assert!(state.workspace.computers.all()["a"].on);
    hear(&mut state, json!({ "t": "computer", "sessionId": "b", "computer": { "on": true } }));
    hear(&mut state, json!({ "t": "computer", "sessionId": "a", "computer": null }));
    assert_eq!(state.workspace.computers.all().keys().collect::<Vec<_>>(), ["b"]);
    hear(&mut state, json!({ "t": "forgotten", "sessionId": "b" }));
    assert!(state.workspace.computers.all().is_empty());
}

/// gives each line, and whether Return follows it
#[test]
fn gives_each_line_and_whether_return_follows_it() {
    assert_eq!(lines_of("ls"), [("ls", false)]);
    assert_eq!(lines_of("ls\n"), [("ls", true)]);
    assert_eq!(lines_of("a\n\nb"), [("a", true), ("", true), ("b", false)]);
    assert_eq!(lines_of("\n"), [("", true)]);
    assert_eq!(lines_of("").len(), 1);
}

/// draws a chord as the keys of the Mac
#[test]
fn draws_a_chord_as_the_keys_of_the_mac() {
    assert_eq!(keys_of("cmd+shift+s"), ["⌘", "⇧", "S"]);
    assert_eq!(keys_of("Return"), ["↵"]);
}

/// says when the agent acts, and when it waits for the user
#[test]
fn the_tab_says_when_the_agent_acts_and_when_it_waits_for_the_user() {
    use ComputerSignal::*;
    assert_eq!(tab_signal(None), Quiet);
    assert_eq!(tab_signal(Some(&on())), Quiet);
    assert_eq!(tab_signal(Some(&ComputerState { on: false, ..phase(ComputerPhase::Paused) })), Quiet);
    assert_eq!(tab_signal(Some(&phase(ComputerPhase::Waiting))), Quiet);
    assert_eq!(tab_signal(Some(&phase(ComputerPhase::Acting))), Acting);
    assert_eq!(tab_signal(Some(&phase(ComputerPhase::Paused))), Quiet);
    assert_eq!(tab_signal(Some(&ComputerState { card: Some(card()), ..on() })), Asks);
}

/// is not over the Mac apps it would lead to
#[test]
fn the_bar_is_not_over_the_mac_apps_it_would_lead_to() {
    let mut state = connected();
    hear(&mut state, json!({ "t": "hello", "sessions": [{ "id": "s", "name": "Ada" }, { "id": "other", "name": "Bo" }] }));
    state.act(|desk| desk.show("s"));
    state.act(|desk| desk.show_panel(PanelView::Computer));
    assert!(sees_computer(&state.desk, "s"));
    assert!(!sees_computer(&state.desk, "other"));
    state.act(|desk| desk.open_settings(true, None, None));
    assert!(!sees_computer(&state.desk, "s"));
    state.act(|desk| desk.open_settings(false, None, None));
    state.act(|desk| desk.show_panel(PanelView::Thread));
    assert!(!sees_computer(&state.desk, "s"));
}
