//! `src/state/work.ts`: the pull requests and issues of every repository that wait for the user, as last read.

use super::super::Effects;
use super::Change;
use crate::protocol::{ClientMessage, Forge, Message, Session, WorkFailure, WorkItem, WorkList};
use crate::rules::js;
use crate::rules::search::matches_all;
use crate::state::store::Store;

pub const WORK_LISTS: [WorkList; 3] = [WorkList::Review, WorkList::Mine, WorkList::Issues];

#[derive(Debug, Default)]
pub struct Work {
    items: Option<Vec<WorkItem>>,
    pub forges: Vec<Forge>,
    pub failed: Vec<WorkFailure>,
    pub reading: bool,
}

impl Work {
    /// None until they were read once.
    pub fn items(&self) -> Option<&[WorkItem]> {
        self.items.as_deref()
    }

    pub fn read(&mut self, store: &Store, effects: &mut Effects) {
        if super::send(&ClientMessage::Work, store, effects) {
            self.reading = true;
            effects.changed(Change::Work);
        }
    }

    pub(super) fn hear(&mut self, message: &Message, effects: &mut Effects) {
        if let Message::WorkItems { items, forges, failed } = message {
            *self = Self { items: Some(items.clone()), forges: forges.clone(), failed: failed.clone(), reading: false };
            effects.changed(Change::Work);
        }
    }

    /// The answer waited for will not come.
    pub(super) fn lost(&mut self) {
        self.reading = false;
    }
}

pub fn in_list<'a>(items: &'a [WorkItem], list: &WorkList) -> Vec<&'a WorkItem> {
    items.iter().filter(|item| item.lists.contains(list)).collect()
}

pub fn repos_of(items: &[&WorkItem]) -> Vec<String> {
    let mut repos: Vec<String> = items.iter().map(|item| item.repo.clone()).collect();
    repos.sort_by_key(|repo| repo.to_lowercase());
    repos.dedup();
    repos
}

pub fn matching<'a>(items: &[&'a WorkItem], query: &str, repo: Option<&str>) -> Vec<&'a WorkItem> {
    let fits = |item: &WorkItem| js::trim(query).is_empty() || matches_all(&format!("{} {} {} #{}", item.title, item.repo, item.author, item.number), query);
    items.iter().copied().filter(|item| repo.is_none_or(|repo| item.repo == repo) && fits(item)).collect()
}

/// The sessions at work on it: started for it, or that link its pull request.
pub fn sessions_on<'a>(sessions: &'a [Session], url: &str) -> Vec<&'a Session> {
    let linked = |session: &Session| session.pull_requests.iter().flatten().any(|link| link.url == url);
    sessions.iter().filter(|session| session.ticket.as_ref().is_some_and(|ticket| ticket.url == url) || linked(session)).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn item(number: u64, repo: &str, title: &str, lists: &[&str]) -> WorkItem {
        serde_json::from_value(json!({ "forge": "github", "host": "github.com", "repo": repo, "number": number, "kind": "pull", "lists": lists, "title": title,
            "url": format!("https://github.com/{repo}/pull/{number}"), "author": "lea", "state": "open", "checks": "success", "review": "none" }))
        .unwrap()
    }

    fn numbers(items: &[&WorkItem]) -> Vec<u64> {
        items.iter().map(|item| item.number).collect()
    }

    #[test]
    fn keeps_what_a_list_a_repository_and_the_words_ask_for() {
        let all = [item(1, "acme/shop", "Round the total", &["review", "mine"]), item(2, "acme/api", "Retry a payment", &["review"]), item(3, "acme/shop", "Export", &["mine"])];
        let review = in_list(&all, &WorkList::Review);
        assert_eq!(numbers(&review), [1, 2]);
        assert_eq!(repos_of(&review), ["acme/api", "acme/shop"]);
        assert_eq!(numbers(&matching(&review, "  ", None)), [1, 2]);
        assert_eq!(numbers(&matching(&review, "payment lea", None)), [2]);
        assert_eq!(numbers(&matching(&review, "#1", Some("acme/shop"))), [1]);
        assert!(matching(&review, "", Some("acme/docs")).is_empty());
    }

    #[test]
    fn finds_the_sessions_on_a_ticket_or_a_pull_request() {
        let url = "https://github.com/acme/shop/issues/3";
        let session = |id: &str, more: serde_json::Value| {
            let mut value = json!({ "id": id, "name": id, "cwd": "/w", "state": "wait" });
            value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            serde_json::from_value::<Session>(value).unwrap()
        };
        let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/shop", "number": 3, "url": url, "title": "", "state": "open", "checks": "none", "review": "none", "watched": true });
        let sessions = [session("a", json!({ "ticket": { "key": "#3", "title": "", "url": url } })), session("b", json!({ "pullRequests": [link] })), session("c", json!({}))];
        assert_eq!(sessions_on(&sessions, url).iter().map(|session| session.id.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    }
}
