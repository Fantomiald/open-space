//! The apps of the Mac, in the window (`src/state/computer.ts`, `computers` of src/state/sessions.ts): whether a session
//! has the tab and what it says from the others, which state its view shows, the steps of the guide, what a card would
//! send, which session the bar at the top is about and where a click on it leads.

use std::collections::BTreeMap;

use super::Change;
use crate::protocol::{ComputerMissing, ComputerPhase, ComputerState, ComputerSupport, Message, Session};
use crate::state::Effects;
use crate::state::desk::{Desk, PanelView};

/// Only a session the user opened, on Claude, in a trusted folder: the server refuses the switch to the others.
pub fn may_switch(session: &Session) -> bool {
    session.machine.is_none() && session.trigger.is_none() && session.team.is_none() && !session.spawned && !session.from_run && session.provider.is_none() && !session.untrusted
}

pub fn has_computer_tab(support: &ComputerSupport, session: &Session) -> bool {
    *support != ComputerSupport::NotMac && may_switch(session)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ComputerView {
    OldMac,
    Off,
    Setup,
    Live,
    Waiting,
    Paused,
    Hidden,
    Failure,
}

pub fn computer_view(support: &ComputerSupport, state: Option<&ComputerState>) -> ComputerView {
    if *support == ComputerSupport::OldMac {
        return ComputerView::OldMac;
    }
    let Some(state) = state else { return ComputerView::Off };
    // the guide says its own failures, with what to do about them
    if state.on && matches!(state.phase, ComputerPhase::Missing | ComputerPhase::Installing) {
        ComputerView::Setup
    } else if state.failure.is_some() {
        ComputerView::Failure
    } else if !state.on {
        ComputerView::Off
    } else if state.phase == ComputerPhase::Paused {
        ComputerView::Paused
    } else if state.phase == ComputerPhase::Waiting && state.card.is_none() {
        // with a card, the session has the mouse: what it waits for is the answer
        ComputerView::Waiting
    } else if state.hidden.is_some() {
        ComputerView::Hidden
    } else {
        ComputerView::Live
    }
}

/// The word of its state: the phase, or that it asks.
#[derive(Debug, Clone, PartialEq)]
pub enum PhaseWord {
    Asking,
    Phase(ComputerPhase),
}

pub fn phase_word(state: &ComputerState) -> PhaseWord {
    if state.card.is_some() && state.phase != ComputerPhase::Paused { PhaseWord::Asking } else { PhaseWord::Phase(state.phase.clone()) }
}

/// What the tab of the Mac apps says from the other tabs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ComputerSignal {
    Quiet,
    /// the agent acts there
    Acting,
    /// a card waits for the user
    Asks,
}

pub fn tab_signal(state: Option<&ComputerState>) -> ComputerSignal {
    match state.filter(|state| state.on) {
        Some(state) if state.card.is_some() => ComputerSignal::Asks,
        Some(state) if state.phase == ComputerPhase::Acting => ComputerSignal::Acting,
        _ => ComputerSignal::Quiet,
    }
}

pub fn shows_picture(view: ComputerView, state: Option<&ComputerState>) -> bool {
    matches!(view, ComputerView::Live | ComputerView::Paused) && state.is_none_or(|state| state.hidden.is_none())
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepId {
    Install,
    Screen,
    Accessibility,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepStatus {
    Todo,
    Doing,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SetupStep {
    pub id: StepId,
    pub status: StepStatus,
    /// what it takes is shown, with its buttons
    pub open: bool,
}

pub fn setup_steps(state: &ComputerState) -> [SetupStep; 3] {
    let missing = |id: StepId| {
        let wanted = match id {
            StepId::Install => ComputerMissing::Install,
            StepId::Screen => ComputerMissing::Screen,
            StepId::Accessibility => ComputerMissing::Accessibility,
        };
        state.missing.contains(&wanted)
    };
    // the permissions are asked of the driver: without it, nothing is known of them
    let no_driver = missing(StepId::Install);
    let done = |id: StepId| !no_driver && !missing(id);
    let ids = [StepId::Install, StepId::Screen, StepId::Accessibility];
    let current = ids.into_iter().find(|id| !done(*id));
    ids.map(|id| {
        if done(id) {
            return SetupStep { id, status: StepStatus::Done, open: false };
        }
        // the install is under way once asked for, a permission as soon as it is the next one to give
        let doing = if id == StepId::Install { state.phase == ComputerPhase::Installing } else { !no_driver && Some(id) == current };
        SetupStep { id, status: if doing { StepStatus::Doing } else { StepStatus::Todo }, open: Some(id) == current }
    })
}

/// Whether to ask `check` again: the user gives a permission in macOS's settings, which tells nobody.
pub fn waits_for_permission(state: &ComputerState) -> bool {
    state.failure.is_none() && setup_steps(state).iter().any(|step| step.id != StepId::Install && step.status == StepStatus::Doing)
}

/// The session the bar at the top is about: the one that asks, is paused or has the mouse.
pub fn bar_session(computers: &BTreeMap<String, ComputerState>) -> Option<&str> {
    let on = || computers.iter().filter(|(_, state)| state.on);
    on().find(|(_, state)| state.card.is_some())
        .or_else(|| on().find(|(_, state)| state.phase == ComputerPhase::Paused))
        .or_else(|| on().find(|(id, state)| state.holder.as_ref() == Some(*id)))
        .map(|(id, _)| id.as_str())
}

/// Whether the window shows this session's Mac apps now, with their own Stop.
pub fn sees_computer(desk: &Desk, session: &str) -> bool {
    desk.ui().escape_reaches_sessions() && desk.focused() == Some(session) && desk.ui().panel(session) == PanelView::Computer
}

/// The lines of a text to type, and which ones it ends with Return: in a terminal, those run.
pub fn lines_of(text: &str) -> Vec<(&str, bool)> {
    let mut lines: Vec<(&str, bool)> = text.split('\n').map(|line| (line, true)).collect();
    if lines.len() > 1 && lines.last() == Some(&("", true)) {
        lines.pop();
    } else if let Some(last) = lines.last_mut() {
        last.1 = false;
    }
    lines
}

/// A chord as the keyboard shows it.
pub fn keys_of(chord: &str) -> Vec<String> {
    let sign = |part: &str| {
        let sign = match part.to_lowercase().as_str() {
            "cmd" | "command" => "⌘",
            "shift" => "⇧",
            "option" | "alt" => "⌥",
            "ctrl" | "control" => "⌃",
            "return" | "enter" => "↵",
            "tab" => "⇥",
            "escape" | "esc" => "Esc",
            "delete" | "backspace" => "⌫",
            "up" => "↑",
            "down" => "↓",
            "left" => "←",
            "right" => "→",
            _ => return part.to_uppercase(),
        };
        sign.to_owned()
    };
    chord.split('+').map(|part| sign(part.trim())).collect()
}

/// What a click on the bar does to the window: the piece that holds what is open gives these.
pub trait ToComputer {
    fn close_settings(&mut self);
    /// the panel of a new session covers the sessions on a narrow window
    fn close_launcher(&mut self);
    /// whatever page lies over the sessions
    fn show_sessions(&mut self);
    fn show(&mut self, session: &str);
    fn selected(&self) -> Option<&str>;
    fn open_computer_panel(&mut self);
}

/// A click on the bar: that session's Mac apps, whatever lies over the sessions.
pub fn go_to_computer(session: &str, window: &mut impl ToComputer) {
    window.close_settings();
    window.close_launcher();
    window.show_sessions();
    window.show(session);
    // a session in a window of its own is shown there, not here
    if window.selected() == Some(session) {
        window.open_computer_panel();
    }
}

#[derive(Debug)]
pub struct Computers {
    all: BTreeMap<String, ComputerState>,
    support: ComputerSupport,
}

impl Default for Computers {
    fn default() -> Self {
        Self { all: BTreeMap::new(), support: ComputerSupport::NotMac }
    }
}

impl Computers {
    /// By session.
    pub fn all(&self) -> &BTreeMap<String, ComputerState> {
        &self.all
    }

    /// Whether the server's computer has apps to drive.
    pub fn support(&self) -> &ComputerSupport {
        &self.support
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        match message {
            Message::Hello { computers, computer_support, .. } => {
                let told = computers.clone().unwrap_or_default();
                for id in self.all.keys().chain(told.keys()) {
                    effects.changed(Change::Computer(id.clone()));
                }
                self.all = told;
                self.support = computer_support.clone().unwrap_or(ComputerSupport::NotMac);
            }
            Message::Computer { session_id, computer } => {
                match computer {
                    Some(computer) => self.all.insert(session_id.clone(), computer.clone()),
                    None => self.all.remove(session_id),
                };
                effects.changed(Change::Computer(session_id.clone()));
            }
            Message::Forgotten { session_id } if self.all.remove(session_id).is_some() => effects.changed(Change::Computer(session_id.clone())),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
