//! The pull request in the panel, on news the test gives; what it asks of the server is read as it would leave.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{A11yAuditRule, Cx, El, Env, Ime, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::git::Source;
use snowkite_core::words::t;

use crate::screens::git::panel::beside;
use crate::{Snowkite, frame};

const URL: &str = "https://github.com/acme/web/pull/7";

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    frame(|app, cx| beside(app, "a", cx), app, cx)
}

struct Bench {
    rt: Runtime<Snowkite>,
    up: Arc<AtomicBool>,
    sent: Receiver<String>,
    now: f64,
}

fn with(mut value: Value, more: Value) -> Value {
    for (key, given) in more.as_object().expect("an object") {
        value[key] = given.clone();
    }
    value
}

fn link(more: Value) -> Value {
    let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/web", "number": 7, "url": URL, "title": "Export", "state": "open",
        "checks": "none", "review": "none", "watched": false, "checkedAt": 0, "head": "export", "base": "main" });
    with(link, more)
}

fn session(more: Value) -> Value {
    with(json!({ "id": "a", "name": "Lina", "state": "wait", "cwd": "/w/web", "turns": 1, "pullRequests": [link(json!({}))] }), more)
}

fn hello(session: Value, github: bool) -> Value {
    json!({ "t": "hello", "sessions": [session], "preferences": { "language": "en", "gitSuggest": false, "forges": { "github": github, "gitea": true } } })
}

fn file(path: &str) -> Value {
    json!({ "path": path, "status": "modified", "added": 3, "removed": 1, "patch": "", "mine": true })
}

fn repo(more: Value) -> Value {
    let repo = json!({ "root": "/w/web", "name": "web", "branch": "export", "base": "main", "onBase": false, "behind": 0, "unpushed": 0, "published": true,
        "remote": { "host": "github.com", "repo": "acme/web" }, "files": [], "more": 0, "commits": [] });
    with(repo, more)
}

fn check(name: &str, state: &str, more: Value) -> Value {
    with(json!({ "name": name, "state": state, "run": "1", "url": format!("https://github.com/acme/web/runs/{name}") }), more)
}

fn thread(id: &str, more: Value) -> Value {
    let said = json!([{ "id": 1, "author": "nadia", "body": format!("**About {id}**, see here"), "at": 0 }]);
    with(json!({ "id": id, "path": "src/a.ts", "line": 3, "side": "new", "resolved": false, "trusted": true, "comments": said }), more)
}

fn detail(more: Value) -> Value {
    let detail = json!({ "url": URL, "number": 7, "repo": "acme/web", "title": "Export the invoices", "body": "As CSV.", "state": "open", "mine": true, "canWrite": true,
        "author": "alex", "viewer": "alex", "root": "/w/web", "base": "main", "head": "export", "headSha": "h1", "methods": ["squash", "merge", "rebase"],
        "checks": [], "threads": [], "reviewers": [] });
    with(detail, more)
}

fn verdict(verdict: &str, more: Value) -> Value {
    with(json!({ "verdict": verdict, "heard": 1 }), more)
}

impl Bench {
    fn new(session: Value, repo: Value, github: bool) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, waiting) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, waiting, None, None), view, (480., 1400.), Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut bench = Self { rt, up, sent, now: 1.0 };
        bench.says(hello(session, github));
        bench.says(json!({ "t": "git", "sessionId": "a", "state": { "repos": [repo] } }));
        bench.asked();
        bench
    }

    /// A session on this pull request, with what its pilot says.
    fn on(more: Value, pilot: Value) -> Self {
        let mut bench = Self::new(session(json!({})), repo(json!({})), true);
        bench.reads_pr(more, pilot);
        bench
    }

    fn reads_pr(&mut self, more: Value, pilot: Value) {
        self.says(json!({ "t": "pr", "sessionId": "a", "url": URL, "detail": detail(more), "pilot": with(json!({ "mode": "manual" }), pilot) }));
    }

    fn draw(&mut self) {
        for _ in 0..4 {
            let now = self.now;
            self.rt.update(|app, tx| {
                crate::poll(app, now, tx);
            });
            self.rt.frame(1.0 / 60.0);
            self.rt.settle_all();
        }
    }

    fn says(&mut self, message: Value) {
        let text = message.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.draw();
    }

    fn cut(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.draw();
    }

    #[track_caller]
    fn click(&mut self, key: &str) {
        self.rt.click(key);
        self.draw();
    }

    fn press(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    /// Writes over all that a field says.
    #[track_caller]
    fn write(&mut self, key: &str, words: &str) {
        self.click(key);
        self.press(Key::Text("a".into()), Mods { cmd: cfg!(target_os = "macos"), ctrl: !cfg!(target_os = "macos"), ..Mods::default() });
        if words.is_empty() {
            self.press(Key::Backspace, Mods::default());
        } else {
            self.rt.ime(Ime::Commit(words.into()));
        }
        self.draw();
    }

    fn asked(&self) -> Vec<Value> {
        self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("JSON")).collect()
    }

    fn acted(&self) -> Vec<Value> {
        self.asked().into_iter().filter(|message| message["t"] == "gitAct" || message["t"] == "prAct").collect()
    }

    /// The one action asked since the last time.
    #[track_caller]
    fn act(&self) -> Value {
        let mut acts = self.acted();
        assert_eq!(acts.len(), 1, "{acts:?}");
        acts.remove(0)
    }

    fn done(&mut self, act: &Value, outcome: Value) {
        self.says(json!({ "t": "gitDone", "id": act["id"], "outcome": outcome }));
    }

    fn tree(&self) -> Value {
        serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree")
    }

    #[track_caller]
    fn shows(&self, words: &str) {
        let tree = self.tree().to_string();
        let words = json!(words).to_string();
        assert!(tree.contains(words.trim_matches('"')), "{words} is not shown: {tree}");
    }

    #[track_caller]
    fn hides(&self, words: &str) {
        let tree = self.tree().to_string();
        assert!(!tree.contains(words), "{words:?} is shown: {tree}");
    }

    fn all(&self, role: &str) -> Vec<Value> {
        fn walk(node: &Value, role: &str, found: &mut Vec<Value>) {
            if node["role"] == role {
                found.push(node.clone());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, found));
        }
        let mut found = vec![];
        walk(&self.tree(), role, &mut found);
        found
    }

    fn names(&self, role: &str) -> Vec<String> {
        self.all(role).iter().map(|node| node["name"].as_str().unwrap_or_default().to_owned()).collect()
    }

    #[track_caller]
    fn is(&self, role: &str, name: &str, state: &str) -> bool {
        let node = self.all(role).into_iter().find(|node| node["name"] == name).unwrap_or_else(|| panic!("no {role} {name:?} among {:?}", self.names(role)));
        node["states"].as_array().is_some_and(|states| states.contains(&json!(state)))
    }

    fn toasts(&self) -> Vec<String> {
        self.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect()
    }

    fn drafted(&self, key: &str) -> Option<&str> {
        self.rt.state.state.git.drafted(key)
    }

    #[track_caller]
    fn all_named(&self) {
        let unnamed: Vec<_> = self.rt.a11y_audit().into_iter().filter(|issue| issue.rule == A11yAuditRule::UnnamedControl).collect();
        assert!(unnamed.is_empty(), "{unnamed:#?}");
    }
}

fn ready_to_open(github: bool) -> Bench {
    let commit = json!({ "sha": "c1", "subject": "Export the invoices", "author": "alex", "at": 0, "pushed": true });
    Bench::new(session(json!({ "pullRequests": [] })), repo(json!({ "commits": [commit], "reviewed": "clean" })), github)
}

const SIGNED_IN: &str = r#"{ "t": "forges", "forges": [{ "forge": "github", "cli": "gh", "version": "2.60", "accounts": [{ "user": "alex", "host": "github.com" }] }] }"#;

fn signed_in() -> Value {
    serde_json::from_str(SIGNED_IN).expect("JSON")
}

#[test]
fn github_is_turned_on_installed_and_signed_in_before_a_pull_request_is_opened() {
    let mut bench = ready_to_open(false);
    let words = &t().git.connect;
    // nothing is known of gh yet
    bench.shows(words.title);
    bench.click("pr-connect");
    let turned: Vec<Value> = bench.asked().into_iter().filter(|message| message["t"] == "preferences").collect();
    assert_eq!(turned, [json!({ "t": "preferences", "preferences": { "forges": { "github": true, "gitea": true } } })]);

    let mut bench = ready_to_open(true);
    assert!(bench.is("button", words.checking, "disabled"));
    bench.says(json!({ "t": "forges", "forges": [{ "forge": "github", "cli": "gh", "version": null, "accounts": [] }] }));
    bench.shows(words.missing);
    bench.click("pr-recheck");
    assert!(bench.asked().contains(&json!({ "t": "forges" })));
    bench.says(json!({ "t": "forges", "forges": [{ "forge": "github", "cli": "gh", "version": "2.60", "accounts": [] }] }));
    bench.shows("gh auth login");
    bench.all_named();
    bench.says(signed_in());
    bench.hides(words.title);
    bench.shows(t().git.create.go);
}

#[test]
fn a_pull_request_leaves_with_its_words_and_stays_written_when_refused() {
    let mut bench = ready_to_open(true);
    bench.says(signed_in());
    bench.write("pr-body", "As CSV.");
    bench.click("pr-draft");
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "open", "root": "/w/web", "title": "Export the invoices", "body": "As CSV.", "draft": true }));
    bench.click("git-main");
    assert!(bench.acted().is_empty(), "once");
    bench.done(&act, json!({ "ok": false, "why": "No permission on acme/web" }));
    bench.shows(t().git.create.refused);
    bench.shows("No permission on acme/web");
    assert_eq!(bench.drafted("create /w/web body"), Some("As CSV."));

    bench.click("git-main");
    bench.act();
    bench.cut();
    bench.shows(t().git.offline);
    assert_eq!(bench.drafted("create /w/web body"), Some("As CSV."));
}

#[test]
fn a_pull_request_starts_as_a_draft_when_the_settings_say_so() {
    for first in [true, false] {
        let mut bench = ready_to_open(true);
        bench.says(json!({ "t": "preferences", "preferences": { "forges": { "github": true }, "gitDraft": first } }));
        bench.says(signed_in());
        assert_eq!(bench.is("switch", t().git.create.draft, "checked"), first);
        bench.click("git-main");
        let act = bench.act();
        assert_eq!(act["action"]["draft"], first);
        // refused, then chosen otherwise for this one
        bench.done(&act, json!({ "ok": false, "why": "Not now" }));
        bench.click("pr-draft");
        bench.click("git-main");
        assert_eq!(bench.act()["action"]["draft"], !first);
    }
}

#[test]
fn its_words_are_written_on_demand_but_never_over_those_typed_meanwhile() {
    let mut bench = ready_to_open(true);
    bench.says(signed_in());
    bench.click("pr-write");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "suggest", "root": "/w/web", "files": [], "for": "pullRequest" }));
    bench.write("pr-title", "Mine");
    bench.done(&act, json!({ "ok": true, "title": "Theirs", "text": "The whole story" }));
    assert_eq!((bench.drafted("create /w/web title"), bench.drafted("create /w/web body")), (Some("Mine"), Some("The whole story")));
    bench.write("pr-title", " ");
    assert!(bench.is("button", t().git.create.go, "disabled"));
}

#[test]
fn a_forge_without_a_client_has_its_link_only() {
    let url = "https://git.example.com/acme/web/pulls/7";
    let gitea = link(json!({ "forge": "gitea", "host": "git.example.com", "url": url }));
    let mut bench = Bench::new(session(json!({ "pullRequests": [gitea] })), repo(json!({ "remote": { "host": "git.example.com", "repo": "acme/web" } })), true);
    bench.shows(t().git.pr.no_gitea);
    bench.click("pr-open-url");
    assert_eq!(bench.rt.take_url_requests(), [url]);
    assert!(!bench.asked().iter().any(|message| message["t"] == "pr"), "not read");
}

#[test]
fn an_address_that_is_not_of_the_web_does_not_open() {
    let mut bench = Bench::on(json!({ "checks": [check("tests", "pending", json!({ "url": "file:///etc/hosts" }))] }), json!({}));
    bench.click("pr-check-tests");
    assert!(bench.rt.take_url_requests().is_empty());
}

#[test]
fn it_is_being_read_then_cannot_be_and_is_asked_again() {
    let mut bench = Bench::new(session(json!({})), repo(json!({})), true);
    bench.shows(t().git.pr.reading);
    bench.says(json!({ "t": "pr", "sessionId": "a", "url": URL, "detail": null, "pilot": {}, "error": "gh: HTTP 403" }));
    bench.shows(t().git.pr.failed);
    bench.shows("gh: HTTP 403");
    bench.click("pr-again");
    assert!(bench.asked().contains(&json!({ "t": "pr", "sessionId": "a", "url": URL })));
}

#[test]
fn red_checks_run_again_or_are_fixed_then_are_green() {
    let checks = json!([
        check("tests", "failure", json!({})),
        check("e2e", "failure", json!({ "redOnBase": true })),
        check("lint", "success", json!({})),
        check("docs", "skipped", json!({}))
    ]);
    let mut bench = Bench::on(json!({ "checks": checks }), json!({}));
    let words = &t().git.pr;
    bench.shows(&(words.red_of)(2.0, 3.0));
    bench.shows(&(words.red_on_base)("main"));
    bench.shows(words.check_states.success);
    bench.shows(&(words.no_conflict)("main"));
    bench.click("pr-point-check:tests");
    assert_eq!(bench.rt.take_url_requests(), ["https://github.com/acme/web/runs/tests"]);
    bench.click("pr-rerun-tests");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "rerun", "check": "tests" }));
    bench.done(&act, json!({ "ok": true }));
    assert!(bench.is("button", words.rerunning, "disabled"), "until it is no longer red");
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "fix", "items": ["check:tests"] }));
    bench.done(&act, json!({ "ok": false, "why": "The session is busy" }));
    assert!(bench.toasts().contains(&"The session is busy".to_owned()));

    bench.reads_pr(json!({ "checks": [check("tests", "success", json!({})), check("lint", "success", json!({}))] }), json!({}));
    // all green: the merge is next, the feedback is a press away
    bench.shows(words.merge);
    bench.click("git-step-feedback");
    bench.shows(&(words.all_green)(2.0));
    assert!(!bench.names("link").contains(&"lint".to_owned()), "folded");
    bench.click(&format!("git-row-{URL} checks"));
    bench.click("pr-check-lint");
    assert_eq!(bench.rt.take_url_requests(), ["https://github.com/acme/web/runs/lint"]);
}

#[test]
fn comments_are_ticked_but_those_of_a_stranger_and_open_at_their_line() {
    let threads = json!([thread("T1", json!({})), thread("T2", json!({ "trusted": false, "path": "", "line": null })), thread("T3", json!({ "outdated": true }))]);
    let mut bench = Bench::on(json!({ "threads": threads }), json!({}));
    let words = &t().git.pr;
    let title = |id: &str| format!("About {id}");
    assert!(bench.is("check-box", &title("T1"), "checked") && !bench.is("check-box", &title("T2"), "checked"));
    for said in [words.stranger, words.general, words.outdated, "a.ts line 3"] {
        bench.shows(said);
    }
    bench.shows(&(words.fix_all)(2.0));
    bench.click("pr-triage");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "triage" }));
    bench.done(&act, json!({ "ok": true }));
    bench.click("pr-tick-T3");
    bench.click("pr-tick-T2");
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "fix", "items": ["T1", "T2"] }));
    bench.done(&act, json!({ "ok": true }));
    bench.click("pr-only-T3");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "fix", "items": ["T3"] }));

    bench.click("pr-point-T1");
    let open = bench.rt.state.state.git.opened("a").expect("a file open").clone();
    assert_eq!((open.root.as_str(), open.path.as_str(), open.line), ("/w/web", "src/a.ts", Some(3)));
    bench.shows("see here");
    bench.all_named();
}

#[test]
fn an_answer_is_sent_or_settles_and_stays_when_it_failed() {
    let mut bench = Bench::on(
        json!({ "threads": [thread("T1", json!({}))] }),
        json!({ "verdicts": { "T1": verdict("leave", json!({ "reply": "It is meant.", "reason": "A matter of taste" })) } }),
    );
    bench.click("git-step-feedback");
    bench.shows(&(t().git.pr.ready)(1.0));
    bench.click(&format!("pr-fold-leave {URL}"));
    bench.shows("A matter of taste");
    bench.click("pr-send-T1");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "reply", "thread": "T1", "text": "It is meant.", "resolve": false }));
    assert!(bench.is("button", t().git.pr.settle, "disabled"));
    bench.cut();
    assert!(bench.toasts().contains(&t().git.offline.to_owned()));
    bench.up.store(true, Ordering::SeqCst);
    bench.says(hello(session(json!({})), true));
    assert!(bench.acted().is_empty(), "nothing leaves by itself");
    bench.write("pr-reply-T1", "It is meant, see the spec.");
    bench.click("pr-settle-T1");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "reply", "thread": "T1", "text": "It is meant, see the spec.", "resolve": true }));
    bench.done(&act, json!({ "ok": true }));
    assert_eq!(bench.drafted(&format!("reply {URL} T1")), None);
}

#[test]
fn a_choice_is_the_users_and_the_fix_follows_it_once_it_is_known() {
    let ask = || json!({ "verdicts": { "T1": verdict("ask", json!({ "title": "Round up or down?", "options": ["Up", "Down"] })) } });
    let mut bench = Bench::on(json!({ "threads": [thread("T1", json!({}))] }), ask());
    bench.shows("Round up or down?");
    bench.click("pr-option-T1-1");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "choose", "item": "T1", "choice": "Down" }));
    bench.done(&act, json!({ "ok": true }));
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "fix", "items": ["T1"] }));
    bench.done(&act, json!({ "ok": true }));

    // refused: no fix, and what was typed stays
    bench.write("pr-choice-T1", "To the cent");
    bench.press(Key::Enter, Mods::default());
    let act = bench.act();
    assert_eq!(act["action"]["choice"], "To the cent");
    bench.done(&act, json!({ "ok": false, "why": "No" }));
    assert!(bench.acted().is_empty());
    assert_eq!(bench.drafted(&format!("choice {URL} T1")), Some("To the cent"));

    // chosen, it is one of those to fix and says what was chosen
    bench.reads_pr(json!({ "threads": [thread("T1", json!({}))] }), with(ask(), json!({ "choices": { "T1": "Down" } })));
    bench.shows(&(t().git.pr.chosen)("Down"));
}

#[test]
fn several_choices_are_made_in_their_place() {
    let ask = |title: &str| verdict("ask", json!({ "title": title, "options": ["Yes", "No"] }));
    let pilot = json!({ "verdicts": { "T1": ask("Keep it?"), "T2": ask("Rename it?") } });
    let mut bench = Bench::on(json!({ "threads": [thread("T1", json!({})), thread("T2", json!({}))] }), pilot);
    assert!(!bench.names("text-input").contains(&t().git.pr.choice.to_owned()));
    bench.click("pr-other-T2");
    bench.write("pr-choice-T2", "Later");
    bench.click("pr-choice-send-T2");
    assert_eq!(bench.act()["action"], json!({ "kind": "choose", "item": "T2", "choice": "Later" }));
    bench.click("pr-option-T1-0");
    assert_eq!(bench.act()["action"], json!({ "kind": "choose", "item": "T1", "choice": "Yes" }));
}

fn fix(status: &str, more: Value) -> Value {
    json!({ "fix": with(json!({ "status": status, "items": ["T1", "T2", "T3"], "from": "c0", "at": 0, "replies": { "T1": "Done.", "T2": "Renamed.", "T3": "Not now." }, "commits": ["Round to the cent"] }), more) })
}

#[test]
fn a_fix_is_read_then_leaves_with_two_answers_and_one_left_out() {
    let threads = json!([thread("T1", json!({})), thread("T2", json!({})), thread("T3", json!({}))]);
    let mut bench = Bench::on(json!({ "threads": threads }), fix("ready", json!({})));
    let words = &t().git.fix;
    let files = json!({ "t": "gitFiles", "sessionId": "a", "root": "/w/web", "range": { "kind": "since", "sha": "c0" } });
    assert!(bench.asked().contains(&files), "what it changed is asked for");
    bench.says(with(files, json!({ "files": [file("src/round.ts")] })));
    bench.shows(words.title);
    bench.shows("Round to the cent");
    bench.shows(&(words.summary)(1.0, 3.0, "alex"));
    bench.click("git-open-src/round.ts");
    assert!(matches!(bench.rt.state.state.git.opened("a").expect("a file open").source, Source::Range(_)));

    bench.write("pr-answer-T3", "");
    bench.shows(&(words.summary)(1.0, 2.0, "alex"));
    bench.write("pr-answer-T1", "Done, thanks.");
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "push", "replies": { "T1": "Done, thanks.", "T2": "Renamed." } }));
    bench.done(&act, json!({ "ok": false, "why": "Someone pushed" }));
    assert_eq!(bench.drafted(&format!("reply {URL} T1")), Some("Done, thanks."), "refused: the words stay");
    bench.click("git-main");
    let act = bench.act();
    bench.done(&act, json!({ "ok": true }));
    assert_eq!(bench.drafted(&format!("reply {URL} T1")), None);
    bench.all_named();
}

#[test]
fn a_fix_is_undone_once_confirmed_and_stopped_while_it_is_written() {
    let threads = || json!({ "threads": [thread("T1", json!({}))] });
    let mut bench = Bench::on(threads(), fix("ready", json!({ "commits": [], "replies": {} })));
    bench.shows(t().git.fix.reply_only);
    bench.click("pr-undo-fix");
    assert!(bench.acted().is_empty());
    bench.shows(t().common.sure.fix_text);
    bench.click("sure-yes");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "cancelFix" }));
    bench.done(&act, json!({ "ok": true }));

    bench.reads_pr(threads(), fix("working", json!({})));
    bench.click("pr-stop");
    assert!(bench.asked().contains(&json!({ "t": "interrupt", "sessionId": "a" })));
}

#[test]
fn a_conflict_is_settled_by_the_session() {
    let mut bench = Bench::on(json!({ "conflicts": true }), json!({}));
    let words = &t().git.pr;
    bench.shows(&(words.conflict)("main"));
    bench.shows(words.conflict_text);
    bench.shows(words.settle_conflict);
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "fix", "items": ["conflict"] }));
    // its branch is not here
    bench.reads_pr(json!({ "conflicts": true, "root": null }), json!({}));
    bench.shows(&(words.not_here)("export"));
}

#[test]
fn the_commits_of_someone_else_are_taken_in_first() {
    let mut bench = Bench::on(json!({ "moved": true }), json!({ "mode": "auto" }));
    let words = &t().git.pr;
    bench.shows(words.catch_up);
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "update", "root": "/w/web", "own": true }));
    bench.done(&act, json!({ "ok": true }));
    assert_eq!(bench.act()["action"], json!({ "kind": "mode", "mode": "auto" }), "the autopilot goes on");
    bench.click("git-main");
    let act = bench.act();
    bench.done(&act, json!({ "ok": false, "why": "Both changed a.ts", "conflict": ["src/a.ts"] }));
    bench.shows("Both changed a.ts");
    bench.shows(words.settle_conflict);
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "settle", "root": "/w/web", "files": ["src/a.ts"], "own": true }));
    bench.done(&act, json!({ "ok": true }));
    bench.hides("Both changed a.ts");
}

#[test]
fn reviews_are_said_and_asked_for() {
    let reviewers = json!([{ "login": "nadia", "state": "changes_requested" }, { "login": "sam", "state": "pending" }]);
    let mut bench = Bench::on(json!({ "reviewers": reviewers }), json!({}));
    let words = &t().git.pr;
    bench.shows(&(words.review_of)("nadia"));
    bench.shows(words.review_states.changes_requested);
    bench.shows(words.review_states.pending);
    bench.click("pr-add-reviewer");
    // it has the keyboard at once
    bench.rt.ime(Ime::Commit(" @kim ".into()));
    bench.draw();
    bench.press(Key::Enter, Mods::default());
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "askReview", "login": "kim" }));
    bench.done(&act, json!({ "ok": false, "why": "Not on the team" }));
    assert!(bench.names("text-input").contains(&words.add_reviewer.to_owned()), "the name stays");
    bench.press(Key::Escape, Mods::default());
    assert!(!bench.names("text-input").contains(&words.add_reviewer.to_owned()));
}

#[test]
fn a_draft_is_marked_ready_and_a_closed_one_reopened() {
    let mut bench = Bench::on(json!({ "state": "draft" }), json!({}));
    bench.shows(t().git.pr.mark_ready);
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "ready" }));

    let mut bench = Bench::on(json!({ "state": "closed" }), json!({}));
    bench.shows(t().git.pr.reopen);
    bench.click("git-main");
    assert_eq!(bench.act()["action"], json!({ "kind": "reopen" }));
}

#[test]
fn the_merge_asks_before_it_acts_and_says_when_it_was_refused() {
    let mut bench = Bench::on(json!({}), json!({}));
    let words = &t().git.pr;
    bench.shows(&(words.merge_note)(words.methods.squash, "main"));
    bench.write("pr-merge-title", "Export (#7)");
    bench.click("git-main");
    assert!(bench.acted().is_empty());
    bench.shows(&(words.merge_question)(7.0));
    bench.press(Key::Escape, Mods::default());
    bench.hides(&(words.merge_question)(7.0));
    assert!(bench.acted().is_empty());
    bench.click("git-main");
    bench.click("sure-yes");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "merge", "method": "squash", "headSha": "h1", "title": "Export (#7)", "body": "As CSV." }));
    bench.click("git-main");
    assert!(bench.acted().is_empty(), "once");
    bench.done(&act, json!({ "ok": false, "why": "The base is protected" }));
    assert!(bench.toasts().contains(&"The base is protected".to_owned()));
    assert_eq!(bench.drafted(&format!("merge {URL} squash title")), Some("Export (#7)"));
    // asked again before it acts
    bench.click("git-main");
    assert!(bench.acted().is_empty());
}

#[test]
fn what_is_merged_is_what_was_asked_about_whatever_came_since() {
    let mut bench = Bench::on(json!({}), json!({}));
    bench.click("git-main");
    bench.shows(&(t().git.pr.merge_question)(7.0));
    bench.reads_pr(json!({ "headSha": "h2" }), json!({ "method": "rebase" }));
    bench.click("sure-yes");
    let act = bench.act();
    assert_eq!((&act["action"]["headSha"], &act["action"]["method"]), (&json!("h1"), &json!("squash")), "the forge refuses the commit that is not the last");
}

#[test]
fn the_way_it_merges_is_chosen_among_those_allowed() {
    let mut bench = Bench::on(json!({}), json!({}));
    let words = &t().git.pr;
    bench.click("git-more-merge-a-trigger");
    assert_eq!(bench.names("menu-item-radio"), [words.methods.squash, words.methods.merge, words.methods.rebase]);
    bench.press(Key::End, Mods::default());
    bench.press(Key::Enter, Mods::default());
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "method", "method": "rebase" }));
    bench.done(&act, json!({ "ok": true }));
    bench.reads_pr(json!({}), json!({ "method": "rebase" }));
    bench.shows(words.keeps_messages);
    bench.click("git-main");
    bench.click("sure-yes");
    assert_eq!(bench.act()["action"], json!({ "kind": "merge", "method": "rebase", "headSha": "h1" }));
    // the one of the settings when the repository allows it, else its own
    bench.reads_pr(json!({ "methods": ["merge", "squash"] }), json!({}));
    bench.shows(&(words.merge_note)(words.methods.merge, "main"));
    bench.says(json!({ "t": "preferences", "preferences": { "language": "en", "gitMerge": "squash" } }));
    bench.shows(&(words.merge_note)(words.methods.squash, "main"));
    bench.reads_pr(json!({ "canWrite": false }), json!({}));
    bench.shows(words.cannot_merge);
}

#[test]
fn the_merge_names_the_other_pull_requests_of_the_session() {
    let api = link(json!({ "repo": "acme/api", "number": 9, "url": "https://github.com/acme/api/pull/9" }));
    let mut bench = Bench::new(session(json!({ "pullRequests": [api, link(json!({}))] })), repo(json!({})), true);
    bench.reads_pr(json!({}), json!({}));
    bench.shows(&(t().git.pr.also)(&["api #9".to_owned()]));
}

#[test]
fn merged_the_session_can_rest() {
    let mut bench = Bench::on(json!({ "state": "merged" }), json!({}));
    bench.shows(t().git.pr.rest);
    bench.click("git-main");
    assert!(bench.asked().contains(&json!({ "t": "rest", "sessionId": "a" })));
}

#[test]
fn someone_elses_is_read_and_reviewed() {
    let theirs = || json!({ "mine": false, "author": "nadia", "root": null, "reviewers": [{ "login": "sam", "state": "approved" }] });
    let mut bench = Bench::on(theirs(), json!({}));
    let words = &t().git.theirs;
    let files = json!({ "t": "prFiles", "sessionId": "a", "url": URL });
    assert!(bench.asked().contains(&files));
    bench.shows(&(words.by)("nadia"));
    bench.shows("As CSV.");
    bench.shows(words.approve);
    bench.click("pr-ask");
    let act = bench.act();
    assert_eq!(act["action"], json!({ "kind": "review" }));
    bench.done(&act, json!({ "ok": true }));
    bench.reads_pr(theirs(), json!({ "busy": "review" }));
    bench.shows(words.asking);
    let points = json!([{ "id": "p1", "path": "src/a.ts", "line": 4, "text": "Rounds down" }, { "id": "p2", "path": "src/b.ts", "line": null, "text": "Unused" }]);
    bench.reads_pr(theirs(), json!({ "points": points }));
    bench.says(with(files, json!({ "files": [file("src/a.ts")] })));
    bench.shows(&(words.count)(2.0, "alex"));
    bench.click("pr-tick-p2");
    bench.write("pr-note-p1", "It rounds down here");
    bench.write("pr-view", "Nearly there");
    bench.click("git-more-review-a-trigger");
    assert_eq!(bench.names("menu-item"), [words.approve, words.request]);
    bench.press(Key::End, Mods::default());
    bench.press(Key::Enter, Mods::default());
    let act = bench.act();
    let notes = json!([{ "path": "src/a.ts", "line": 4, "text": "It rounds down here" }]);
    assert_eq!(act["action"], json!({ "kind": "submitReview", "event": "REQUEST_CHANGES", "body": "Nearly there", "points": notes, "headSha": "h1" }));
    bench.click("git-main");
    assert!(bench.acted().is_empty(), "one review at a time");
    bench.done(&act, json!({ "ok": false, "why": "No network" }));
    assert_eq!(bench.drafted(&format!("review {URL}")), Some("Nearly there"));
    bench.click("git-main");
    let act = bench.act();
    assert_eq!(act["action"]["event"], "COMMENT");
    bench.done(&act, json!({ "ok": true }));
    assert!(bench.toasts().contains(&words.sent.to_owned()));
    assert_eq!(bench.drafted(&format!("review {URL}")), None);
    bench.click("pr-place-p1");
    assert_eq!(bench.rt.state.state.git.opened("a").map(|open| (open.source.clone(), open.line)), Some((Source::Pr(URL.into()), Some(4))));
    bench.all_named();
}

#[test]
fn nothing_acts_while_the_session_works() {
    let mut bench = Bench::new(session(json!({ "state": "work" })), repo(json!({})), true);
    bench.reads_pr(json!({ "threads": [thread("T1", json!({})), thread("T2", json!({}))] }), json!({}));
    assert!(bench.all("check-box").is_empty());
    bench.shows(t().git.commit.busy);
    bench.press(Key::Enter, Mods { cmd: true, ..Mods::default() });
    assert!(bench.acted().is_empty());
}

#[test]
fn news_that_comes_while_an_answer_is_typed_leaves_it_the_keyboard() {
    let mut bench = Bench::on(json!({ "threads": [thread("T1", json!({}))] }), json!({}));
    bench.click("pr-point-T1");
    bench.rt.update(|app, _| app.state.git.open_file("a", None));
    bench.draw();
    bench.click("pr-reply-T1");
    bench.rt.ime(Ime::Commit("It is".into()));
    bench.draw();
    let more = json!({ "checks": [check("tests", "failure", json!({}))], "conflicts": true, "reviewers": [{ "login": "sam", "state": "pending" }], "threads": [thread("T0", json!({})), thread("T1", json!({}))] });
    bench.reads_pr(more, json!({ "problem": "The last fix changed nothing", "verdicts": { "T0": verdict("fix", json!({})) } }));
    bench.rt.ime(Ime::Commit(" meant".into()));
    bench.draw();
    assert_eq!(bench.drafted(&format!("reply {URL} T1")), Some("It is meant"));
    bench.shows("The last fix changed nothing");
}
