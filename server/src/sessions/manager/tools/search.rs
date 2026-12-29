//! The search over every session's thread: which messages (the user's, the agents', the reports, the
//! other sessions') contain the words typed, newest first, for the page's search over all sessions.

use std::collections::HashMap;

use shared::lists::cuts::visible_events;
use shared::lists::js;
use shared::lists::search::{fold_query, matches_all, snippet_of};
use shared::types::{LoggedEvent, Num, OfficeEvent, SearchAuthor, SearchHit};

use crate::sessions::manager::SessionManager;

const MIN_QUERY: usize = 2;
const MAX_PER_SESSION: usize = 4;
const LIMIT: usize = 60;
const SNIPPET_WIDTH: usize = 140;

/// The text of an event that people wrote or read, and who it is from; None for the other events.
fn wording(event: &OfficeEvent) -> Option<(SearchAuthor, &str)> {
    match event {
        OfficeEvent::Start { text, quiet, sender, .. } => (!quiet).then_some((if sender.is_some() { SearchAuthor::Peer } else { SearchAuthor::User }, text.as_str())),
        OfficeEvent::Say { text, .. } | OfficeEvent::Report { text, .. } | OfficeEvent::End { text, .. } => Some((SearchAuthor::Agent, text)),
        OfficeEvent::Peer { text, .. } => Some((SearchAuthor::Peer, text)),
        _ => None,
    }
}

/// Every word of `query` in a message, newest first: at most 4 hits per session and `limit` in all.
pub(super) fn search_sessions(logs: impl IntoIterator<Item = (String, Vec<LoggedEvent>)>, query: &str, limit: usize) -> Vec<SearchHit> {
    if js::len(&fold_query(query)) < MIN_QUERY {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (session_id, events) in logs {
        let mut last_said = "";
        for LoggedEvent { seq, at, ev } in &events {
            let Some((who, text)) = wording(ev) else { continue };
            // a turn's end repeats what the agent just said
            let repeated = matches!(ev, OfficeEvent::End { .. }) && text == last_said;
            if matches!(ev, OfficeEvent::Say { .. }) {
                last_said = text;
            }
            if repeated || !matches_all(text, query) {
                continue;
            }
            if let Some(snippet) = snippet_of(text, query, SNIPPET_WIDTH) {
                let (start, length) = (Num(snippet.start as f64), Num(snippet.length as f64));
                hits.push(SearchHit { session_id: session_id.clone(), seq: *seq, at: *at, who, snippet: snippet.text, start, length });
            }
        }
    }
    hits.sort_by(|a, b| b.at.0.total_cmp(&a.at.0));
    let mut per_session: HashMap<String, usize> = HashMap::new();
    hits.retain(|hit| {
        let count = per_session.entry(hit.session_id.clone()).or_default();
        *count += 1;
        *count <= MAX_PER_SESSION
    });
    hits.truncate(limit);
    hits
}

impl SessionManager {
    /// The threads of every session (what is in memory) searched for `query`.
    pub fn search(&self, query: &str) -> Vec<SearchHit> {
        let logs: Vec<(String, _)> = {
            let state = self.state.borrow();
            state.sessions.iter().filter_map(|(id, _)| Some((id.to_owned(), state.logs.get(id)?.clone()))).collect()
        };
        search_sessions(logs.into_iter().map(|(id, log)| (id, visible_events(&log.in_memory()))), query, LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn event(seq: f64, at: f64, ev: Value) -> LoggedEvent {
        LoggedEvent { seq: Num(seq), at: Num(at), ev: serde_json::from_value(ev).expect("an event") }
    }

    fn say(seq: f64, at: f64, text: &str) -> LoggedEvent {
        event(seq, at, json!({ "k": "say", "who": "chef", "text": text }))
    }

    fn found(events: Vec<LoggedEvent>, query: &str) -> Vec<SearchHit> {
        search_sessions([("a".to_owned(), events)], query, 60)
    }

    /// ignores accents and case, and takes the words in any order
    #[test]
    fn ignores_accents_and_case() {
        let logs = || vec![say(1.0, 10.0, "Le café du Pack ZEN est prêt"), say(2.0, 11.0, "rien")];
        assert_eq!(found(logs(), "CAFE").len(), 1);
        assert_eq!(found(logs(), "zen pack").len(), 1);
        assert_eq!(found(logs(), "zen thé").len(), 0);
        assert!(found(logs(), " é ").is_empty(), "too short");
    }

    /// does not read an external agent's quiet report as a message of the user
    #[test]
    fn does_not_read_a_quiet_report() {
        let logs = vec![event(1.0, 1.0, json!({ "k": "start", "text": "Rapport de Codex (image): zebra", "quiet": true }))];
        assert!(found(logs, "zebra").is_empty());
    }

    /// reads starts, reports, peers and ends, without repeating a say as the end of its turn
    #[test]
    fn reads_starts_reports_peers_and_ends() {
        let events = vec![
            event(1.0, 1.0, json!({ "k": "start", "text": "fais le zebra" })),
            event(2.0, 2.0, json!({ "k": "report", "who": "x", "text": "zebra fini" })),
            event(3.0, 3.0, json!({ "k": "peer", "from": "Ana", "text": "un zebra ici" })),
            say(4.0, 4.0, "zebra voila"),
            event(5.0, 5.0, json!({ "k": "end", "ok": true, "text": "zebra voila", "ms": 1 })),
            event(6.0, 6.0, json!({ "k": "end", "ok": true, "text": "autre zebra", "ms": 1 })),
        ];
        let hits = search_sessions([("a".to_owned(), events)], "zebra", 10);
        let seen: Vec<(f64, SearchAuthor)> = hits.into_iter().map(|hit| (hit.seq.0, hit.who)).collect();
        assert_eq!(seen, [(6.0, SearchAuthor::Agent), (4.0, SearchAuthor::Agent), (3.0, SearchAuthor::Peer), (2.0, SearchAuthor::Agent)]);
    }

    /// keeps four hits a session, newest first, up to the limit
    #[test]
    fn keeps_four_hits_a_session() {
        let many = |id: &str, from: f64| (id.to_owned(), (0..6).map(|index| say(f64::from(index), from + f64::from(index), "mot clé")).collect::<Vec<_>>());
        let hits = search_sessions([many("a", 100.0), many("b", 50.0)], "mot", 60);
        assert_eq!(hits.len(), 8);
        assert_eq!(hits.iter().map(|hit| hit.session_id.as_str()).collect::<String>(), "aaaabbbb");
        assert!(hits.windows(2).all(|pair| pair[0].at.0 >= pair[1].at.0 || pair[0].session_id != pair[1].session_id));
        assert_eq!(search_sessions([many("a", 100.0), many("b", 50.0)], "mot", 5).len(), 5);
    }

    /// points the snippet at the match
    #[test]
    fn points_the_snippet_at_the_match() {
        let text = format!("{}Éléphant{}", "début ".repeat(40), " fin".repeat(40));
        let hit = found(vec![say(1.0, 1.0, &text)], "elephant").remove(0);
        assert_eq!(js::slice(&hit.snippet, hit.start.0 as usize, (hit.start.0 + hit.length.0) as usize), "Éléphant");
    }
}
