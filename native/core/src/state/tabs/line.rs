//! The tabs of the sessions and those of the pages on one line (`src/state/tab-line.ts`): a page stands where it was
//! carried, before a session, or after them all.

use std::collections::BTreeMap;

use super::{Tabs, has};

/// The sessions, in the order of their bar, with the pages among them.
pub fn tab_line(sessions: &[String], pages: &[String], before: &BTreeMap<String, String>) -> Vec<String> {
    let stands = |page: &String| before.get(page).filter(|session| sessions.contains(session));
    let mut line = vec![];
    for session in sessions {
        line.extend(pages.iter().filter(|page| stands(page) == Some(session)).cloned());
        line.push(session.clone());
    }
    line.extend(pages.iter().filter(|page| stands(page).is_none()).cloned());
    line
}

/// The line once `id` is before the tab `before` (none: last).
pub fn carried(line: &[String], id: &str, before: Option<&str>) -> Vec<String> {
    if before == Some(id) {
        return line.to_vec();
    }
    let mut next: Vec<String> = line.iter().filter(|tab| *tab != id).cloned().collect();
    let at = before.and_then(|before| next.iter().position(|tab| tab == before)).unwrap_or(next.len());
    next.insert(at, id.to_owned());
    next
}

/// The session each page of a line is before; none for those after them all.
pub fn pages_before(line: &[String], pages: &[String]) -> BTreeMap<String, String> {
    let next = |at: usize| line[at..].iter().find(|tab| !pages.contains(tab));
    line.iter().enumerate().filter(|(_, tab)| pages.contains(tab)).filter_map(|(at, page)| Some((page.clone(), next(at)?.clone()))).collect()
}

/// Where the session `id` lands when carried before `before`: it keeps to its section, whose end is where a drop past
/// every tab takes it. None: it cannot go there. `section`: that of a session, none for a page.
pub fn landing(line: &[String], id: &str, before: Option<&str>, section: impl Fn(&str) -> Option<String>) -> Option<Option<String>> {
    let (own, next) = (section(id), carried(line, id, before));
    let at = next.iter().position(|tab| tab == id)?;
    let beside = |tab: Option<&String>| tab.is_some_and(|tab| section(tab) == own);
    let sessions = |tab: &&String| section(tab).is_some();
    if beside(next[..at].iter().rfind(sessions)) || beside(next[at + 1..].iter().find(sessions)) {
        return Some(before.map(str::to_owned));
    }
    if before.is_some() {
        return None;
    }
    let last = next.iter().rposition(|tab| tab != id && section(tab) == own)?;
    Some(next.get(last + 1).filter(|tab| *tab != id).cloned())
}

impl Tabs {
    /// The pages stay where they are once the sessions they were before are gone: before what took their tab, else before
    /// the next one that is left, in the `order` of the bar.
    pub fn pages_kept(mut self, was: &Self, order: impl Fn(&[String]) -> Vec<String>) -> Self {
        let gone: Vec<(String, String)> =
            self.pages.iter().filter(|(_, session)| self.group_of(session).is_none()).map(|(page, session)| (page.clone(), session.clone())).collect();
        for (page, session) in gone {
            let heir = was.group_of(&session).and_then(|group| {
                self.heir(was, group, &session).or_else(|| {
                    let line = Some(order(group)).filter(|line| has(line, &session)).unwrap_or_else(|| group.to_vec());
                    line.into_iter().skip_while(|tab| *tab != session).find(|tab| self.group_of(tab).is_some())
                })
            });
            match heir {
                Some(heir) => self.pages.insert(page, heir),
                None => self.pages.remove(&page),
            };
        }
        self
    }

    /// The session that took the tab of `gone`, in its `group`.
    fn heir(&self, was: &Self, group: &[String], gone: &str) -> Option<String> {
        let at = group.iter().position(|id| id == gone)?;
        let same = self.groups.iter().find(|next| next.len() == group.len() && next.iter().zip(group).enumerate().all(|(index, (new, old))| index == at || new == old))?;
        same.get(at).filter(|new| was.group_of(new).is_none()).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &str) -> Vec<String> {
        words.split_whitespace().map(str::to_owned).collect()
    }

    fn before(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(page, session)| ((*page).to_owned(), (*session).to_owned())).collect()
    }

    fn in_sections(id: &str) -> Option<String> {
        match id {
            "a" | "b" => Some("one".into()),
            "c" | "d" => Some("two".into()),
            _ => None,
        }
    }

    #[test]
    fn a_page_stands_before_its_session_and_the_others_come_last() {
        let (sessions, pages) = (words("a b c"), words("P Q R"));
        let line = tab_line(&sessions, &pages, &before(&[("Q", "b"), ("R", "gone")]));
        assert_eq!(line, words("a Q b c P R"));
        assert_eq!(pages_before(&line, &pages), before(&[("Q", "b")]));
    }

    #[test]
    fn a_tab_is_carried_before_another_or_last() {
        let line = words("a b P");
        assert_eq!(carried(&line, "P", Some("a")), words("P a b"));
        assert_eq!(carried(&line, "a", None), words("b P a"));
        assert_eq!(carried(&line, "b", Some("b")), line);
    }

    #[test]
    fn a_session_lands_in_its_section_only() {
        let line = words("a b P c d Q");
        let lands = |id, before| landing(&line, id, before, in_sections);
        assert_eq!(lands("a", Some("P")), Some(Some("P".into())));
        assert_eq!(lands("a", Some("c")), Some(Some("c".into())));
        assert_eq!(lands("a", Some("d")), None);
        assert_eq!(lands("c", None), Some(None));
        assert_eq!(lands("a", None), Some(Some("P".into())), "past them all: the end of its section");
    }

    #[test]
    fn a_page_stays_in_its_place_when_its_session_goes() {
        let tabs = |groups: &str| Tabs { groups: vec![words(groups)], pages: before(&[("P", "b")]), ..Tabs::default() };
        let kept = |groups: &str| tabs(groups).pages_kept(&tabs("a b c"), <[String]>::to_vec).pages;
        assert_eq!(kept("a c"), before(&[("P", "c")]));
        assert_eq!(kept("a x c"), before(&[("P", "x")]), "another session took its tab");
        assert_eq!(kept("a"), before(&[]));
        assert_eq!(kept("b a c"), before(&[("P", "b")]));
    }
}
