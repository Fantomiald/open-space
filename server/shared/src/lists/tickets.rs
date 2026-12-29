//! The ticket a session works on (shared/tickets.ts): what is taken of one, and how a branch and a pull request name it.

use serde_json::Value;

use super::js;
use crate::types::Ticket;

const MAX_KEY: usize = 40;
const MAX_TITLE: usize = 300;
const MAX_URL: usize = 2000;

pub fn parse_ticket(raw: &Value) -> Option<Ticket> {
    let text = |name: &str| raw[name].as_str().map(js::trim).unwrap_or_default();
    let (key, url) = (text("key"), text("url"));
    let readable = !key.is_empty() && js::len(key) <= MAX_KEY && !key.contains(char::is_whitespace);
    let page = (url.starts_with("https://") || url.starts_with("http://")) && js::len(url) <= MAX_URL && !url.contains(char::is_whitespace);
    let title: String = text("title").chars().take(MAX_TITLE).collect();
    (readable && page).then(|| Ticket { key: key.to_owned(), title, url: url.to_owned() })
}

/// What starts the name of its branch: "PROJ-3-", or "157-" for an issue; empty when nothing of the key can be in one.
pub fn branch_start(ticket: &Ticket) -> String {
    let kept: String = ticket.key.chars().map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' }).collect();
    let kept = kept.trim_matches('-');
    if kept.is_empty() { String::new() } else { format!("{kept}-") }
}

/// The line that ends the text of its pull request in `repo_url` (the page of the repository): the forge closes an issue
/// of its own with it, another ticket is linked.
fn closing_line(ticket: &Ticket, repo_url: &str) -> String {
    let own = !repo_url.is_empty() && ticket.key.starts_with('#') && ticket.url.to_lowercase().starts_with(&format!("{}/", repo_url.to_lowercase()));
    if own { format!("Closes {}", ticket.key) } else { format!("[{}]({})", ticket.key, ticket.url) }
}

/// The text of a pull request with its ticket at the end, unless it already names it.
pub fn with_ticket(body: &str, ticket: Option<&Ticket>, repo_url: &str) -> String {
    let Some(ticket) = ticket else { return body.to_owned() };
    let line = closing_line(ticket, repo_url);
    if body.contains(&ticket.url) || body.contains(&line) {
        body.to_owned()
    } else if js::trim(body).is_empty() {
        line
    } else {
        format!("{}\n\n{line}", body.trim_end())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn ticket(key: &str, url: &str) -> Ticket {
        parse_ticket(&json!({ "key": key, "title": " Round the total ", "url": url })).unwrap()
    }

    #[test]
    fn a_ticket_has_a_key_and_the_address_of_a_page() {
        assert_eq!(ticket("PROJ-3", "https://acme.atlassian.net/browse/PROJ-3").title, "Round the total");
        for raw in [
            json!({}),
            json!("PROJ-3"),
            json!({ "key": "", "url": "https://a.b" }),
            json!({ "key": "A B", "url": "https://a.b" }),
            json!({ "key": "A", "url": "javascript:alert(1)" }),
            json!({ "key": "A".repeat(41), "url": "https://a.b" }),
        ] {
            assert_eq!(parse_ticket(&raw), None, "{raw}");
        }
    }

    #[test]
    fn a_branch_starts_with_its_key() {
        assert_eq!(branch_start(&ticket("PROJ-3", "https://a.b/PROJ-3")), "PROJ-3-");
        assert_eq!(branch_start(&ticket("#157", "https://a.b/157")), "157-");
        assert_eq!(branch_start(&ticket("é", "https://a.b/1")), "");
    }

    #[test]
    fn a_pull_request_ends_with_its_ticket_once() {
        const REPO: &str = "https://github.com/acme/web";
        let (issue, jira) = (ticket("#157", "https://github.com/Acme/web/issues/157"), ticket("PROJ-3", "https://acme.atlassian.net/browse/PROJ-3"));
        assert_eq!(with_ticket("Why\n", Some(&issue), REPO), "Why\n\nCloses #157");
        assert_eq!(with_ticket("", Some(&jira), REPO), "[PROJ-3](https://acme.atlassian.net/browse/PROJ-3)");
        assert_eq!(with_ticket("Why", Some(&issue), "https://github.com/acme/web2"), "Why\n\n[#157](https://github.com/Acme/web/issues/157)");
        let whole = with_ticket("Why", Some(&issue), REPO);
        assert_eq!(with_ticket(&whole, Some(&issue), REPO), whole);
        assert_eq!(with_ticket("Why", None, REPO), "Why");
    }
}
