//! What the bar of a window shows: its tabs by section, those there is room for, and what each says.

use snowkite_core::protocol::Session;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::state_label;
use snowkite_core::state::list::queue::attention_kind;
use snowkite_core::state::list::status::{Status, session_status};
use snowkite_core::state::tabs::{Fitting, fitting_tabs};

use crate::Snowkite;
use crate::screens::sessions;

/// A tab shrinks to this before it goes behind the button that lists the others.
const MIN_TAB: f64 = 88.0;
pub const MAX_TAB: f64 = 190.0;
const CHAR: f64 = 7.0;
const PADDING: f64 = 20.0;
const CROSS: f64 = 17.0;
const MARK: f64 = 21.0;
pub const GAP: f64 = 2.0;
/// The button that lists the others, a state in it, and the gap before it.
const MORE: f64 = 64.0;
const MAX_SECTION: f64 = 140.0;
const BUTTON: f64 = 30.0;
const GROUP_GAP: f64 = 8.0;
const GROUP_PADDING: f64 = 0.0;
/// A tab being renamed: room to read what is typed.
const RENAMING: f64 = 160.0;
/// The tab of the session being asked for.
const NEW_TAB: f64 = 164.0;

/// What a tab says of its session. A pipeline speaks for its run, not for the agent in front of it.
#[derive(Clone)]
pub struct Face {
    pub id: String,
    pub name: String,
    pub status: Option<Status>,
    /// its status in the words of the list
    pub state: String,
    pub preview: bool,
    /// a message is written there and not sent
    pub draft: bool,
}

pub struct Section {
    pub key: String,
    pub name: Option<String>,
    pub folded: bool,
    pub tabs: Vec<Face>,
}

pub struct Plan {
    pub sections: Vec<Section>,
    /// the tabs in the bar, in its order
    pub order: Vec<String>,
    /// those there is no room for
    pub hidden: Vec<String>,
    /// the one shown; none while a new session is asked for
    pub current: Option<String>,
    renaming: Option<String>,
}

pub fn find<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == id)
}

/// The tabs closed lately whose session is still there.
pub fn closed(app: &Snowkite) -> Vec<String> {
    let there = |id: &&String| find(app, id).is_some_and(|session| session.state != snowkite_core::protocol::SessionState::Closed);
    app.state.desk.tabs().closed.iter().filter(there).cloned().collect()
}

pub fn face(app: &Snowkite, session: &Session, current: Option<&str>) -> Face {
    let seen = app.state.store.seen();
    let own = display_name(&session.name, session.title.as_deref());
    let (name, status, state, key) = match &session.team {
        Some(team) => {
            let run = sessions::run_face(app, &team.run_id, session);
            (if run.name.is_empty() { own.to_owned() } else { run.name }, run.status, run.state, format!("run:{}", team.run_id))
        }
        None => (own.to_owned(), session_status(session, seen), state_label(session, attention_kind(session, seen)).to_owned(), session.id.clone()),
    };
    Face {
        id: session.id.clone(),
        name,
        status,
        state,
        preview: app.state.desk.tabs().previews.contains(&session.id),
        draft: current != Some(&session.id) && app.state.is_drafted(&key),
    }
}

fn letters(words: &str) -> f64 {
    words.encode_utf16().count() as f64 * CHAR
}

fn width_of(tab: &Face) -> f64 {
    let marks = f64::from(u8::from(tab.status.is_some()) + u8::from(tab.draft)) * MARK;
    (PADDING + letters(&tab.name) + marks).min(MAX_TAB)
}

/// The sections shown in the bar take their room only: the others are behind the button that lists their tabs.
fn section_width(section: &Section, first: bool) -> f64 {
    let inside = if section.folded {
        let mark = if section.tabs.iter().any(|tab| tab.status.is_some()) { MARK - 2.0 } else { 0.0 };
        letters(&section.tabs.len().to_string()) + 4.0 + mark
    } else {
        0.0
    };
    let named = section.name.as_deref().map_or(0.0, |name| 28.0 + letters(name).min(MAX_SECTION) + inside + GAP);
    (if first { 0.0 } else { GROUP_GAP }) + GROUP_PADDING + named
}

impl Plan {
    /// The bar of the window that shows `session`, `room` wide.
    pub fn of(app: &Snowkite, session: &str, adding: bool, room: f64) -> Self {
        let tabs = app.state.desk.tabs();
        let covered = super::strip::in_strip(app) && app.state.desk.ui().sessions_covered();
        let current = (!adding && !covered).then(|| session.to_owned());
        let alone = [session.to_owned()];
        let group = tabs.group_of(session).unwrap_or(&alone);
        let sections = app.state.tab_sections(group).into_iter().map(|section| Section {
            folded: section.name.is_some() && tabs.folded.contains(&section.key),
            tabs: section.ids.iter().filter_map(|id| Some(face(app, find(app, id)?, current.as_deref()))).collect(),
            key: section.key,
            name: section.name,
        });
        let renaming = app.tab_bar.rename.as_ref().map(|named| named.0.clone());
        let mut plan = Self { sections: sections.collect(), order: vec![], hidden: vec![], current, renaming };
        let beside = BUTTON * if closed(app).is_empty() { 1.0 } else { 2.0 } + if adding { NEW_TAB } else { 0.0 } + super::strip::pages_width(app);
        let first = plan.fitting(room - beside, group.len(), &app.state.desk.tabs().visited, |_| true);
        let fit = plan.fitting(room - beside, group.len(), &app.state.desk.tabs().visited, |section| section.folded || section.tabs.iter().any(|tab| first.contains(&tab.id)));
        (plan.order, plan.hidden) = plan.laid_out().map(|tab| tab.id.clone()).partition(|id| fit.contains(id));
        plan
    }

    /// The tabs of the sections that are not folded, and the one shown.
    fn laid_out(&self) -> impl Iterator<Item = &Face> {
        self.sections.iter().flat_map(|section| section.tabs.iter().filter(|tab| !section.folded || Some(&tab.id) == self.current.as_ref()))
    }

    /// The least a tab takes.
    pub fn needed(&self, tab: &Face) -> f64 {
        if self.renaming.as_ref() == Some(&tab.id) {
            return RENAMING;
        }
        width_of(tab).min(MIN_TAB) + if self.current.as_ref() == Some(&tab.id) { CROSS } else { 0.0 }
    }

    fn fitting(&self, room: f64, all: usize, visited: &std::collections::BTreeMap<String, f64>, among: impl Fn(&Section) -> bool) -> Vec<String> {
        let among: Vec<&Section> = self.sections.iter().filter(|section| among(section)).collect();
        let chips: f64 = among.iter().enumerate().map(|(at, section)| section_width(section, at == 0)).sum();
        let has = |id: &str| among.iter().any(|section| section.tabs.iter().any(|tab| tab.id == id));
        let tabs: Vec<Fitting> = self
            .laid_out()
            .filter(|tab| has(&tab.id))
            .map(|tab| Fitting {
                id: tab.id.clone(),
                need: self.needed(tab) + GAP,
                visited: if self.renaming.as_ref() == Some(&tab.id) { Some(f64::INFINITY) } else { visited.get(&tab.id).copied() },
            })
            .collect();
        let inside: usize = among.iter().map(|section| section.tabs.len()).sum();
        fitting_tabs(&tabs, self.current.as_deref(), room - chips - if inside < all { MORE } else { 0.0 }, MORE)
    }

    /// The tabs of a section that are in the bar.
    pub fn in_bar<'a>(&'a self, section: &'a Section) -> Vec<&'a Face> {
        section.tabs.iter().filter(|tab| self.order.contains(&tab.id)).collect()
    }

    /// The least a section takes, with its tabs in the bar.
    pub fn least(&self, section: &Section) -> f64 {
        self.least_tabs(section) + section_width(section, true)
    }

    /// The least its tabs in the bar take.
    pub fn least_tabs(&self, section: &Section) -> f64 {
        self.in_bar(section).iter().map(|tab| self.needed(tab) + GAP).sum()
    }
}
