//! What the windows do with the tabs (`src/state/sessions.ts`, the rules themselves in `state/tabs`). With the
//! settings on windows, or in a window too narrow to hold several, none of this moves anything.
//!
//! A screen reads `desk.tabs()`, `desk.tabbed()` and `state.tab_sections(group)`, and changes them through `state.act`.
//! Three things are left to it: to call `state.go_on(now, typing)` once `desk.go_on_at()` is past, to take the
//! keyboard where `WentOn` says, and to tell `desk.holds_files` which fields have a file waiting.

use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use super::super::layout::docking::{self, mod_of_slot};
use super::super::layout::stack::{self, Columns, FOCUS_TILING as TILING};
use super::super::layout::windows::{FreeLayout, without_window};
use super::super::list::queue::{attention_kind, is_working};
use super::super::list::status::{RunReason as Listed, user_queue};
use super::super::tabs::{Grouping, TabSection, Tabs, carried, landing, neighbour, pages_before, tab_line, tab_sections};
use super::super::teams::runs::{RunReason, run_progress};
use super::windows::with_box_of;
use super::{Change, Click, Desk, SwarmPanel, View};
use crate::protocol::{Session, SessionLayout, SessionState, TeamRun};
use crate::state::store::Store;
use crate::state::{Effects, State};

#[cfg(test)]
mod tests;

/// The tabs not shown that keep their conversation: going back to one is immediate.
const RECENT: usize = 6;
/// The answer stays in sight for that long before the next session takes its place.
const NEXT_AFTER_MS: f64 = 500.0;
const QUIET_CHECK_MS: f64 = 60.0 * 60.0 * 1000.0;

/// What a session shows in: its pipeline's conversation, else its own.
fn room_key<'a>(sessions: &'a [Session], id: &'a str) -> &'a str {
    let team = sessions.iter().find(|session| session.id == id).and_then(|session| session.team.as_ref());
    team.map_or(id, |team| &team.run_id)
}

fn sections_of(desk: &Desk, store: &Store, group: &[String]) -> Vec<TabSection> {
    let preferences = store.preferences();
    let grouping = Grouping {
        sections: preferences.and_then(|preferences| preferences.list_sections.as_ref()),
        by_tag: preferences.and_then(|preferences| preferences.sections_by_tag).unwrap_or(true),
        grouped: preferences.and_then(|preferences| preferences.tabs_by_section).unwrap_or(true),
    };
    let whole: Vec<Session>;
    let sessions = if desk.leaving.is_empty() {
        store.sessions()
    } else {
        whole = store.sessions().iter().chain(&desk.leaving).filter(|session| group.contains(&session.id)).cloned().collect();
        &whole
    };
    tab_sections(group, sessions, grouping, |run| desk.run_tags.get(run))
}

impl Desk {
    /// The time of the computer, in milliseconds.
    fn now(&self) -> f64 {
        self.clock.unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as f64)
    }

    /// Whether the sessions show as tabs here: as the settings say, in a window wide enough for several.
    pub fn tabbed(&self) -> bool {
        self.tabs.on && stack::can_arrange(self.width())
    }

    /// When to call `State::go_on`: an answer was given, and the next session waiting may take its place.
    pub fn go_on_at(&self) -> Option<f64> {
        self.go_on.as_ref().map(|(_, at)| *at)
    }

    /// The fields, by the keys of their drafts, that hold a file waiting or on its way.
    pub fn holds_files(&mut self, keys: BTreeSet<String>) {
        self.files = keys;
    }

    /// The tab shown after `id` of its window, when it has another.
    fn after(&self, store: &Store, id: &str) -> Option<String> {
        let sections = sections_of(self, store, self.tabs.group_of(id)?);
        neighbour(&sections.into_iter().flat_map(|section| section.ids).collect::<Vec<_>>(), id)
    }

    /// Whether one window shows the tabs of all the sessions: those of the pages are on the same line.
    pub fn one_bar(&self) -> bool {
        self.open.len() <= 1 && self.ui.columns.iter().flatten().all(|slot| mod_of_slot(slot).is_none())
    }

    /// The tabs on the line of the window that shows `bar`, in their order; those of the pages alone without it.
    fn line(&self, store: &Store, bar: Option<&str>) -> Vec<String> {
        let Some(bar) = bar else { return self.ui.page_tabs.clone() };
        let sections = sections_of(self, store, self.tabs.group_of(bar).unwrap_or_default());
        let sessions: Vec<String> = sections.into_iter().flat_map(|section| section.ids).collect();
        if self.one_bar() { tab_line(&sessions, &self.ui.page_tabs, &self.tabs.pages) } else { sessions }
    }

    /// Before which tab the one carried lands when let go before `before` (none: last); none where it cannot.
    fn tab_landing(&self, store: &Store, id: &str, bar: Option<&str>, before: Option<&str>) -> Option<Option<String>> {
        let as_asked = Some(before.map(str::to_owned));
        if self.ui.page_tabs.iter().any(|page| page == id) {
            return as_asked.filter(|_| bar.is_none() || self.one_bar());
        }
        let group = self.tabs.group_of(bar?)?;
        if !group.iter().any(|tab| tab == id) {
            return as_asked;
        }
        let sections = sections_of(self, store, group);
        let section = |tab: &str| sections.iter().find(|section| section.ids.iter().any(|each| each == tab)).map(|section| section.key.clone());
        landing(&self.line(store, bar), id, before, section)
    }

    /// The tab of the group of `into` that `id` goes before, to be where the `line` has it. The group mixes the sections:
    /// the last tab of one is told by the tab before it.
    fn next_in_group(&self, store: &Store, line: &[String], id: &str, into: &str) -> Option<String> {
        let group = self.tabs.group_of(into)?;
        let at = line.iter().position(|tab| tab == id)?;
        let in_group = |tab: &&String| group.contains(tab);
        let next = line[at + 1..].iter().find(in_group);
        if !group.iter().any(|tab| tab == id) {
            return next.cloned();
        }
        let sections = sections_of(self, store, group);
        let together = |tab: &&String| sections.iter().any(|section| section.ids.contains(tab) && section.ids.iter().any(|each| each == id));
        next.filter(together).cloned().or_else(|| {
            let last = line[..at].iter().rfind(in_group)?;
            group.iter().filter(|tab| *tab != id).skip_while(|tab| *tab != last).nth(1).cloned()
        })
    }

    /// The windows once a tab has one of its own, on the right, the next one taking its place where it was; none when
    /// there is no room.
    fn standing_apart(&self, store: &Store, id: &str) -> Option<(Columns, Option<String>)> {
        let open = self.open.iter().any(|open| open == id);
        let next = open.then(|| self.after(store, id)).flatten();
        if open && next.is_none() {
            return None;
        }
        let columns = &self.ui.columns;
        let left = next.as_ref().map_or_else(|| columns.clone(), |next| stack::replace_in(columns, id, next));
        let max = stack::max_columns(self.width(), TILING);
        let columns = if left.len() < max && !left.is_empty() {
            let mut columns = left;
            columns.push(vec![id.to_owned()]);
            columns
        } else {
            stack::add_to(&left, id, max, TILING)?
        };
        Some((columns, next))
    }

    /// The sessions whose conversations stay in memory: those drawn, and in tabs the last ones seen.
    pub(in crate::state) fn logs_kept(&self) -> Vec<String> {
        let mut kept = self.held.clone();
        if self.tabs.on {
            let recent = self.tabs.recent(&self.held, usize::MAX).into_iter().filter(|id| self.followed.contains(id)).take(RECENT);
            kept.extend(recent);
        }
        kept
    }
}

impl Click<'_> {
    pub(super) fn set_tabs(&mut self, tabs: Tabs) {
        let tabs = tabs.pages_kept(&self.desk.tabs, |group| self.in_order(group));
        if self.desk.tabs != tabs {
            self.desk.tabs = tabs;
            self.changed(Change::Tabs);
        }
    }

    /// The group of a session's tab, when the sessions show as tabs.
    fn group_in_tabs(&self, id: &str) -> Option<Vec<String>> {
        self.desk.tabbed().then(|| self.desk.tabs.group_of(id).map(<[String]>::to_vec)).flatten()
    }

    /// A window's tabs in the order the bar shows them.
    fn in_order(&self, group: &[String]) -> Vec<String> {
        sections_of(self.desk, self.store, group).into_iter().flat_map(|section| section.ids).collect()
    }

    /// The tab shown after `id` of this window, when it has another.
    fn after(&self, id: &str) -> Option<String> {
        self.desk.after(self.store, id)
    }

    /// The tabs follow the windows, which showed `before`.
    pub(super) fn follow_windows(&mut self, before: &[String]) {
        if self.desk.tabbed() {
            let waits = |id: &str| self.session(id).is_none();
            let next = self.desk.tabs.settled(before, &self.desk.open, waits).one_per_run(self.store.sessions(), &self.desk.open);
            self.set_tabs(next);
        }
        if self.desk.tabs.on {
            let left: Vec<String> = before.iter().filter(|id| !self.desk.open.contains(id)).cloned().collect();
            self.set_tabs(self.desk.tabs.left_now(&left, self.desk.now()));
        }
        self.desk.followed.extend(self.desk.open.iter().cloned());
    }

    /// The tab that has the keyboard is dated: when it was last gone to.
    pub(super) fn visit(&mut self, id: &str, came: bool) {
        let tabs = &self.desk.tabs;
        if tabs.on && tabs.group_of(id).is_some() && (came || !tabs.visited.contains_key(id)) {
            self.set_tabs(tabs.visited_now(id, self.desk.now()));
        }
    }

    /// `next` takes the place of `previous` in its window, enlarged or floating as it was.
    fn swap_window(&mut self, previous: &str, next: &str, focused: bool) {
        let zoomed = self.desk.ui.zoomed.as_deref() == Some(previous);
        let columns = stack::replace_in(&self.desk.ui.columns, previous, next);
        let free = with_box_of(&self.desk.ui.free, previous, next);
        self.arrange(columns, Some(free));
        if zoomed {
            self.zoom(Some(next));
        }
        if focused {
            self.focus(next);
        }
    }

    /// Goes to a session's tab, opened in the window in use when it has none. `stays`: the next one opened does not
    /// take its place.
    pub fn open_tab(&mut self, id: &str, stays: bool) {
        let tabs = &self.desk.tabs;
        let id = tabs.tab_for(self.store.sessions(), id);
        let group = tabs.group_of(&id);
        let here = match group {
            Some(group) => group.iter().find(|tab| self.is_open(tab)),
            None => self.desk.focused.as_ref().filter(|focused| self.is_open(focused)).or_else(|| self.desk.open.first()),
        };
        let here = here.cloned();
        let next = if stays && group.is_none() { tabs.reopened(&id, here.as_deref()) } else { tabs.with_tab(&id, here.as_deref(), !stays) };
        self.set_tabs(next);
        if std::mem::take(&mut self.desk.ui.launcher_open) {
            self.changed(Change::Dialogs);
        }
        if self.desk.ui.zoomed.is_some() && self.desk.ui.zoomed != here {
            self.zoom(None);
        }
        match here {
            Some(here) if here == id => self.focus(&id),
            Some(here) => self.swap_window(&here, &id, true),
            None => {
                let columns = stack::add_to(&self.desk.ui.columns, &id, self.max_columns(), TILING).unwrap_or_else(|| vec![vec![id.clone()]]);
                self.arrange(columns, None);
                self.focus(&id);
            }
        }
    }

    /// A tab the user writes in or picked stays; `key`: a session, or a pipeline's draft.
    pub fn keep_tab(&mut self, key: &str) {
        let tabs = &self.desk.tabs;
        if !tabs.on {
            return;
        }
        let of_draft = |id: &str| self.session(id).and_then(|session| session.team.as_ref()).is_some_and(|team| key.strip_prefix("run:") == Some(team.run_id.as_str()));
        if let Some(id) = tabs.previews.iter().find(|id| *id == key || of_draft(id)) {
            self.set_tabs(tabs.fixed(id));
        }
    }

    /// Several tabs closed at once: the last one asked is the last to open again.
    pub fn close_tabs(&mut self, ids: &[String]) {
        let (shown, hidden): (Vec<&String>, Vec<&String>) = ids.iter().partition(|id| self.is_open(id));
        let hidden: Vec<&String> = hidden.into_iter().rev().collect();
        self.set_tabs(self.desk.tabs.without_tabs(&hidden));
        for id in shown {
            self.close(id);
        }
    }

    /// Takes one of the open sessions out. In tabs, its tab closes too and the next one of its window takes its place.
    pub fn close(&mut self, id: &str) {
        if self.desk.ui.swarm_panel == Some(SwarmPanel::Session) && self.desk.focused.as_deref() == Some(id) {
            self.open_swarm_panel(None);
        }
        let Some(group) = self.group_in_tabs(id) else {
            self.close_window(id);
            return;
        };
        let shown = self.is_open(id);
        let next = shown.then(|| neighbour(&self.in_order(&group), id)).flatten();
        self.set_tabs(self.desk.tabs.without_tabs(&[id]));
        match next {
            Some(next) => {
                self.swap_window(id, &next, self.desk.focused.as_deref() == Some(id));
                self.desk.ui.views.remove(id);
            }
            None if shown => self.close_window(id),
            None => {}
        }
    }

    /// A tab carried to the window of `into`, before the tab `before` (none: last).
    pub fn move_tab(&mut self, id: &str, into: &str, before: Option<&str>) {
        let tabs = &self.desk.tabs;
        let (Some(from), Some(to)) = (tabs.group_of(id), tabs.group_of(into)) else { return };
        let target = to.iter().find(|tab| self.is_open(tab)).filter(|_| from != to).cloned();
        let moved = tabs.moved(id, into, before);
        let Some(target) = target else {
            self.set_tabs(moved);
            return;
        };
        let next = self.is_open(id).then(|| self.after(id)).flatten();
        let (columns, free) = (&self.desk.ui.columns, &self.desk.ui.free);
        let (columns, free) = match next {
            _ if !self.is_open(id) => (columns.clone(), free.clone()),
            Some(next) => (stack::replace_in(columns, id, &next), with_box_of(free, id, &next)),
            None => (stack::remove_from(columns, id, TILING), without_window(free, id)),
        };
        self.set_tabs(moved);
        self.desk.ui.zoomed = None;
        let columns = stack::replace_in(&columns, &target, id);
        self.arrange(columns, Some(with_box_of(&free, &target, id)));
        self.focus(id);
    }

    /// A tab carried by hand in its bar, before `before` (none: last): a session keeps to its section, a page goes
    /// anywhere. `bar`: a session of the window it goes to; none where there are only pages.
    pub fn carry_tab(&mut self, id: &str, bar: Option<&str>, before: Option<&str>) {
        let Some(before) = self.desk.tab_landing(self.store, id, bar, before) else { return };
        let before = before.as_deref();
        let pages = self.desk.ui.page_tabs.clone();
        let line = carried(&self.desk.line(self.store, bar), id, before);
        if pages.iter().any(|page| page == id) {
            let mut tabs = self.desk.tabs.clone();
            if self.desk.one_bar() && bar.is_some() {
                tabs.pages = pages_before(&line, &pages);
            } else if let Some(session) = before.and_then(|before| tabs.pages.get(before)).cloned() {
                tabs.pages.insert(id.to_owned(), session);
            } else {
                tabs.pages.remove(id);
            }
            self.set_tabs(tabs);
            self.desk.ui.page_tabs = line.into_iter().filter(|tab| pages.contains(tab)).collect();
            self.changed(Change::Pages);
            return;
        }
        let Some(into) = bar else { return };
        let next = self.desk.next_in_group(self.store, &line, id, into);
        self.move_tab(id, into, next.as_deref());
        if self.desk.one_bar() {
            let tabs = Tabs { pages: pages_before(&line, &pages), ..self.desk.tabs.clone() };
            self.set_tabs(tabs);
        }
    }

    /// The sections folded in the bar.
    pub fn fold_tabs(&mut self, section: &str) {
        let mut tabs = self.desk.tabs.clone();
        match tabs.folded.iter().position(|folded| folded == section) {
            Some(at) => drop(tabs.folded.remove(at)),
            None => tabs.folded.push(section.to_owned()),
        }
        self.set_tabs(tabs);
    }

    /// Whether a tab has room for a window of its own.
    pub fn has_window_room(&self, id: &str) -> bool {
        self.desk.standing_apart(self.store, id).is_some()
    }

    /// In tabs, what is asked beside the open ones: the tab goes to a window of its own.
    pub(super) fn tab_apart(&mut self, id: &str) {
        let id = self.desk.tabs.tab_for(self.store.sessions(), id);
        let Some((columns, next)) = self.desk.standing_apart(self.store, &id) else {
            self.open_tab(&id, true);
            return;
        };
        self.set_tabs(self.desk.tabs.apart(&id));
        (self.desk.ui.zoomed, self.desk.ui.launcher_open) = (None, false);
        let free = next.map_or_else(|| self.desk.ui.free.clone(), |next| with_box_of(&self.desk.ui.free, &id, &next));
        self.arrange(columns, Some(free));
        self.focus(&id);
    }

    /// The sessions go from windows to tabs, or back, as the settings say.
    pub fn apply_layout(&mut self) {
        // a server older than the tabs sends no layout: what was remembered stays
        let Some(layout) = self.store.preferences().and_then(|preferences| preferences.session_layout.as_ref()) else { return };
        let on = *layout == SessionLayout::Tabs;
        if on == self.desk.tabs.on {
            return;
        }
        if on {
            let groups = if self.desk.open.is_empty() { Vec::new() } else { vec![self.desk.open.clone()] };
            self.set_tabs(Tabs { on, previews: Vec::new(), groups, ..self.desk.tabs.clone() });
            if self.desk.tabbed()
                && let Some(id) = self.desk.focused.clone().or_else(|| self.desk.open.first().cloned())
            {
                self.select(Some(&id));
            }
            return;
        }
        let hidden = self.desk.tabs.recent(&self.desk.open, usize::MAX);
        let room = if self.desk.open.is_empty() || !stack::can_arrange(self.desk.width()) { 0 } else { self.max_columns().saturating_sub(self.desk.ui.columns.len()) };
        let back: Vec<String> = hidden.into_iter().filter(|id| self.session(id).is_some()).take(room).collect();
        let windows: Vec<String> = self.desk.open.iter().chain(&back).cloned().collect();
        self.set_tabs(self.desk.tabs.set_aside(&windows));
        if !back.is_empty() {
            let mut columns = self.desk.ui.columns.clone();
            columns.extend(back.into_iter().map(|id| vec![id]));
            self.arrange(columns, None);
        }
    }

    /// The tab of a pipeline shown through an agent that goes stays, through another of its agents.
    pub(super) fn hand_over(&mut self, gone: &[String]) {
        if !self.desk.tabbed() {
            return;
        }
        for id in gone {
            let Some(run) = self.desk.runs.get(id).cloned() else { continue };
            if self.desk.tabs.group_of(id).is_none() {
                continue;
            }
            let of_run = |session: &&Session| !gone.contains(&session.id) && session.team.as_ref().is_some_and(|team| team.run_id == run);
            let Some(other) = self.store.sessions().iter().find(of_run).map(|session| session.id.clone()) else { continue };
            if self.desk.tabs.group_of(&other).is_some() {
                continue;
            }
            if self.is_open(id) {
                self.swap_window(id, &other, self.desk.focused.as_deref() == Some(id));
            } else {
                self.set_tabs(self.desk.tabs.in_tab_of(id, &other));
            }
        }
    }

    /// A session whose machine left is no longer shown, its tab waiting for it where it is.
    pub(super) fn step_aside(&mut self, id: &str, gone: &[String]) {
        let group = self.desk.tabs.group_of(id).unwrap_or_default();
        if let Some(next) = self.in_order(group).into_iter().find(|other| !gone.contains(other)) {
            self.swap_window(id, &next, self.desk.focused.as_deref() == Some(id));
            return;
        }
        let tabs = self.desk.tabs.clone();
        self.close_window(id);
        if self.desk.open.is_empty() {
            self.set_tabs(tabs);
        }
    }

    /// The window is wider or narrower: a tab is shown again where there is none, and the grid keeps one of them.
    pub(super) fn fit_tabs(&mut self) {
        let max = self.max_columns();
        let columns = &self.desk.ui.columns;
        let mut fitted = stack::fit_columns(columns, max, TILING);
        // in tabs a session stays shown: the mods make room for it
        if !docking::sessions_in(columns).is_empty() && docking::sessions_in(&fitted).is_empty() {
            let owned = |ids: Vec<&str>| ids.into_iter().map(str::to_owned).collect::<Vec<_>>();
            let sessions = owned(docking::sessions_in(columns));
            let mods = columns.iter().flatten().filter(|id| mod_of_slot(id).is_some()).cloned().collect();
            fitted = stack::fit_columns(&[sessions, mods], max, TILING);
        }
        if self.desk.open.is_empty() {
            let last = self.desk.tabs.recent(&[], usize::MAX).into_iter().find(|id| self.session(id).is_some());
            if let Some(last) = last {
                self.open_tab(&last, false);
            }
            return;
        }
        let open = self.desk.open.clone();
        self.follow_windows(&open);
        if fitted == self.desk.ui.columns {
            return;
        }
        self.arrange(fitted, None);
        if let Some(first) = self.desk.open.first().cloned()
            && !self.desk.focused.as_ref().is_some_and(|focused| self.is_open(focused))
        {
            self.focus(&first);
        }
    }

    /// Goes back to the tab shown before; false without one.
    pub fn show_last_tab(&mut self) -> bool {
        if !self.desk.tabbed() {
            return false;
        }
        let shown: Vec<String> = self.desk.focused.iter().cloned().collect();
        let Some(last) = self.desk.tabs.recent(&shown, usize::MAX).into_iter().find(|id| self.session(id).is_some()) else { return false };
        if self.desk.ui.sessions_covered() {
            self.set_view(View::Focus);
        }
        self.show(&last);
        true
    }

    /// Goes on to the next session waiting, as the settings say, once `session`, or its pipeline, has nothing more to
    /// ask.
    pub(super) fn go_on_after(&mut self, session: &str, now: f64) {
        let sessions = self.store.sessions();
        let room = room_key(sessions, session);
        let asked: usize = sessions.iter().filter(|each| room_key(sessions, &each.id) == room).map(|each| each.permissions.len()).sum();
        let wanted = self.store.preferences().and_then(|preferences| preferences.next_after_answer) == Some(true);
        if wanted && asked <= 1 {
            self.desk.go_on = Some((room.to_owned(), now + NEXT_AFTER_MS));
        }
    }
}

/// The same reason, in the words of the list.
fn listed(reason: RunReason) -> Listed {
    match reason {
        RunReason::Permission => Listed::Permission,
        RunReason::Question => Listed::Question,
        RunReason::Go => Listed::Go,
        RunReason::Blocked => Listed::Blocked,
        RunReason::Interrupted => Listed::Interrupted,
        RunReason::Answer => Listed::Answer,
        RunReason::Ko => Listed::Ko,
        RunReason::Halted => Listed::Halted,
        RunReason::Working => Listed::Working,
        RunReason::Failed => Listed::Failed,
        RunReason::Waiting => Listed::Waiting,
        RunReason::Finished => Listed::Finished,
        RunReason::Resting => Listed::Resting,
    }
}

/// Whether nothing goes on in a session, its background work included, and it asks or leaves nothing to the user.
fn is_idle(session: &Session) -> bool {
    !matches!(session.state, SessionState::Starting | SessionState::Work | SessionState::Perm)
        && !is_working(session)
        && session.permissions.is_empty()
        && session.pending.as_ref().is_none_or(Vec::is_empty)
}

impl State {
    /// A window's tabs by section of the session list, as the bar shows them.
    pub fn tab_sections(&self, group: &[String]) -> Vec<TabSection> {
        sections_of(&self.desk, &self.store, group)
    }

    /// The tabs on the line of the window that shows `bar`, in their order; those of the pages alone without it.
    pub fn tab_line(&self, bar: Option<&str>) -> Vec<String> {
        self.desk.line(&self.store, bar)
    }

    /// Whether the tab carried can be let go before `before` (none: last).
    pub fn tab_lands(&self, id: &str, bar: Option<&str>, before: Option<&str>) -> bool {
        self.desk.tab_landing(&self.store, id, bar, before).is_some()
    }

    /// Where a tab goes one place to the left, and one to the right: before which tab (none: last).
    pub fn tab_steps(&self, id: &str, bar: Option<&str>) -> (Option<Option<String>>, Option<Option<String>>) {
        let line = self.tab_line(bar);
        let Some(at) = line.iter().position(|tab| tab == id) else { return (None, None) };
        let lands = |before: &Option<String>| {
            let landed = self.desk.tab_landing(&self.store, id, bar, before.as_deref());
            landed.is_some_and(|landed| carried(&line, id, landed.as_deref()) != line)
        };
        let left = at.checked_sub(1).map(|left| Some(line[left].clone())).filter(lands);
        let right = (at + 1 < line.len()).then(|| line.get(at + 2).cloned()).filter(lands);
        (left, right)
    }

    /// Whether something is typed and not sent in the field of this draft, or a file waits there.
    pub fn is_drafted(&self, key: &str) -> bool {
        !self.store.drafts().read(key).is_empty() || self.desk.files.contains(key)
    }

    /// Whether a tab has room for a window of its own.
    pub fn has_window_room(&self, id: &str) -> bool {
        self.desk.standing_apart(&self.store, id).is_some()
    }

    /// Whether a tab has nothing to say: its session idle, read, and no message being written to it. A pipeline has
    /// one tab, which speaks for all its agents.
    pub fn is_calm(&self, id: &str) -> bool {
        let (sessions, seen) = (self.store.sessions(), self.store.seen());
        let Some(session) = sessions.iter().find(|session| session.id == id) else { return false };
        let Some(team) = &session.team else { return is_idle(session) && attention_kind(session, seen).is_none() && !self.is_drafted(id) };
        let of_run = |each: &&Session| each.team.as_ref().is_some_and(|other| other.run_id == team.run_id);
        if self.is_drafted(&format!("run:{}", team.run_id)) || sessions.iter().filter(of_run).any(|each| !is_idle(each)) {
            return false;
        }
        let live = |run: &&TeamRun| run.id == team.run_id && run.ended != Some(true);
        match self.teams.pipelines().runs.iter().find(live) {
            Some(run) => matches!(run_progress(run, sessions, seen).reason, RunReason::Resting | RunReason::Halted),
            None => attention_kind(session, seen).is_none(),
        }
    }

    /// Closes the tabs left alone for as long as the settings say.
    pub fn close_quiet_tabs(&mut self) -> Effects {
        let days = self.store.preferences().and_then(|preferences| preferences.quiet_tabs).unwrap_or(0);
        if !self.desk.tabs.on {
            return Effects::default();
        }
        let quiet = self.desk.tabs.quiet(&self.desk.open, days, self.desk.now(), |id| self.is_calm(id));
        self.act(|desk| desk.set_tabs(desk.desk.tabs.without_tabs(&quiet))).1
    }

    /// The same, when it is time to look: once the server has spoken, then every hour, and when the setting changes.
    pub(in crate::state) fn quiet_tabs_due(&mut self, now: f64, effects: &mut Effects) {
        let days = self.store.preferences().and_then(|preferences| preferences.quiet_tabs).unwrap_or(0);
        let looked = self.desk.quiet_looked.is_some_and(|(at, then)| then == days && now - at < QUIET_CHECK_MS);
        if days == 0 || !self.desk.greeted || looked {
            return;
        }
        self.desk.quiet_looked = Some((now, days));
        let closed = self.close_quiet_tabs();
        effects.changes.extend(closed.changes);
        effects.send.extend(closed.send);
    }

    /// The session that waits for the user after the one in sight, then those with something left to finish.
    fn next_waiting(&self, leftovers: bool) -> Option<String> {
        let (sessions, seen) = (self.store.sessions(), self.store.seen());
        let runs = &self.teams.pipelines().runs;
        let covered = self.desk.ui.sessions_covered();
        let in_sight = self.desk.focused.as_deref().filter(|_| !covered).map(|id| room_key(sessions, id));
        let after = |waiting: Vec<&Session>| {
            let at = waiting.iter().position(|session| Some(room_key(sessions, &session.id)) == in_sight);
            let next = match at {
                Some(at) => waiting.get(at + 1).or_else(|| waiting.first().filter(|_| at > 0)),
                None => waiting.first(),
            };
            next.map(|session| session.id.clone())
        };
        let queue = user_queue(sessions.iter(), runs, seen, |run| listed(run_progress(run, sessions, seen).reason));
        after(queue.into_iter().map(|item| item.session).collect()).or_else(|| {
            if !leftovers {
                return None;
            }
            // said what only the user can still settle, the oldest first; not those at work, at rest or put off
            let since = |session: &Session| session.pending.iter().flatten().map(|item| item.since).fold(f64::INFINITY, f64::min);
            let mut left: Vec<&Session> = sessions
                .iter()
                .filter(|session| {
                    session.pending.as_ref().is_some_and(|pending| !pending.is_empty())
                        && session.state == SessionState::Wait
                        && !session.resting
                        && session.trigger.is_none()
                        && session.team.is_none()
                        && !is_working(session)
                        && !self.list.is_put_off(session)
                })
                .collect();
            left.sort_by(|a, b| since(a).total_cmp(&since(b)));
            after(left)
        })
    }

    /// Goes to the next session that waits for the user, then to those with something left to finish (`leftovers`);
    /// false when no other does.
    pub fn show_next_waiting(&mut self, leftovers: bool) -> (bool, Effects) {
        let Some(next) = self.next_waiting(leftovers) else { return (false, Effects::default()) };
        let covered = self.desk.ui.sessions_covered();
        self.act(|desk| {
            if covered {
                desk.set_view(View::Focus);
            }
            desk.show(&next);
            true
        })
    }

    /// The next session waiting comes by itself, a moment after an answer (`desk.go_on_at`): not under the fingers of a
    /// user who types (`typing`), nor over a page opened meanwhile.
    pub fn go_on(&mut self, now: f64, typing: bool) -> Effects {
        let Some((room, _)) = self.desk.go_on.take_if(|(_, at)| now >= *at) else { return Effects::default() };
        let from = self.desk.focused.clone();
        let still_there = from.as_ref().is_some_and(|id| room_key(self.store.sessions(), id) == room);
        if !still_there || typing || self.desk.ui.sessions_covered() {
            return Effects::default();
        }
        let (_, mut effects) = self.show_next_waiting(false);
        // unless it is in a window of its own
        if let Some(to) = self.desk.focused.clone().filter(|to| Some(to) != from.as_ref()) {
            effects.changed(Change::WentOn(to));
        }
        effects
    }
}

/// The boxes of the floating windows, those of the sessions gone given to the ones standing in.
pub(super) fn standing_in(free: FreeLayout, replaced: &[(String, String)]) -> FreeLayout {
    replaced.iter().fold(free, |free, (gone, other)| with_box_of(&free, gone, other))
}
