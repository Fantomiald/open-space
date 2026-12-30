//! The mods Snowkite ships, to install (`modCatalog` of `src/state/sessions.ts`), and how far one is that an agent makes
//! (`src/state/mod-making.ts`): it is a mod of the list, with its `making`.

use super::Change;
use crate::protocol::{CatalogMod, Message, Mod, Session, SessionState};
use crate::state::Effects;
use crate::state::list::labels::is_running;

/// Its agent is not there yet: it is about to start for this long after the request.
const STARTING_MS: f64 = 60_000.0;
/// How long one whose agent stopped is still shown as being made.
const SHOWN_AFTER_STOP_MS: f64 = 24.0 * 60.0 * 60_000.0;
/// Past this many times the usual one, it is longer than usual.
const LONGER: f64 = 1.5;

#[derive(Default)]
pub struct Making {
    catalog: Vec<CatalogMod>,
}

impl Making {
    pub fn catalog(&self) -> &[CatalogMod] {
        &self.catalog
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::Hello { mod_catalog, .. } = message {
            self.catalog = mod_catalog.clone().unwrap_or_default();
            effects.changed(Change::ModCatalog);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Working,
    /// its agent waits for an answer
    Asking,
    /// before the end
    Stopped,
}

/// A mod being made.
#[derive(Debug, Clone, Copy)]
pub struct Made<'a> {
    /// its request is read, its screen is built, it is checked
    pub step: usize,
    pub state: Progress,
    /// that of its agent, none until it starts
    pub session: Option<&'a Session>,
}

/// How far `one` is; none for one that is made, or that nobody works on any more.
pub fn making_of<'a>(one: &Mod, sessions: &'a [Session], now: f64) -> Option<Made<'a>> {
    let making = one.making.as_ref().filter(|_| one.draft)?;
    let step = if making.written { 2 } else { usize::from(!one.description.is_empty()) };
    let Some(session) = writer_of(one, sessions) else {
        return (now - making.at < STARTING_MS).then_some(Made { step, state: Progress::Working, session: None });
    };
    let state = match session.state {
        SessionState::Perm => Progress::Asking,
        _ if is_running(session) => Progress::Working,
        _ => Progress::Stopped,
    };
    (state != Progress::Stopped || now - making.at < SHOWN_AFTER_STOP_MS).then_some(Made { step, state, session: Some(session) })
}

/// The agent of a mod: the last one opened in its folder, on this computer.
pub fn writer_of<'a>(one: &Mod, sessions: &'a [Session]) -> Option<&'a Session> {
    sessions.iter().filter(|each| each.machine.is_none() && each.cwd == one.folder).max_by(|a, b| a.created_at.total_cmp(&b.created_at))
}

/// Whether a change `asked` of a mod at this instant is still being made (`src/state/banner-studio.ts`).
pub fn is_changing(asked: Option<f64>, writer: Option<&Session>, now: f64) -> bool {
    if writer.is_some_and(is_running) {
        return true;
    }
    let Some(asked) = asked.filter(|asked| writer.is_none_or(|writer| writer.state_since < *asked)) else { return false };
    now - asked < STARTING_MS
}

/// How long the mods made before took, in milliseconds: the one in the middle.
pub fn usual_time(mods: &[Mod]) -> Option<f64> {
    let mut times: Vec<f64> = mods.iter().filter_map(|one| one.made_in).collect();
    times.sort_by(f64::total_cmp);
    times.get(times.len().saturating_sub(1) / 2).copied()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    Almost,
    Longer,
    /// the usual time is known
    Usual,
    Usually,
}

pub fn pace_of(step: usize, elapsed: f64, usual: Option<f64>) -> Pace {
    match usual {
        Some(usual) if elapsed > usual * LONGER => Pace::Longer,
        _ if step == 2 => Pace::Almost,
        Some(_) => Pace::Usual,
        None => Pace::Usually,
    }
}

/// What a session asks the user: its question, else what it wants to do.
pub fn asked_by(session: &Session) -> Option<&str> {
    let prompt = session.permissions.first()?;
    let question = prompt.questions.as_ref().and_then(|questions| questions.first()).map(|one| one.question.as_str());
    Some(question.unwrap_or(if prompt.detail.is_empty() { &prompt.tool } else { &prompt.detail }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ModMaking, PermissionPrompt, Question};

    const HOUR: f64 = 3_600_000.0;

    fn sales() -> Mod {
        Mod { draft: true, folder: "/mods/sales".into(), making: Some(ModMaking { request: "my sales".into(), at: 1000.0, written: false }), ..Mod::default() }
    }

    fn session(state: SessionState) -> Session {
        Session { id: "s1".into(), cwd: "/mods/sales".into(), state, created_at: 1.0, ..Session::default() }
    }

    /// moves from its request to its screen, then to its check
    #[test]
    fn a_mod_moves_from_its_request_to_its_screen_then_to_its_check() {
        let at_work = [session(SessionState::Work)];
        let step = |one: &Mod| making_of(one, &at_work, 2000.0).map(|made| made.step);
        assert_eq!(step(&sales()), Some(0));
        assert_eq!(step(&Mod { description: "Sales by app".into(), ..sales() }), Some(1));
        assert_eq!(step(&Mod { making: Some(ModMaking { written: true, ..sales().making.unwrap() }), ..sales() }), Some(2));
        assert_eq!(step(&Mod { draft: false, ..sales() }), None);
    }

    /// follows the latest session of its folder
    #[test]
    fn a_mod_follows_the_latest_session_of_its_folder() {
        let state = |sessions: &[Session], now| making_of(&sales(), sessions, now).map(|made| made.state);
        let waits = || session(SessionState::Wait);
        assert_eq!(state(&[session(SessionState::Perm)], 2000.0), Some(Progress::Asking));
        assert_eq!(state(&[waits()], 2000.0), Some(Progress::Stopped));
        assert_eq!(state(&[waits(), Session { id: "s2".into(), created_at: 2.0, ..session(SessionState::Work) }], 2000.0), Some(Progress::Working));
        let elsewhere = [Session { cwd: "/mods/other".into(), ..session(SessionState::Work) }];
        assert!(making_of(&sales(), &elsewhere, 2000.0).is_some_and(|made| made.session.is_none()), "its session is about to start");
        let theirs = [Session { machine: Some("m1".into()), ..session(SessionState::Work) }];
        assert!(making_of(&sales(), &theirs, 2000.0).is_some_and(|made| made.session.is_none()), "the same folder on a linked computer");
        assert_eq!(state(&[], HOUR), None, "nobody works on it");
        assert_eq!(state(&[waits()], 25.0 * HOUR), None);
    }

    /// tells how long it takes from the mods made before
    #[test]
    fn how_long_it_takes_is_told_from_the_mods_made_before() {
        let mods = |times: &[Option<f64>]| times.iter().map(|&made_in| Mod { made_in, ..Mod::default() }).collect::<Vec<_>>();
        assert_eq!(usual_time(&mods(&[None])), None);
        assert_eq!(usual_time(&mods(&[Some(900.0), Some(100.0), None, Some(200.0)])), Some(200.0));
        assert_eq!(pace_of(1, 100.0, None), Pace::Usually);
        assert_eq!(pace_of(1, 100.0, Some(200.0)), Pace::Usual);
        assert_eq!(pace_of(2, 100.0, Some(200.0)), Pace::Almost);
        assert_eq!(pace_of(2, 400.0, Some(200.0)), Pace::Longer);
    }

    #[test]
    fn what_its_agent_asks_is_the_question_else_what_it_wants_to_do() {
        let asking = |prompt: PermissionPrompt| Session { permissions: vec![prompt], ..session(SessionState::Perm) };
        let tool = || PermissionPrompt { tool: "Bash".into(), ..PermissionPrompt::default() };
        assert_eq!(asked_by(&asking(PermissionPrompt { questions: Some(vec![Question { question: "Which app?".into(), ..Question::default() }]), ..tool() })), Some("Which app?"));
        assert_eq!(asked_by(&asking(PermissionPrompt { detail: "npm test".into(), ..tool() })), Some("npm test"));
        assert_eq!(asked_by(&asking(tool())), Some("Bash"));
        assert_eq!(asked_by(&session(SessionState::Perm)), None);
    }
}
