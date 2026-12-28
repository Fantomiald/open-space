use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{ListSections, SessionInfo, TagRules, TeamRun};
use tokio::task::LocalSet;

use super::tag_rules::{TagRuleDeps, TagRuleRunner, uses_pull_requests};
use super::test_session;

struct Fake {
    rules: TagRules,
    list: RefCell<Vec<SessionInfo>>,
    runs: RefCell<Vec<TeamRun>>,
    sections: RefCell<ListSections>,
    tagged: RefCell<Vec<String>>,
    saving: Cell<Duration>,
    refusing: Cell<bool>,
    logged: RefCell<Vec<String>>,
    /// how many times every session or every run was copied
    copied: Cell<usize>,
}

impl TagRuleDeps for Fake {
    fn rules(&self) -> Option<TagRules> {
        Some(self.rules.clone())
    }
    fn sessions(&self) -> Vec<SessionInfo> {
        self.copied.set(self.copied.get() + 1);
        self.list.borrow().clone()
    }
    fn run(&self, run_id: &str) -> Option<TeamRun> {
        self.runs.borrow().iter().find(|each| each.id == run_id).cloned()
    }
    fn members(&self, run_id: &str) -> Vec<SessionInfo> {
        self.list.borrow().iter().filter(|each| each.team.as_ref().is_some_and(|team| team.run_id == run_id)).cloned().collect()
    }
    fn set_tags(&self, session_id: &str, tags: Vec<String>) {
        self.tagged.borrow_mut().push(format!("{session_id} {}", tags.join("|")));
        self.list.borrow_mut().iter_mut().filter(|each| each.id == session_id).for_each(|found| found.tags = Some(tags.clone()));
    }
    fn runs(&self) -> Vec<TeamRun> {
        self.copied.set(self.copied.get() + 1);
        self.runs.borrow().clone()
    }
    fn set_run_tags(&self, run_id: &str, tags: Vec<String>) {
        self.tagged.borrow_mut().push(format!("run {run_id} {}", tags.join("|")));
        self.runs.borrow_mut().iter_mut().filter(|each| each.id == run_id).for_each(|found| found.tags = Some(tags.clone()));
    }
    fn sections(&self) -> Option<ListSections> {
        Some(self.sections.borrow().clone())
    }
    fn save_sections(&self, sections: ListSections) -> LocalBoxFuture<'_, Result<(), String>> {
        Box::pin(async move {
            tokio::time::sleep(self.saving.get()).await;
            if self.refusing.replace(false) {
                return Err("disk full".to_owned());
            }
            *self.sections.borrow_mut() = sections;
            Ok(())
        })
    }
    fn relative(&self, folder: &str) -> String {
        folder.to_owned()
    }
    fn log(&self, message: &str, error: &str) {
        self.logged.borrow_mut().push(format!("{message}: {error}"));
    }
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(50)).await;
}

fn rules(rules: Value) -> TagRules {
    serde_json::from_value(rules).unwrap()
}

fn acme() -> Value {
    json!({ "id": "r", "on": true, "when": [{ "kind": "repo", "repos": ["/w"] }], "actions": [{ "kind": "add", "value": "Acme" }, { "kind": "section", "value": "Clients" }] })
}

fn session(id: &str, changes: Value) -> SessionInfo {
    let mut with = json!({ "id": id, "name": id, "repo": { "root": "/w/acme", "main": "/w/acme" } });
    for (key, value) in changes.as_object().unwrap() {
        with[key] = value.clone();
    }
    test_session(with)
}

fn runner(rules: TagRules, list: Vec<SessionInfo>, runs: Value) -> (TagRuleRunner, Rc<Fake>) {
    let fake = Rc::new(Fake {
        rules,
        list: RefCell::new(list),
        runs: RefCell::new(serde_json::from_value(runs).unwrap()),
        sections: RefCell::new(serde_json::from_value(json!({ "sections": [{ "id": "w1", "name": "Work" }], "placed": {} })).unwrap()),
        tagged: RefCell::default(),
        saving: Cell::default(),
        refusing: Cell::default(),
        logged: RefCell::default(),
        copied: Cell::default(),
    });
    (TagRuleRunner::new(fake.clone()), fake)
}

impl Fake {
    fn section(&self, name: &str) -> Option<String> {
        self.sections.borrow().sections.iter().find(|each| each.name == name).map(|each| each.id.clone())
    }
    fn placed(&self) -> Value {
        serde_json::to_value(&self.sections.borrow().placed).unwrap()
    }
}

/// tag and file the sessions, making the section, and leave what was changed by hand
#[tokio::test(start_paused = true)]
async fn tag_and_file_the_sessions() {
    LocalSet::new()
        .run_until(async {
            let list = vec![
                session("a", json!({})),
                session("b", json!({ "manual": { "tags": true, "removed": ["Acme"] } })),
                session("c", json!({ "manual": { "section": true } })),
                session("d", json!({ "repo": null })),
            ];
            let (run, fake) = runner(rules(json!({ "rules": [acme()] })), list, json!([]));
            run.all();
            settle().await;
            assert_eq!(*fake.tagged.borrow(), ["a Acme", "c Acme"]);
            let made = fake.section("Clients").expect("made");
            assert_eq!(made.len(), 8, "four bytes in hex");
            assert_eq!(fake.placed(), json!({ "a": made, "b": made }));
        })
        .await;
}

/// look again only when what the rules read changed
#[tokio::test(start_paused = true)]
async fn look_again_only_when_what_the_rules_read_changed() {
    LocalSet::new()
        .run_until(async {
            let (run, fake) = runner(rules(json!({ "rules": [acme()] })), vec![session("a", json!({}))], json!([]));
            let info = fake.sessions().remove(0);
            run.consider(&info);
            settle().await;
            fake.list.borrow_mut()[0].tags = Some(Vec::new());
            run.consider(&fake.sessions()[0]);
            settle().await;
            assert_eq!(*fake.tagged.borrow(), ["a Acme"]);
            run.consider(&SessionInfo { title: Some("New name".to_owned()), ..fake.sessions().remove(0) });
            settle().await;
            assert_eq!(*fake.tagged.borrow(), ["a Acme", "a Acme"]);
            // forgotten (closed, then opened again): looked at once more
            fake.list.borrow_mut()[0].tags = Some(Vec::new());
            run.forget("a");
            run.consider(&info);
            settle().await;
            assert_eq!(fake.tagged.borrow().len(), 3);
        })
        .await;
}

/// follow every pull request only when a rule reads them
#[test]
fn follow_pull_requests_only_when_a_rule_reads_them() {
    assert!(!uses_pull_requests(Some(&rules(json!({ "rules": [acme()] })))));
    let mut reading = acme();
    reading["when"] = json!([{ "kind": "pr", "state": "merged", "target": "any" }]);
    assert!(uses_pull_requests(Some(&rules(json!({ "rules": [reading.clone()] })))));
    reading["on"] = json!(false);
    assert!(!uses_pull_requests(Some(&rules(json!({ "rules": [reading] })))));
    assert!(!uses_pull_requests(Some(&rules(json!({ "rules": [], "status": { "on": false, "repos": [], "rows": [] } })))));
    assert!(uses_pull_requests(Some(&rules(json!({ "rules": [], "status": { "on": true, "repos": [], "rows": [] } })))));
    assert!(!uses_pull_requests(None));
}

/// tag and file a pipeline as one, from its sessions' repo and pull requests, unless moved by hand
#[tokio::test(start_paused = true)]
async fn tag_and_file_a_pipeline_as_one() {
    LocalSet::new()
        .run_until(async {
            let team = |run: &str, member: &str| json!({ "runId": run, "teamId": "t", "name": "Ticket", "member": member });
            let pr = json!({
                "forge": "github", "host": "github.com", "repo": "o/r", "number": 1, "url": "u", "title": "t", "state": "open",
                "review": "none", "checks": "none", "base": "staging", "head": "PROJ-1371", "watched": false, "checkedAt": 0,
            });
            let list = vec![
                session("lead", json!({ "team": team("r1", "lead"), "repo": null })),
                session("dev", json!({ "team": team("r1", "m1"), "pullRequests": [pr] })),
                session("other", json!({ "team": team("r2", "m1") })),
            ];
            let kept = |id: &str, name: &str, task: &str| json!({ "id": id, "teamId": "t", "teamName": name, "task": task, "at": 0, "members": [] });
            let mut by_hand = kept("r2", "Ticket", "x");
            by_hand["manual"] = json!({ "section": true });
            let mut staging = acme();
            staging["id"] = json!("s");
            staging["when"] = json!([{ "kind": "pr", "state": "open", "target": "staging" }]);
            staging["actions"] = json!([{ "kind": "section", "value": "To staging" }]);
            let (run, fake) = runner(rules(json!({ "rules": [staging, acme()] })), list, json!([kept("r1", "Ticket PROJ-1371", "PROJ-1371"), by_hand]));
            run.all();
            settle().await;
            assert_eq!(*fake.tagged.borrow(), ["run r1 Acme", "run r2 Acme"]);
            let made = fake.section("To staging").expect("made");
            assert_eq!(fake.placed(), json!({ "run:r1": made }));
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn files_one_after_the_other_and_goes_on_after_a_save_refused() {
    LocalSet::new()
        .run_until(async {
            let list = vec![session("a", json!({})), session("b", json!({})), session("c", json!({}))];
            let (run, fake) = runner(rules(json!({ "rules": [acme()] })), list, json!([]));
            // a slow disk: the next filing reads what the one before saved
            fake.saving.set(Duration::from_millis(10));
            run.all();
            settle().await;
            let made = fake.section("Clients").expect("made once");
            assert_eq!(fake.placed(), json!({ "a": made, "b": made, "c": made }));
            assert_eq!(fake.sections.borrow().sections.len(), 2);

            *fake.sections.borrow_mut() = serde_json::from_value(json!({ "sections": [], "placed": {} })).unwrap();
            fake.refusing.set(true);
            run.all();
            settle().await;
            assert_eq!(*fake.logged.borrow(), ["cannot file a session by its rules: disk full"]);
            let made = fake.section("Clients").expect("made by the next one");
            assert_eq!(fake.placed(), json!({ "b": made, "c": made }));
        })
        .await;
}

/// a pipeline's member is published at every step it takes: looking at it must cost its run, not all there is
#[tokio::test(start_paused = true)]
async fn looking_at_a_member_of_a_pipeline_copies_its_run_alone() {
    LocalSet::new()
        .run_until(async {
            let member = session("lead", json!({ "team": { "runId": "r1", "teamId": "t", "name": "Ticket", "member": "lead" } }));
            let kept = json!({ "id": "r1", "teamId": "t", "teamName": "Ticket", "task": "PROJ-1", "at": 0, "members": [] });
            let (run, fake) = runner(rules(json!({ "rules": [acme()] })), vec![member.clone()], json!([kept]));
            run.consider(&member);
            settle().await;
            run.consider(&member);
            settle().await;
            assert_eq!(*fake.tagged.borrow(), ["run r1 Acme"]);
            assert_eq!(fake.copied.get(), 0);
        })
        .await;
}
