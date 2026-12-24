use atrium_core::net::link::{Link, News, Outbox};
use atrium_core::protocol;
use atrium_core::words::{self, t};
use futures::channel::mpsc::unbounded;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::Pages;
use super::web::stand_in::{Claude, claude};
use crate::screens::shared::media::testing::Server;
use crate::theme::sizes;
use crate::{Atrium, Panel, frame};

const A: &str = "https://claude.ai/artifact/aaaaaaaa1111";
const B: &str = "https://claude.ai/artifact/bbbbbbbb2222";
const ME: &str = "persist:claude-me_example_com";
const WORK: &str = "persist:claude-work_example_com";

fn view(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    frame(|app, cx| Pages::of(app, "s", cx), app, cx)
}

struct Bench {
    rt: Runtime<Atrium>,
}

impl Bench {
    /// A session of the account "Main", and another account beside it.
    fn new(events: &[Value]) -> Self {
        Self::on(None, events)
    }

    fn on(link: Option<Link>, events: &[Value]) -> Self {
        claude(|claude| *claude = Claude::default());
        words::follow(Some("en"));
        let (outbox, _, _sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut spec = AppSpec::<Atrium>::without_init("Pages", (900.0, 700.0), view);
        spec.poll = Some(crate::poll);
        spec.on_key = Some(crate::key);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        let mut rt = spec.with_state(Atrium::new(outbox, news, link, None)).headless_runtime((900.0, 700.0), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt };
        let session = json!({ "id": "s", "name": "S", "title": null, "state": "wait", "account": "" });
        bench.hears(&json!({ "t": "hello", "sessions": [session], "claude": { "found": true }, "preferences": { "language": "en" } }));
        bench.hears(&json!({ "t": "accounts", "accounts": [account("", "", "me@example.com", "org-me"), account("work", "Work", "work@example.com", "org-work")] }));
        let events: Vec<Value> = events.iter().enumerate().map(|(at, ev)| json!({ "seq": at + 1, "at": 1, "ev": ev })).collect();
        bench.hears(&json!({ "t": "log", "sessionId": "s", "events": events }));
        bench
    }

    fn hears(&mut self, message: &Value) {
        let message = protocol::parse(&message.to_string()).expect("a message");
        self.rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        self.draw();
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    /// Lets `seconds` go by.
    fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 10.0) as u32 {
            self.rt.frame(0.1);
        }
        self.draw();
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.rt.find(key).unwrap_or_else(|| panic!("no {key} in {}", self.tree()));
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent { key, mods: Mods::default() });
        self.draw();
    }

    fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.rt.key(KeyEvent { key: Key::Text(letter.to_string()), mods: Mods::default() });
        }
        self.draw();
    }

    fn tree(&self) -> String {
        self.rt.accessibility_json().to_string()
    }

    fn says(&self, words: &str) -> bool {
        self.tree().contains(&words.replace('"', "\\\""))
    }

    /// How large the page of an account is; none when it is not there.
    fn page(&self, store: &str) -> Option<[f32; 2]> {
        let key = format!("web-{store}");
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(&key) && !one.exiting).map(|one| [one.rect[2], one.rect[3]])
    }

    fn seen(&self, store: &str) -> bool {
        self.page(store).is_some_and(|[width, height]| width > 100.0 && height > 100.0)
    }

    /// There, and out of sight.
    fn aside(&self, store: &str) -> bool {
        self.page(store).is_some_and(|[width, height]| width <= 1.0 && height <= 1.0)
    }

    fn kept(&self, key: &str) -> Value {
        self.rt.state.state.desk.kept(key).cloned().unwrap_or_default()
    }

    fn shown(&self) -> Option<&str> {
        self.rt.state.state.desk.ui().pages.get("s").map(String::as_str)
    }
}

fn account(id: &str, name: &str, email: &str, org: &str) -> Value {
    json!({ "id": id, "name": name, "loggedIn": true, "email": email, "orgId": org, "color": "green", "quota": null })
}

fn published(url: &str, title: &str) -> Value {
    json!({ "k": "artifact", "who": "chef", "title": title, "url": url, "stored": null })
}

fn linked(url: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": format!("See {url}") })
}

fn answers(store: &str, state: &'static str, org: &'static str, title: &'static str) {
    claude(|claude| claude.says.insert(store.to_owned(), (state, org, title)));
}

fn done() -> Vec<String> {
    claude(|claude| std::mem::take(&mut claude.done))
}

#[test]
fn a_session_without_a_page_says_so_and_takes_a_link() {
    let mut bench = Bench::new(&[]);
    let words = &t().session.pages;
    assert!(bench.says(words.empty) && bench.says(words.paste));
    bench.click("pages-s-link");
    bench.types("https://example.com/x");
    bench.key(Key::Enter);
    assert!(bench.says(words.wrong_link));
    bench.types(" ");
    assert!(!bench.says(words.wrong_link), "what is typed again is not wrong yet");
    // the link is taken out of what was pasted
    bench.types(&format!("see {A}?x=1"));
    bench.key(Key::Enter);
    assert_eq!(bench.shown(), Some(A));
    assert_eq!(bench.kept("claudeLinks:s"), json!([{ "url": A, "title": "", "copy": null }]));
    assert!(bench.says("claude.ai/…/aaaaaaaa") && bench.seen(ME));
    bench.click("pages-s-forget");
    assert_eq!(bench.kept("claudeLinks:s"), json!([]));
    assert!(bench.says(words.empty));
}

#[test]
fn the_last_page_shows_and_another_is_picked_from_the_list() {
    let mut bench = Bench::new(&[published(A, "First"), published(B, "Second")]);
    assert!(bench.says("Second") && !bench.says("First"));
    bench.click("pages-s-page-trigger");
    assert!(bench.says("First"));
    bench.click("page-1");
    assert_eq!(bench.shown(), Some(A));
    assert!(bench.says("First") && !bench.says("Second"));
}

#[test]
fn escape_leaves_the_field_and_keeps_the_page() {
    let mut bench = Bench::new(&[published(A, "First")]);
    bench.click("pages-s-paste");
    assert!(!bench.says("First"));
    bench.types("nothing");
    bench.key(Key::Escape);
    assert!(bench.says("First") && bench.kept("claudeLinks:s").is_null());
}

#[test]
fn a_page_shown_is_remembered_with_its_account_and_its_title() {
    let mut bench = Bench::new(&[linked(A)]);
    bench.wait(0.2);
    assert!(bench.seen(ME) && bench.kept("pageAccounts").is_null(), "still loading: shown as it comes, nothing to remember");
    answers(ME, "shown", "org-me", "Sales - Claude");
    bench.wait(1.0);
    assert!(bench.seen(ME) && bench.page(WORK).is_none());
    assert_eq!(bench.kept("pageAccounts"), json!({ A: "" }));
    assert_eq!(bench.kept("pageTitles"), json!({ A: "Sales" }));
    assert!(bench.says("Sales"));
}

#[test]
fn a_title_of_its_own_is_not_replaced() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "shown", "", "Another");
    bench.wait(1.0);
    assert!(bench.says("First") && bench.kept("pageTitles").is_null());
}

#[test]
fn signed_out_the_other_accounts_try_it_out_of_sight_and_the_one_that_shows_it_takes_over() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "signedOut", "", "");
    bench.wait(1.0);
    assert!(bench.seen(ME) && bench.aside(WORK));
    assert!(!bench.says((t().session.pages.signed_out)("Main").as_str()), "not before the others answered");
    answers(WORK, "shown", "org-work", "");
    bench.wait(1.0);
    assert!(bench.seen(WORK) && bench.page(ME).is_none());
    assert_eq!(bench.kept("pageAccounts"), json!({ A: "work" }));
}

#[test]
fn with_no_account_that_opens_it_the_page_says_why() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "signedOut", "", "");
    answers(WORK, "signedOut", "", "");
    bench.wait(2.0);
    let main = t().common.accounts.main;
    assert!(bench.says(&(t().session.pages.signed_out)(main)) && bench.seen(ME), "the page is there to sign in: {}", bench.tree());
    assert!(bench.page(WORK).is_none(), "those that answered are let go");
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "signedOut", "", "");
    answers(WORK, "denied", "org-work", "");
    bench.wait(2.0);
    assert!(bench.says(t().session.pages.denied));
}

#[test]
fn an_account_that_never_answers_is_given_up_out_of_sight() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "signedOut", "", "");
    bench.wait(5.0);
    assert!(bench.aside(WORK));
    bench.wait(9.0);
    assert!(bench.page(WORK).is_none() && bench.seen(ME));
}

#[test]
fn another_account_s_page_stays_hidden_until_it_is_signed_out() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "shown", "org-other", "Not mine");
    answers(WORK, "denied", "org-work", "");
    bench.wait(2.0);
    let words = &t().session.pages;
    assert!(bench.aside(ME), "{:?}", bench.page(ME));
    assert!(bench.says(&(words.other_account)(t().common.accounts.main, "me@example.com")));
    assert!(bench.kept("pageAccounts").is_null() && bench.kept("pageTitles").is_null());
    answers(ME, "signedOut", "", "");
    bench.click("pages-s-sign-out");
    assert_eq!(done(), [format!("out {ME}")]);
    bench.wait(1.0);
    assert!(bench.seen(ME) && !bench.says(words.sign_out));
}

#[test]
fn an_account_chosen_by_hand_is_kept_whatever_it_shows() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "shown", "org-me", "");
    answers(WORK, "signedOut", "", "");
    bench.wait(1.0);
    bench.click("pages-s-account-trigger");
    bench.click("page-account-work");
    bench.wait(2.0);
    assert!(bench.seen(WORK) && bench.page(ME).is_none());
    assert!(bench.says(&(t().session.pages.signed_out)("Work")));
}

#[test]
fn a_sign_in_that_ends_elsewhere_goes_back_to_the_page_once() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(WORK, "signedOut", "", "");
    answers(ME, "away", "", "");
    bench.wait(2.0);
    assert!(done().is_empty() && bench.seen(ME) && bench.page(WORK).is_none(), "while the user signs in, nothing else happens");
    answers(ME, "home", "org-me", "");
    bench.wait(3.0);
    assert_eq!(done(), [format!("back {ME}")]);
    answers(ME, "shown", "org-me", "");
    bench.wait(1.0);
    assert_eq!(bench.kept("pageAccounts"), json!({ A: "" }));
}

#[test]
fn signed_in_after_a_long_wait_the_page_is_seen() {
    let mut bench = Bench::new(&[published(A, "First")]);
    answers(ME, "signedOut", "", "");
    answers(WORK, "signedOut", "", "");
    bench.wait(60.0);
    answers(ME, "shown", "org-me", "");
    bench.wait(1.0);
    assert!(!bench.says(&(t().session.pages.signed_out)(t().common.accounts.main)));
    assert_eq!(bench.kept("pageAccounts"), json!({ A: "" }));
}

#[test]
fn a_page_that_never_says_is_shown_as_it_is() {
    let server = Server::start(&[("/attachments/copy.html", b"<p>copy</p>")]);
    let mut bench = Bench::on(Some(server.link()), &[json!({ "k": "artifact", "who": "chef", "title": "First", "url": A, "stored": "copy.html" })]);
    answers(ME, "loading", "", "");
    bench.wait(3.0);
    assert!(bench.aside(ME) && bench.rt.find("pages-s-copy").is_some(), "Atrium's copy shows while it loads");
    bench.wait(9.0);
    assert!(bench.seen(ME) && bench.rt.find("pages-s-copy").is_none());
}

#[test]
fn a_copy_that_does_not_come_hides_nothing() {
    let server = Server::start(&[]);
    let mut bench = Bench::on(Some(server.link()), &[json!({ "k": "artifact", "who": "chef", "title": "First", "url": A, "stored": "copy.html" })]);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !bench.seen(ME) {
        assert!(std::time::Instant::now() < end, "the page stays hidden");
        std::thread::sleep(std::time::Duration::from_millis(5));
        bench.draw();
    }
}

#[test]
fn without_a_web_view_it_opens_in_the_browser_once_and_can_be_tried_again() {
    let mut bench = Bench::new(&[]);
    claude(|claude| claude.broken = Some("No web view here."));
    bench.hears(&json!({ "t": "log", "sessionId": "s", "events": [{ "seq": 1, "at": 1, "ev": published(A, "First") }] }));
    bench.wait(1.0);
    assert!(bench.says("No web view here."));
    assert!(done().iter().all(|one| one == &format!("browser {A}")));
    // another tab, then back: the browser is left alone
    bench.rt.update(|app, _| app.pages.close_all());
    bench.draw();
    bench.wait(1.0);
    assert!(done().is_empty() && bench.says("No web view here."), "{}", bench.tree());
    claude(|claude| claude.broken = None);
    answers(ME, "shown", "org-me", "");
    bench.click("pages-s-reload");
    bench.wait(1.0);
    assert_eq!(done(), [format!("again {ME}"), format!("again {WORK}")]);
    assert!(bench.seen(ME) && !bench.says("No web view here."));
}

#[test]
fn the_link_opens_on_claude() {
    let mut bench = Bench::new(&[published(A, "First")]);
    bench.click("pages-s-there");
    assert_eq!(bench.rt.take_url_requests(), [A]);
}

#[test]
fn what_was_remembered_by_the_page_is_read() {
    let mut bench = Bench::new(&[linked(A)]);
    bench.rt.update(|app, tx| {
        app.act(tx, |desk| {
            desk.keep("pageAccounts", json!({ B: "work", A: "gone" }));
            desk.keep("pageTitles", json!({ B: "Kept" }));
            desk.keep("claudeLinks:s", json!([{ "url": B, "title": "", "copy": null }, { "url": "javascript:alert(1)", "title": "Bad", "copy": null }]));
            desk.show_page("s", B);
        });
    });
    bench.wait(0.5);
    assert!(bench.says("Kept") && bench.seen(WORK), "{}", bench.tree());
    bench.click("pages-s-page-trigger");
    assert!(!bench.says("Bad"));
    bench.click("page-0");
    bench.wait(0.5);
    assert!(bench.seen(ME), "the account that is gone is not asked");
}
