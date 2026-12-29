//! The page of the pull requests and issues in a whole window, on news the test gives.

use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::protocol::{Ticket, WorkItem, WorkList};
use snowkite_core::state::desk::AddonsPage;
use snowkite_core::words::t;

use super::detail::draft_of;
use crate::Snowkite;

struct Bench {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
}

fn item(number: u64, repo: &str, title: &str, lists: &[&str], more: Value) -> Value {
    let issue = lists == ["issues"];
    let mut value = json!({ "forge": "github", "host": "github.com", "repo": repo, "number": number, "kind": if issue { "issue" } else { "pull" }, "lists": lists,
        "title": title, "url": format!("https://github.com/{repo}/pull/{number}"), "author": "lea", "state": "open", "added": 48, "removed": 12, "files": 4,
        "checks": "success", "review": "none", "conflicts": false, "comments": 3, "labels": [], "body": "The total is rounded once.", "updatedAt": 0 });
    value.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    value
}

fn three() -> Value {
    json!([
        item(214, "acme/shop", "Round the total", &["review"], json!({ "folder": "/w/shop" })),
        item(97, "acme/api", "Retry a payment", &["review"], json!({ "review": "changes_requested" })),
        item(208, "acme/shop", "The export is slow", &["issues"], json!({ "folder": "/w/shop" })),
    ])
}

impl Bench {
    fn new(width: f32) -> Self {
        let (outbox, _, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = crate::app(Snowkite::new(outbox, waiting, None, None)).headless_runtime((width, 800.0), Env::new(true, 1.0));
        rt.window_focus(true);
        let mut bench = Self { rt, sent };
        bench.says(&json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Lina", "state": "wait", "cwd": "/w/shop", "turns": 1 }], "preferences": { "language": "en" } }));
        bench.asked();
        bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(Some(AddonsPage::Work))));
        bench.draw();
        bench
    }

    /// The page open, its three items read.
    fn read(width: f32) -> Self {
        let mut bench = Self::new(width);
        bench.items(&three(), &["github"]);
        bench
    }

    fn items(&mut self, items: &Value, forges: &[&str]) {
        self.says(&json!({ "t": "workItems", "items": items, "forges": forges, "failed": [] }));
    }

    fn says(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn there(&self, key: &str) -> bool {
        self.rt.elements().iter().any(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    fn rows(&self) -> Vec<String> {
        let is_row = |key: &&str| key.starts_with("work-acme/") && !key.ends_with("-name");
        self.rt.elements().iter().filter(|one| !one.exiting).filter_map(|one| one.key.as_deref()).filter(is_row).map(|key| key["work-".len()..].to_owned()).collect()
    }

    /// How many times the forges were asked for since the last time.
    fn asked(&self) -> usize {
        self.sent.try_iter().filter(|line| serde_json::from_str::<Value>(line).unwrap()["t"] == "work").count()
    }
}

#[test]
fn it_is_read_when_the_page_opens_when_asked_and_when_the_server_is_back() {
    let mut bench = Bench::new(1440.0);
    assert_eq!(bench.asked(), 1);
    assert!(bench.there("work-empty-halo") && !bench.there("work-list"), "being read");
    bench.items(&three(), &["github"]);
    assert_eq!(bench.asked(), 0);
    bench.click("work-refresh");
    assert_eq!(bench.asked(), 1);
    bench.rt.update(|app, tx| app.hear(News::Gone, tx));
    bench.draw();
    bench.says(&json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" } }));
    assert_eq!(bench.asked(), 1);
    assert_eq!(bench.rows().len(), 2, "what was read stays");
    bench.rt.update(|app, tx| app.act(tx, |desk| desk.open_addons(None)));
    bench.draw();
    bench.says(&json!({ "t": "hello", "sessions": [], "preferences": { "language": "en" } }));
    assert_eq!(bench.asked(), 0, "never while the page is closed");
}

#[test]
fn a_list_a_word_and_a_repository_choose_the_rows() {
    let mut bench = Bench::read(1440.0);
    assert_eq!(bench.rows(), ["acme/shop#214", "acme/api#97"]);
    bench.click("work-search");
    for letter in "payment".chars() {
        bench.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::NONE });
    }
    bench.draw();
    assert_eq!(bench.rows(), ["acme/api#97"]);
    bench.rt.update(|app, _| app.work.query = Default::default());
    bench.draw();
    bench.click("work-repo-trigger");
    bench.click("work-repo-acme/shop");
    assert_eq!(bench.rows(), ["acme/shop#214"]);
    bench.rt.update(|app, _| super::change_list(app, WorkList::Issues));
    bench.draw();
    assert_eq!(bench.rows(), ["acme/shop#208"]);
    assert!(!bench.there("work-repo-trigger"), "one repository only");
}

#[test]
fn a_pull_request_or_an_issue_starts_a_session_already_written() {
    let all: Vec<WorkItem> = serde_json::from_value(three()).unwrap();
    let review = draft_of(&all[0], &WorkList::Review);
    assert_eq!(review.command, Some((t().work.ask.review)(214.0, "Round the total", &all[0].url)));
    assert_eq!((review.folder.as_deref(), review.ticket), (Some("/w/shop"), None));
    let issue = draft_of(&all[2], &WorkList::Issues);
    assert_eq!(issue.ticket, Some(Ticket { key: "#208".into(), title: "The export is slow".into(), url: all[2].url.clone() }));

    let mut bench = Bench::read(1440.0);
    bench.rt.update(|app, _| super::change_list(app, WorkList::Issues));
    bench.draw();
    bench.click("work-start");
    assert!(bench.there("launcher-ticket") && !bench.there("work"), "the launcher takes the place of the page");
}

#[test]
fn a_session_already_on_it_is_shown_in_the_place_of_the_page() {
    let mut bench = Bench::read(1440.0);
    assert!(!bench.there("work-session-a"));
    let ticket = json!({ "key": "#214", "title": "Round the total", "url": "https://github.com/acme/shop/pull/214" });
    bench.says(
        &json!({ "t": "hello", "sessions": [{ "id": "a", "name": "Lina", "state": "wait", "cwd": "/w/shop", "turns": 1, "ticket": ticket }], "preferences": { "language": "en" } }),
    );
    bench.click("work-session-a");
    assert_eq!(bench.rt.state.state.desk.ui().addons, None);
    assert_eq!(bench.rt.state.state.opened(), Some("a"));
}

#[test]
fn a_narrow_window_shows_the_list_then_what_is_picked() {
    let mut bench = Bench::read(800.0);
    assert!(bench.there("work-main") && !bench.there("work-side"));
    bench.click("work-acme/api#97");
    assert!(!bench.there("work-main") && bench.there("work-side"));
    bench.click("work-back");
    assert!(bench.there("work-main") && !bench.there("work-side"));
}

#[test]
fn without_a_forge_it_leads_to_the_settings_and_a_silent_one_is_said() {
    let mut bench = Bench::new(1440.0);
    bench.items(&json!([]), &[]);
    bench.click("work-settings");
    assert!(bench.rt.state.state.desk.ui().settings_open);

    let mut bench = Bench::new(1440.0);
    bench.says(&json!({ "t": "workItems", "items": three(), "forges": ["github"], "failed": [{ "forge": "gitlab", "host": "gitlab.com", "why": "no answer" }] }));
    assert!(bench.there("work-failed-0") && bench.rows().len() == 2, "the rest is shown");
}
