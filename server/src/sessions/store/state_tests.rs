use shared::types::SessionState::{self, Closed, Done, Error, Perm, Starting, Wait, Work};

use super::state::ExitReason::{self, Clean, Failed};
use super::state::MachineInput::{self, *};
use super::state::reduce;

fn states(inputs: &[MachineInput], start: SessionState) -> Vec<SessionState> {
    inputs
        .iter()
        .scan(start, |state, input| {
            *state = reduce(state, *input);
            Some(state.clone())
        })
        .collect()
}

fn run(inputs: &[MachineInput], start: SessionState) -> SessionState {
    inputs.iter().fold(start, |state, input| reduce(&state, *input))
}

const RUNNING: [MachineInput; 2] = [Spawn, Init];
const ANSWERED: MachineInput = PermissionResolved { remaining: 0 };

fn exit(reason: ExitReason) -> MachineInput {
    Exit(reason)
}

/// follows the nominal path: starting, work, wait
#[test]
fn follows_the_nominal_path() {
    assert_eq!(states(&[Spawn, Init, TurnResult], Wait), [Starting, Work, Wait]);
}

/// waits with a process started without a message (Remote Control), and works once a message comes from elsewhere
#[test]
fn waits_with_a_process_started_without_a_message() {
    assert_eq!(states(&[Attach, Init, Activity, TurnResult], Closed), [Wait, Wait, Work, Wait]);
    assert_eq!(run(&[Attach], run(&RUNNING, Wait)), Work, "a running turn stays as it is");
}

/// goes work -> perm -> work -> wait around a permission
#[test]
fn goes_through_perm_around_a_permission() {
    assert_eq!(states(&[PermissionRequested, ANSWERED, TurnResult], run(&RUNNING, Wait)), [Perm, Work, Wait]);
}

/// stays in perm while other requests remain
#[test]
fn stays_in_perm_while_requests_remain() {
    let asked = run(&[Spawn, Init, PermissionRequested, PermissionRequested], Wait);
    assert_eq!(reduce(&asked, PermissionResolved { remaining: 1 }), Perm);
    assert_eq!(reduce(&asked, ANSWERED), Work);
}

/// a turn result always means waiting, even with a message queued (its first output wakes the session up again)
#[test]
fn a_turn_result_always_means_waiting() {
    let working = run(&[Spawn, Init, Send], Wait);
    assert_eq!(states(&[TurnResult, Activity, TurnResult], working), [Wait, Work, Wait]);
}

/// a turn result leaves perm too (requests never answered: interrupt, cancel)
#[test]
fn a_turn_result_leaves_perm_too() {
    assert_eq!(run(&[Spawn, Init, PermissionRequested, TurnResult], Wait), Wait);
}

/// a message to a waiting session with a live process starts work directly
#[test]
fn a_message_to_a_waiting_session_starts_work() {
    assert_eq!(run(&[Send], Wait), Work);
}

/// a folder being made looks like a start, and waits once it is ready
#[test]
fn a_folder_being_made_looks_like_a_start() {
    assert_eq!(states(&[Prepare, Prepared], Done), [Starting, Wait]);
    assert_eq!(run(&[Prepared], Work), Work, "a process started meanwhile");
    assert_eq!(run(&[Prepare], Perm), Perm);
}

/// ignores inputs that make no sense in the current state
#[test]
fn ignores_inputs_that_make_no_sense() {
    for input in [PermissionRequested, ANSWERED, TurnResult, Init] {
        assert_eq!(reduce(&Wait, input), Wait, "{input:?}");
    }
    let working = run(&RUNNING, Wait);
    assert_eq!(reduce(&working, Spawn), Work);
    assert_eq!(reduce(&working, Activity), Work);
}

/// maps the end of the process to closed, done or error
#[test]
fn maps_the_end_of_the_process() {
    let asking = run(&[Spawn, Init, PermissionRequested], Wait);
    assert_eq!(reduce(&asking, exit(ExitReason::Closed)), Closed);
    assert_eq!(reduce(&asking, exit(Clean)), Done);
    assert_eq!(reduce(&asking, exit(Failed)), Error);
}

/// an idle stop keeps a waiting session waiting
#[test]
fn an_idle_stop_keeps_a_waiting_session_waiting() {
    let waiting = run(&[Spawn, Init, TurnResult], Wait);
    assert_eq!(reduce(&waiting, exit(ExitReason::Idle)), Wait);
    assert_eq!(reduce(&Error, exit(ExitReason::Idle)), Wait);
}

/// can be restarted from done, closed and error
#[test]
fn can_be_restarted() {
    for state in [Done, Closed, Error] {
        assert_eq!(reduce(&state, Spawn), Starting);
    }
}

/// closing twice changes nothing
#[test]
fn closing_twice_changes_nothing() {
    assert_eq!(reduce(&Closed, exit(ExitReason::Closed)), Closed);
    assert_eq!(reduce(&Closed, exit(Failed)), Closed, "a closed session stays closed");
}
