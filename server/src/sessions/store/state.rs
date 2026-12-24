//! The session state machine (server/session-state.ts): a pure reducer, no I/O. The session feeds it what happens (a
//! message sent, a permission asked, a turn finished, the process gone) and publishes the result. It keeps no counters:
//! the session owns the pending requests and says how many remain.

use shared::types::SessionState::{self, Closed, Done, Error, Perm, Starting, Wait, Work};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MachineInput {
    /// a message is sent and no process is alive: one is being started
    Spawn,
    /// a message is sent to a live process
    Send,
    /// a process started without a message (Remote Control): it waits for one from elsewhere
    Attach,
    /// its folder is being made (a worktree of its own) before any process: it looks like it starts
    Prepare,
    /// the folder is ready (or could not be made): it waits, unless a process started meanwhile
    Prepared,
    /// Claude Code sent its init message
    Init,
    /// the assistant produced output while waiting (a queued message or a background task started a new turn)
    Activity,
    PermissionRequested,
    /// a request was answered or withdrawn; `remaining` requests still wait
    PermissionResolved {
        remaining: usize,
    },
    TurnResult,
    Exit(ExitReason),
}

/// Why the process is gone: asked by the user, by the idle timer, cleanly on its own, or crashed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ExitReason {
    Closed,
    Idle,
    Clean,
    Failed,
}

pub fn reduce(state: &SessionState, input: MachineInput) -> SessionState {
    let restartable = matches!(state, Wait | Done | Closed | Error);
    match input {
        MachineInput::Spawn | MachineInput::Prepare if restartable => Starting,
        MachineInput::Attach if restartable => Wait,
        MachineInput::Prepared if *state == Starting => Wait,
        MachineInput::Send | MachineInput::Activity if *state == Wait => Work,
        // the CLI only sends init once it has a message to work on
        MachineInput::Init if *state == Starting => Work,
        MachineInput::PermissionRequested if matches!(state, Work | Perm) => Perm,
        MachineInput::PermissionResolved { remaining } if *state == Perm => {
            if remaining > 0 {
                Perm
            } else {
                Work
            }
        }
        // a message queued during the turn starts the next one: its first output comes back as activity
        MachineInput::TurnResult if matches!(state, Starting | Work | Perm) => Wait,
        // an idle stop only releases the process: the session stays where it was (waiting)
        MachineInput::Exit(ExitReason::Idle) => Wait,
        MachineInput::Exit(reason) if *state != Closed => match reason {
            ExitReason::Closed => Closed,
            ExitReason::Clean => Done,
            ExitReason::Idle | ExitReason::Failed => Error,
        },
        _ => state.clone(),
    }
}
