//! The sessions open as tabs (`src/state/tabs.ts`): each window of the stack holds a group of them and shows one.
//! Their order never changes by itself. The server says nothing of them: the desk keeps them, moves the windows
//! (`state/desk/tabs.rs`), and remembers them under the page's key. Nothing here changes a set of tabs in place:
//! each rule gives the tabs it makes.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol::{ListSections, Session};
use crate::rules::list_sections::{Listed, placement_of};

mod line;
pub use self::line::{carried, landing, pages_before, tab_line};

/// Far more than are ever open: what closes or changes layout all at once must be found again.
const MAX_CLOSED: usize = 200;
const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;

/// What is remembered under `tabs`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tabs {
    /// the settings say tabs, not windows
    pub on: bool,
    /// one group per window, in the order the tabs were opened; exactly one tab of each is shown
    pub groups: Vec<Vec<String>>,
    /// the tabs opened by a click only, one per window at most: the next one opened takes its place
    pub previews: Vec<String>,
    /// the last ones closed, the latest first
    pub closed: Vec<String>,
    /// the tab that stayed each closed one was after, to open it again there (none: it was the first)
    pub after: BTreeMap<String, Option<String>>,
    /// the sections folded in the bar
    pub folded: Vec<String>,
    /// when each was last shown: gone to, or left
    pub visited: BTreeMap<String, f64>,
    /// the pages carried among the sessions: the tab each is before
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pages: BTreeMap<String, String>,
}

/// A window's tabs of one section of the session list; those of none first, without a name.
#[derive(Debug, Clone, PartialEq)]
pub struct TabSection {
    pub key: String,
    pub name: Option<String>,
    pub ids: Vec<String>,
}

/// How the bar groups its tabs: the sections of the list, when the settings say so.
#[derive(Debug, Clone, Copy)]
pub struct Grouping<'a> {
    pub sections: Option<&'a ListSections>,
    pub by_tag: bool,
    pub grouped: bool,
}

/// A tab to lay out in the bar: the pixels it needs at least, and when it was last shown.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitting {
    pub id: String,
    pub need: f64,
    pub visited: Option<f64>,
}

fn strings(raw: &Value) -> Vec<String> {
    raw.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn run_of<'a>(sessions: &'a [Session], id: &str) -> Option<&'a str> {
    sessions.iter().find(|session| session.id == id)?.team.as_ref().map(|team| team.run_id.as_str())
}

fn has(ids: &[String], id: &str) -> bool {
    ids.iter().any(|other| other == id)
}

impl Tabs {
    /// What was remembered, whatever it holds: a session is in one group only.
    pub fn parse(raw: &Value) -> Self {
        if !raw.is_object() {
            return Self::default();
        }
        let mut known = HashSet::new();
        let groups = raw["groups"].as_array().into_iter().flatten().map(|group| strings(group).into_iter().filter(|id| known.insert(id.clone())).collect());
        let visited = raw["visited"].as_object().into_iter().flatten().filter_map(|(id, at)| Some((id.clone(), at.as_f64()?)));
        let pages = raw["pages"].as_object().into_iter().flatten().filter_map(|(page, session)| Some((page.clone(), session.as_str()?.to_owned())));
        let after = raw["after"].as_object().into_iter().flatten().filter_map(|(id, before)| match before {
            Value::Null => Some((id.clone(), None)),
            Value::String(before) => Some((id.clone(), Some(before.clone()))),
            _ => None,
        });
        Self {
            on: raw["on"] == Value::Bool(true),
            groups: groups.collect(),
            previews: strings(&raw["previews"]),
            closed: strings(&raw["closed"]),
            after: after.collect(),
            folded: strings(&raw["folded"]),
            visited: visited.collect(),
            pages: pages.collect(),
        }
        .tidy()
    }

    /// Drops the empty groups and what is remembered of the tabs gone; a window keeps one preview at most.
    fn tidy(mut self) -> Self {
        self.groups.retain(|group| !group.is_empty());
        let here: HashSet<&String> = self.groups.iter().flatten().collect();
        self.previews = self.groups.iter().filter_map(|group| group.iter().rfind(|id| self.previews.contains(id)).cloned()).collect();
        self.closed.retain(|id| !here.contains(id));
        self.closed.truncate(MAX_CLOSED);
        self.after.retain(|id, _| self.closed.contains(id));
        self.visited.retain(|id, _| here.contains(id));
        self
    }

    /// `ids` closed now: the latest first.
    fn remember(&mut self, ids: &[String]) {
        self.closed.retain(|id| !ids.contains(id));
        self.closed.splice(0..0, ids.iter().cloned());
    }

    pub fn group_of(&self, id: &str) -> Option<&[String]> {
        self.groups.iter().find(|group| has(group, id)).map(Vec::as_slice)
    }

    fn all(&self) -> impl Iterator<Item = &String> {
        self.groups.iter().flatten()
    }

    /// The tab of a session, or of its pipeline run: a run has one tab, whichever of its agents is in it.
    pub fn tab_for(&self, sessions: &[Session], id: &str) -> String {
        if self.group_of(id).is_some() {
            return id.to_owned();
        }
        let same = run_of(sessions, id).and_then(|run| self.all().find(|other| run_of(sessions, other) == Some(run)));
        same.map_or_else(|| id.to_owned(), Clone::clone)
    }

    /// `id` opens in the window that shows `beside`, after it; it takes the place of the window's preview.
    pub fn with_tab(&self, id: &str, beside: Option<&str>, preview: bool) -> Self {
        if self.group_of(id).is_some() {
            return if preview { self.clone() } else { self.fixed(id) };
        }
        let mut next = self.clone();
        if preview {
            next.previews.push(id.to_owned());
        }
        let found = beside.and_then(|beside| self.groups.iter().enumerate().find_map(|(at, group)| Some((at, group.iter().position(|other| other == beside)?))));
        let Some((at, position)) = found else {
            next.groups.push(vec![id.to_owned()]);
            return next.tidy();
        };
        let replaced = self.groups[at].iter().position(|other| preview && self.previews.contains(other));
        match replaced {
            Some(replaced) => id.clone_into(&mut next.groups[at][replaced]),
            None => next.groups[at].insert(position + 1, id.to_owned()),
        }
        next.tidy()
    }

    /// A tab that stays: the next one opened no longer takes its place.
    pub fn fixed(&self, id: &str) -> Self {
        let mut next = self.clone();
        next.previews.retain(|other| other != id);
        next
    }

    pub fn without_tabs(&self, ids: &[impl AsRef<str>]) -> Self {
        let gone: Vec<String> = ids.iter().map(|id| id.as_ref().to_owned()).filter(|id| self.group_of(id).is_some()).collect();
        if gone.is_empty() {
            return self.clone();
        }
        let mut next = self.clone();
        for id in &gone {
            let group = self.group_of(id).unwrap_or_default();
            let before = group.iter().take_while(|other| *other != id).filter(|other| !gone.contains(other)).last();
            next.after.insert(id.clone(), before.cloned());
        }
        for group in &mut next.groups {
            group.retain(|id| !gone.contains(id));
        }
        next.remember(&gone);
        next.tidy()
    }

    /// A closed tab opens again where it was in the window that shows `beside`, when what was before it is still there.
    pub fn reopened(&self, id: &str, beside: Option<&str>) -> Self {
        let mut next = self.with_tab(id, beside, false);
        let Some(before) = self.after.get(id) else { return next };
        let Some(group) = next.groups.iter_mut().find(|group| has(group, id)) else { return next };
        if self.group_of(id).is_some() || before.as_ref().is_some_and(|before| !has(group, before)) {
            return next;
        }
        group.retain(|other| other != id);
        let at = before.as_ref().and_then(|before| group.iter().position(|other| other == before)).map_or(0, |at| at + 1);
        group.insert(at, id.to_owned());
        next
    }

    /// `next` takes the tab of `previous`, which no longer exists.
    pub fn in_tab_of(&self, previous: &str, next: &str) -> Self {
        let mut tabs = self.clone();
        for id in tabs.groups.iter_mut().flatten().chain(tabs.previews.iter_mut()).filter(|id| *id == previous) {
            next.clone_into(id);
        }
        if let Some(at) = self.visited.get(previous) {
            tabs.visited.insert(next.to_owned(), *at);
        }
        tabs.tidy()
    }

    /// The tabs once the sessions show in windows again: those with no window can still be opened again.
    pub fn set_aside(&self, windows: &[String]) -> Self {
        let left: Vec<String> = self.all().filter(|id| !windows.contains(id)).cloned().collect();
        let mut next = Self { on: false, groups: Vec::new(), previews: Vec::new(), ..self.clone() };
        next.remember(&left);
        next.tidy()
    }

    /// Forgets the sessions that no longer exist, among the closed ones too.
    pub fn keeping(&self, keeps: impl Fn(&str) -> bool) -> Self {
        if self.all().chain(&self.closed).all(|id| keeps(id)) {
            return self.clone();
        }
        let mut next = self.clone();
        for group in &mut next.groups {
            group.retain(|id| keeps(id));
        }
        next.closed.retain(|id| keeps(id));
        next.tidy()
    }

    /// Every tab in one window, `id` among them.
    pub fn gathered(&self, id: &str, beside: Option<&str>) -> Self {
        let mut all = self.with_tab(id, beside, false);
        all.groups = vec![all.groups.concat()];
        all.tidy()
    }

    /// `id` carried by hand: in the window of `into`, before the tab `before` (none: last). It is a tab the user wants,
    /// so it stays.
    pub fn moved(&self, id: &str, into: &str, before: Option<&str>) -> Self {
        if before == Some(id) {
            return self.fixed(id);
        }
        let Some(target) = self.groups.iter().position(|group| has(group, into)) else { return self.clone() };
        let mut next = self.fixed(id);
        for (at, group) in next.groups.iter_mut().enumerate() {
            group.retain(|other| other != id);
            if at != target {
                continue;
            }
            let found = before.and_then(|before| group.iter().position(|other| other == before));
            group.insert(found.unwrap_or(group.len()), id.to_owned());
        }
        next.tidy()
    }

    /// `id` in a window of its own.
    pub fn apart(&self, id: &str) -> Self {
        let mut next = self.fixed(id);
        for group in &mut next.groups {
            group.retain(|other| other != id);
        }
        next.groups.push(vec![id.to_owned()]);
        next.tidy()
    }

    /// The groups once the windows changed, `before` and `shown` being the sessions they showed and show. A session that
    /// took the place of another in its window takes its tab; one shown in a window of its own leaves its group; the
    /// tabs of a window that closed join the window before it. With no window left, the tabs of those that closed
    /// close, but those that wait (`waits`: their machine is not back yet).
    pub fn settled(&self, before: &[String], shown: &[String], waits: impl Fn(&str) -> bool) -> Self {
        if shown.is_empty() {
            let gone: Vec<String> = self.groups.iter().filter(|group| group.iter().any(|id| before.contains(id))).flatten().filter(|id| !waits(id)).cloned().collect();
            if gone.is_empty() {
                return self.clone();
            }
            let mut next = self.clone();
            for group in &mut next.groups {
                group.retain(|id| !gone.contains(id));
            }
            next.remember(&gone);
            return next.tidy();
        }
        let mut next = self.clone();
        let shows = |group: &[String]| group.iter().any(|id| shown.contains(id));
        for id in shown {
            if next.groups.iter().any(|group| group.contains(id)) {
                continue;
            }
            let orphan = next.groups.iter_mut().find(|group| !shows(group) && group.iter().any(|other| before.contains(other)));
            let Some(left) = orphan.and_then(|group| group.iter_mut().find(|other| before.contains(other))) else {
                next.groups.push(vec![id.clone()]);
                continue;
            };
            for preview in next.previews.iter_mut().filter(|preview| *preview == left) {
                preview.clone_from(id);
            }
            left.clone_from(id);
        }
        // the groups added on the way are looked at too: they hold one session, and are left as they are
        for at in 0..next.groups.len() {
            let here: Vec<String> = next.groups[at].iter().filter(|id| shown.contains(id)).cloned().collect();
            if here.len() < 2 {
                continue;
            }
            let keeper = here.iter().find(|id| before.contains(id)).unwrap_or(&here[0]);
            for id in here.iter().filter(|id| *id != keeper) {
                next.groups[at].retain(|other| other != id);
                next.groups.push(vec![id.clone()]);
            }
        }
        let mut kept: Vec<Vec<String>> = Vec::new();
        let mut early: Vec<String> = Vec::new();
        for group in std::mem::take(&mut next.groups) {
            if shows(&group) {
                kept.push(group);
            } else {
                kept.last_mut().unwrap_or(&mut early).extend(group);
            }
        }
        if let Some(first) = kept.first_mut() {
            first.extend(early);
        }
        next.groups = kept;
        next.tidy()
    }

    /// A pipeline run has one tab, that of its agent shown: the others another way of showing it left go.
    pub fn one_per_run(&self, sessions: &[Session], shown: &[String]) -> Self {
        let all: Vec<&String> = self.all().collect();
        let runs: Vec<Option<&str>> = all.iter().map(|id| run_of(sessions, id)).collect();
        let extra: Vec<&String> = (0..all.len())
            .filter(|at| {
                let Some(run) = runs[*at] else { return false };
                if shown.contains(all[*at]) {
                    return false;
                }
                let mut same = (0..all.len()).filter(|other| runs[*other] == Some(run));
                same.clone().any(|other| shown.contains(all[other])) || same.next().is_some_and(|first| first < *at)
            })
            .map(|at| all[at])
            .collect();
        if extra.is_empty() {
            return self.clone();
        }
        let mut next = self.clone();
        for group in &mut next.groups {
            group.retain(|id| !extra.contains(&id));
        }
        next.tidy()
    }

    /// For each session shown that is gone, the other tab of its window that takes its place.
    pub fn stand_ins(&self, shown: &[String], known: impl Fn(&str) -> bool) -> Vec<(String, String)> {
        let gone = shown.iter().filter(|id| !known(id));
        let other = |id: &String| self.group_of(id)?.iter().find(|each| known(each) && !shown.contains(each)).cloned();
        gone.filter_map(|id| Some((id.clone(), other(id)?))).collect()
    }

    /// Shown last, even within the millisecond of another.
    pub fn visited_now(&self, id: &str, now: f64) -> Self {
        let mut next = self.clone();
        let at = self.visited.values().fold(now, |latest, at| latest.max(at + 1.0));
        next.visited.insert(id.to_owned(), at);
        next
    }

    /// The tabs `ids` were shown until now.
    pub fn left_now(&self, ids: &[String], now: f64) -> Self {
        ids.iter().filter(|id| self.group_of(id).is_some()).fold(self.clone(), |next, id| next.visited_now(id, now))
    }

    /// The tabs not shown that were shown last.
    pub fn recent(&self, shown: &[String], count: usize) -> Vec<String> {
        let mut found: Vec<String> = self.all().filter(|id| !shown.contains(id)).cloned().collect();
        let at = |id: &String| self.visited.get(id).copied().unwrap_or(0.0);
        found.sort_by(|a, b| at(b).total_cmp(&at(a)));
        found.truncate(count);
        found
    }

    /// The tabs nobody opened for `days` days, among those `calm` says have nothing to say. One never dated is left
    /// alone.
    pub fn quiet(&self, shown: &[String], days: u64, now: f64, calm: impl Fn(&str) -> bool) -> Vec<String> {
        if days == 0 {
            return Vec::new();
        }
        let old = |id: &str| self.visited.get(id).is_some_and(|at| now - at > days as f64 * DAY_MS);
        self.all().filter(|id| !shown.contains(id) && old(id) && calm(id)).cloned().collect()
    }
}

/// The tab shown once `id` closes: the one after it as they are laid out in the bar, else the one before.
pub fn neighbour(order: &[String], id: &str) -> Option<String> {
    let at = order.iter().position(|other| other == id);
    let after = order.get(at.map_or(0, |at| at + 1));
    after.or_else(|| order.get(at?.checked_sub(1)?)).cloned()
}

/// A window's tabs by section of the session list, in the list's order: those in no section first, without a name.
/// `tags_of_run`: what a pipeline run is tagged, which is what places its tab.
pub fn tab_sections<'a>(ids: &[String], sessions: &[Session], grouping: Grouping, tags_of_run: impl Fn(&str) -> Option<&'a Vec<String>>) -> Vec<TabSection> {
    let known: Vec<(&String, &Session)> = ids.iter().filter_map(|id| Some((id, sessions.iter().find(|session| session.id == *id)?))).collect();
    let none = ListSections::default();
    let sections = grouping.sections.unwrap_or(&none);
    let listed: &[_] = if grouping.grouped { &sections.sections } else { &[] };
    let section_of = |session: &Session| {
        if !grouping.grouped {
            return String::new();
        }
        let run_id = session.team.as_ref().map(|team| team.run_id.as_str());
        let tags = run_id.and_then(&tags_of_run).or(session.tags.as_ref()).map_or(&[][..], Vec::as_slice);
        let placed = placement_of(sections, Listed { id: &session.id, run_id, tags }, grouping.by_tag);
        placed.filter(|placed| listed.iter().any(|section| section.id == *placed)).unwrap_or_default().to_owned()
    };
    let placed: Vec<(&String, String)> = known.into_iter().map(|(id, session)| (id, section_of(session))).collect();
    let all = std::iter::once((String::new(), None)).chain(listed.iter().map(|section| (section.id.clone(), Some(section.name.clone()))));
    let found = all.map(|(key, name)| {
        let ids = placed.iter().filter(|(_, section)| *section == key).map(|(id, _)| (*id).clone()).collect();
        TabSection { key, name, ids }
    });
    found.filter(|section| !section.ids.is_empty()).collect()
}

/// The tabs that fit in `room` pixels, each needing `need` at least: the one shown always does, then those shown last
/// (`visited`), the bar keeping their order; `more` is what the button that lists the others takes. In the bar's order.
pub fn fitting_tabs(tabs: &[Fitting], shown: Option<&str>, room: f64, more: f64) -> Vec<String> {
    if tabs.iter().map(|tab| tab.need).sum::<f64>() <= room {
        return tabs.iter().map(|tab| tab.id.clone()).collect();
    }
    let own = tabs.iter().find(|tab| Some(tab.id.as_str()) == shown);
    let mut left = room - more - own.map_or(0.0, |tab| tab.need);
    let mut fit: HashSet<&str> = own.iter().map(|tab| tab.id.as_str()).collect();
    let mut latest: Vec<&Fitting> = tabs.iter().filter(|tab| Some(tab.id.as_str()) != shown).collect();
    latest.sort_by(|a, b| b.visited.unwrap_or(0.0).total_cmp(&a.visited.unwrap_or(0.0)));
    for tab in latest {
        if tab.need > left {
            break;
        }
        left -= tab.need;
        fit.insert(&tab.id);
    }
    tabs.iter().filter(|tab| fit.contains(tab.id.as_str())).map(|tab| tab.id.clone()).collect()
}

#[cfg(test)]
mod tests;
