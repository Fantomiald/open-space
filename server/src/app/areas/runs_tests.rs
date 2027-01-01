use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use serde_json::{Value, json};
use shared::automation::triggers::default_trigger;
use shared::types::{Num, PermissionMode, Secret, SessionInfo, SessionState, Trigger, TriggerInput, TriggerKind, TriggerRunOutcome, TriggerRunSource};
use tokio::task::LocalSet;
use tokio::time::{sleep, timeout};

use super::Area;
use super::automation::no_tune;
use super::devices::tests::fake_claude;
use crate::app::App;
use crate::app::tests::{app_from, page};
use crate::base::environment::Environment;
use crate::claude::process::ClaudeBinary;
use crate::mcp::server::Caller;
#[cfg(unix)]
use crate::mods::ModKind;
use crate::web::security::Principal;

async fn on_an_app<F: Future<Output = ()>>(max_live: &str, test: impl FnOnce(Rc<App>, PathBuf) -> F) {
    on_a_computer(max_live, true, test).await;
}

async fn on_a_computer<F: Future<Output = ()>>(max_live: &str, claude: bool, test: impl FnOnce(Rc<App>, PathBuf) -> F) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let (data, work) = (root.join("data"), root.join("work"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut env = Environment::from([
        ("OFFICE_DIR".to_owned(), data.to_string_lossy().into_owned()),
        ("OFFICE_MAX_LIVE".to_owned(), max_live.to_owned()),
        ("PATH".to_owned(), std::env::var("PATH").unwrap()),
        // the kit of the mods, without the page built
        ("OFFICE_DIST".to_owned(), concat!(env!("CARGO_MANIFEST_DIR"), "/../public").to_owned()),
    ]);
    env.extend(std::env::var("SystemRoot").map(|root| ("SystemRoot".to_owned(), root)));
    let app = app_from(&data, env, None, Vec::new());
    app.hub.settings.borrow_mut().preferences.roots = vec![work.to_string_lossy().into_owned()];
    app.hub.apply_settings();
    LocalSet::new()
        .run_until(async {
            if claude {
                app.hub.set_claude(ClaudeBinary { path: fake_claude(&root), version: "2.1.337".to_owned() });
            }
            app.sessions.manager.init().await.unwrap();
            app.automation.start().await.unwrap();
            app.automation.loaded().await;
            app.mcp.start().await.unwrap();
            test(app.clone(), work).await;
            app.sessions.manager.shutdown().await;
        })
        .await;
}

fn hook(work: &Path, name: &str, prompt: &str) -> TriggerInput {
    let cwd = work.to_string_lossy().into_owned();
    TriggerInput { name: name.to_owned(), cwd, prompt: prompt.to_owned(), kind: TriggerKind::Webhook, permission_mode: PermissionMode::Auto, ..default_trigger() }
}

fn saved(app: &App, input: TriggerInput) -> Trigger {
    app.automation.triggers().save(None, input, None).unwrap().unwrap()
}

async fn call(app: &Rc<App>, session: &str, name: &str, args: Value) -> (bool, String) {
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } });
    let reply = app.mcp.server.handle(&Caller::Session(session.to_owned()), &body.to_string()).await;
    let result = reply.json.unwrap()["result"].clone();
    (result["isError"] != true, result.to_string())
}

fn named(app: &App, name: &str) -> SessionInfo {
    app.sessions.manager.list().into_iter().find(|each| each.name == name).unwrap_or_else(|| panic!("no session {name}"))
}

fn state(app: &App, id: &str) -> SessionState {
    app.sessions.manager.state_of(id).expect("the session")
}

async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("never came: {what}");
}

#[tokio::test]
async fn a_child_of_a_run_is_held_like_the_run() {
    on_an_app("12", |app, work| async move {
        let cwd = work.to_string_lossy().into_owned();
        let users = saved(&app, hook(&work, "The user's own", "Tidy."));
        let trigger = saved(&app, hook(&work, "Mail", "keep writing"));
        let run = app.automation.triggers().fire(&trigger.id, TriggerRunSource::Webhook, Some("a body".to_owned()), no_tune(), Vec::new()).await;
        let run = run.session_id.expect("a run");
        assert!(call(&app, &run, "create_session", json!({ "cwd": cwd, "prompt": "keep writing", "name": "Child" })).await.0);
        let child = named(&app, "Child").id;
        assert!(call(&app, &child, "create_session", json!({ "cwd": cwd, "prompt": "keep writing", "name": "Grandchild" })).await.0);
        let grandchild = named(&app, "Grandchild").id;
        let team = json!({ "name": "P", "cwd": cwd, "lead": { "name": "Nora" }, "members": [{ "name": "Ada", "prompt": "Go" }] });
        let night = json!({ "name": "Every minute", "prompt": "Go", "kind": "cron", "cron": "* * * * *" });
        let mut passed = Vec::new();
        for (who, id) in [("run", &run), ("child", &child), ("grandchild", &grandchild)] {
            for (tool, args) in [
                ("create_trigger", night.clone()),
                ("update_trigger", json!({ "id": users.id, "enabled": false })),
                ("run_trigger", json!({ "id": users.id })),
                ("create_pipeline", team.clone()),
                ("update_settings", json!({ "settings": { "automataPaused": false } })),
                ("delete_trigger", json!({ "id": users.id })),
            ] {
                if call(&app, id, tool, args).await.0 {
                    passed.push(format!("{who} {tool}"));
                }
            }
        }
        assert!(passed.is_empty(), "let through: {passed:?}");
    })
    .await;
}

#[tokio::test]
async fn a_webhook_is_answered_while_no_place_is_free() {
    on_an_app("3", |app, work| async move {
        let trigger = saved(&app, hook(&work, "Hook", "keep writing"));
        let web = app.automation.web().unwrap();
        let post = || web.run(trigger.id.clone(), Secret::from(trigger.token.expose().to_owned()), "{\"order\":1}".to_owned(), None);
        assert!(timeout(Duration::from_secs(10), post()).await.is_ok(), "the first has a place");
        assert!(timeout(Duration::from_secs(5), post()).await.is_ok(), "the second is answered while it waits");
        let outcomes = || app.automation.triggers().recent_runs().iter().map(|run| run.outcome.clone()).collect::<Vec<_>>();
        assert_eq!(outcomes(), [TriggerRunOutcome::Seat, TriggerRunOutcome::Started]);
        let first = app.sessions.manager.list().into_iter().find(|each| each.trigger.is_some()).unwrap().id;
        app.sessions.manager.close(&first).await.unwrap();
        until("the call started", || outcomes().first() == Some(&TriggerRunOutcome::Started)).await;
    })
    .await;
}

#[tokio::test]
async fn a_pipeline_launched_by_a_run_counts_in_its_cap_and_stops_with_it() {
    on_an_app("12", |app, work| async move {
        let cwd = work.to_string_lossy().into_owned();
        let team = json!({ "name": "Pair", "note": "", "cwd": cwd, "permissionMode": "auto", "lead": { "name": "Nora", "prompt": "", "model": "", "effort": "" },
            "members": [{ "id": "m1", "name": "Ada", "job": "", "command": "", "prompt": "keep writing", "model": "", "effort": "", "after": [] }] });
        let team = app.automation.teams().save(None, &team).await.expect("saved");
        let mut input = hook(&work, "Mail", "keep writing");
        input.max_cost = Num(5.0);
        let trigger = saved(&app, input);
        let run = app.automation.triggers().fire(&trigger.id, TriggerRunSource::Webhook, None, no_tune(), Vec::new()).await.session_id.expect("a run");
        let (launched, said) = call(&app, &run, "launch_pipeline", json!({ "id": team.id, "task": "Go" })).await;
        assert!(launched, "{said}");
        let lead = named(&app, "Nora").id;
        let manager = &app.sessions.manager;
        assert_eq!(manager.run_of(&lead).as_deref(), Some(run.as_str()));
        assert!(call(&app, &lead, "create_session", json!({ "cwd": cwd, "prompt": "keep writing", "name": "Helper" })).await.0);
        let helper = named(&app, "Helper").id;
        manager.session(&lead).unwrap().on_spend(3.0, "", false);
        assert_ne!(state(&app, &run), SessionState::Closed);
        manager.session(&helper).unwrap().on_spend(3.0, "", false);
        until("all of it closed", || [&run, &lead, &helper].iter().all(|id| state(&app, id) == SessionState::Closed)).await;
        assert!(app.automation.teams().all_runs().iter().all(|run| run.borrow().ended == Some(true)));
        assert!(!call(&app, &run, "create_session", json!({ "cwd": cwd, "prompt": "more" })).await.0, "nothing more starts");
    })
    .await;
}

#[tokio::test]
async fn a_delivery_sent_again_is_the_same_run() {
    on_an_app("12", |app, work| async move {
        let trigger = saved(&app, hook(&work, "Hook", "keep writing"));
        let web = app.automation.web().unwrap();
        let post = |delivery: Option<&str>| web.run(trigger.id.clone(), Secret::from(trigger.token.expose().to_owned()), "{}".to_owned(), delivery.map(str::to_owned));
        let _ = tokio::join!(post(Some("d-1")), post(Some("d-1")));
        drop(post(Some("d-1")).await);
        let runs = || app.sessions.manager.list().iter().filter(|each| each.trigger.is_some()).count();
        assert_eq!(runs(), 1, "one delivery, one run");
        for (delivery, count) in [(Some("d-2"), 2), (None, 3), (None, 4)] {
            drop(post(delivery).await);
            assert_eq!(app.automation.triggers().recent_runs().len(), count, "{delivery:?}");
        }
    })
    .await;
}

async fn launched_pipeline(app: &Rc<App>, work: &Path) -> (String, String) {
    let cwd = work.to_string_lossy().into_owned();
    let member =
        |id: &str, name: &str, after: &[&str]| json!({ "id": id, "name": name, "job": "", "command": "", "prompt": "keep writing", "model": "", "effort": "", "after": after });
    let team = json!({ "name": "Pair", "note": "", "cwd": cwd, "permissionMode": "auto", "lead": { "name": "Nora", "prompt": "", "model": "", "effort": "" },
        "members": [member("m1", "Ada", &[]), member("m2", "Bea", &["m1"])] });
    let team = app.automation.teams().save(None, &team).await.expect("saved");
    let mut input = hook(work, "Mail", "keep writing");
    input.max_cost = Num(5.0);
    let trigger = saved(app, input);
    let run = app.automation.triggers().fire(&trigger.id, TriggerRunSource::Webhook, None, no_tune(), Vec::new()).await.session_id.expect("a run");
    let (launched, said) = call(app, &run, "launch_pipeline", json!({ "id": team.id, "task": "Go" })).await;
    assert!(launched, "{said}");
    let pipeline = app.automation.teams().all_runs()[0].borrow().id.clone();
    (run, pipeline)
}

fn is_there(app: &App, name: &str) -> bool {
    app.sessions.manager.list().iter().any(|each| each.name == name)
}

#[tokio::test]
async fn a_pipeline_keeps_the_cap_of_its_run_once_that_session_is_gone() {
    on_an_app("12", |app, work| async move {
        let (run, pipeline) = launched_pipeline(&app, &work).await;
        let manager = &app.sessions.manager;
        manager.forget(&run, None).await.unwrap();
        app.automation.teams().start_now(&pipeline, "m2").await;
        let late = named(&app, "Bea").id;
        assert_eq!(manager.run_of(&late).as_deref(), Some(run.as_str()));
        manager.session(&late).unwrap().on_spend(6.0, "", false);
        until("the pipeline ended", || app.automation.teams().all_runs()[0].borrow().ended == Some(true)).await;
        until("its agents closed", || ["Nora", "Ada", "Bea"].iter().all(|name| named(&app, name).state == SessionState::Closed)).await;
    })
    .await;
}

#[tokio::test]
async fn a_pipeline_past_its_runs_cap_starts_nobody() {
    on_an_app("12", |app, work| async move {
        let (run, pipeline) = launched_pipeline(&app, &work).await;
        app.sessions.manager.spent_in_run(&run, 6.0);
        app.automation.teams().start_now(&pipeline, "m2").await;
        assert!(!is_there(&app, "Bea"), "no agent starts outside the cap");
    })
    .await;
}

#[tokio::test]
async fn a_pipeline_the_user_reopens_past_its_runs_cap_goes_on() {
    on_an_app("12", |app, work| async move {
        let (run, pipeline) = launched_pipeline(&app, &work).await;
        app.sessions.manager.spent_in_run(&run, 6.0);
        app.automation.teams().end(&pipeline);
        app.automation.reopen_for_user(&pipeline).await.unwrap();
        app.automation.teams().start_now(&pipeline, "m2").await;
        assert!(is_there(&app, "Bea"), "the user's own word lifts it");
    })
    .await;
}

#[tokio::test]
async fn an_agent_of_an_ended_run_rests_again_after_the_news_woke_it() {
    on_an_app("12", |app, work| async move {
        let (_, pipeline) = launched_pipeline(&app, &work).await;
        let manager = &app.sessions.manager;
        let ada = named(&app, "Ada").id;
        // released before its run closed: it waits, and its pull request is still followed
        until("at work", || state(&app, &ada) == SessionState::Work).await;
        manager.interrupt(&ada).unwrap();
        until("the turn cut", || state(&app, &ada) == SessionState::Wait).await;
        manager.release(&ada);
        until("its process gone", || manager.sleeps(&ada)).await;
        app.automation.rest_team_sessions(std::slice::from_ref(&ada)).await;
        app.automation.wake(&ada, "while the run is open").unwrap();
        until("woken", || named(&app, "Ada").resting.is_none()).await;
        assert!(!named(&app, "Ada").rest_when_done, "its run goes on: left to it");
        until("its turn done", || state(&app, &ada) == SessionState::Wait).await;
        manager.release(&ada);
        until("its process gone again", || manager.sleeps(&ada)).await;
        app.automation.teams().end(&pipeline);
        app.automation.rest_team_sessions(std::slice::from_ref(&ada)).await;
        let link = json!({ "forge": "github", "host": "github.com", "repo": "acme/app", "number": 7, "url": "https://github.com/acme/app/pull/7",
            "title": "Add a button", "state": "open", "checks": "failed", "review": "pending", "watched": true, "checkedAt": 1 });
        manager.set_pull_requests(&ada, vec![serde_json::from_value(link).expect("a pull request")]);
        let rests_again = async |news: &str| {
            app.automation.wake(&ada, news).unwrap();
            until("woken", || named(&app, "Ada").resting.is_none()).await;
            until("at rest again", || named(&app, "Ada").resting == Some(true) && manager.sleeps(&ada)).await;
            assert_eq!(state(&app, &ada), SessionState::Wait, "not closed: its pull request is still read");
        };
        rests_again("checks failed").await;
        rests_again("changes asked").await;
        // a run the app no longer knows
        app.automation.teams().forget(&pipeline);
        rests_again("checks failed again").await;
        // the user writes to it from the page: it stays
        app.automation.wake(&ada, "checks failed once more").unwrap();
        until("woken", || named(&app, "Ada").resting.is_none()).await;
        manager.take_over(&ada);
        until("its turn done", || state(&app, &ada) == SessionState::Wait).await;
        sleep(Duration::from_secs(6)).await;
        assert_eq!(named(&app, "Ada").resting, None, "the user follows it now");
    })
    .await;
}

/// What the page's field does: an agent in a session out of the list makes the automation, without asking for the tool.
#[tokio::test]
async fn an_automation_described_is_made_by_a_hidden_session() {
    on_an_app("12", |app, work| async move {
        let cwd = work.to_string_lossy().into_owned();
        let (page, _screen) = page(&app, Principal::Master, false).await;
        app.hear(&page, json!({ "t": "create", "options": { "cwd": cwd, "text": "keep writing", "trust": "folder", "background": "automation" } }).to_string());
        let hidden = || app.sessions.manager.list().into_iter().find(|each| each.hidden);
        until("its session", || hidden().is_some()).await;
        let session = hidden().unwrap();
        let tools = session.allowed_tools.unwrap_or_default();
        assert!(tools.contains(&"mcp__open-space__create_trigger".to_owned()) && !tools.iter().any(|tool| tool.contains("pipeline") && !tool.contains("list")), "{tools:?}");
        let made = call(&app, &session.id, "create_trigger", json!({ "name": "PR review", "prompt": "Read it.", "kind": "webhook" })).await;
        assert!(made.0, "{}", made.1);
        let all = app.automation.triggers().list();
        assert_eq!(all.iter().map(|each| (each.input.name.as_str(), each.input.cwd.as_str())).collect::<Vec<_>>(), [("PR review", cwd.as_str())]);
    })
    .await;
}

/// What is made without naming an agent, Codex being the user's own: nothing of it goes through Claude, here or not.
#[cfg(unix)]
#[tokio::test]
async fn what_names_no_agent_works_on_the_users_own() {
    use std::os::unix::fs::PermissionsExt;
    for claude in [true, false] {
        on_a_computer("12", claude, |app, work| async move {
            let silent = work.parent().unwrap().join("codex");
            std::fs::write(&silent, "#!/bin/sh\nexec cat >/dev/null\n").unwrap();
            std::fs::set_permissions(&silent, std::fs::Permissions::from_mode(0o755)).unwrap();
            app.accounts.put_agent("codex", &silent.to_string_lossy());
            if claude {
                app.hub.settings.borrow_mut().preferences.default_provider = Some("codex".to_owned());
            }
            let cwd = work.to_string_lossy().into_owned();
            let on = |name: &str| named(&app, name).provider.unwrap_or_else(|| "claude".to_owned());

            let (page, _screen) = page(&app, Principal::Master, false).await;
            let dashboard = json!({ "cwd": cwd, "text": "My numbers", "name": "Dash", "trust": "folder", "background": "dashboard" });
            app.hear(&page, json!({ "t": "create", "options": dashboard }).to_string());
            until("its session", || app.sessions.manager.list().iter().any(|each| each.hidden)).await;
            assert_eq!(on("Dash"), "codex");

            app.mods.start().await.unwrap();
            app.hub.settings.borrow_mut().preferences.roots = vec![work.parent().unwrap().to_string_lossy().into_owned()];
            app.hub.apply_settings();
            let (_, session) = app.mods.make_mod("My costs", ModKind::Window, true, None).await.unwrap();
            assert_eq!(app.sessions.manager.list().into_iter().find(|each| each.id == session).unwrap().provider.as_deref(), Some("codex"));

            let asked = json!({ "name": "Night", "prompt": "Tidy.", "kind": "webhook", "cwd": cwd });
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "create_trigger", "arguments": asked } });
            app.mcp.server.handle(&Caller::External, &body.to_string()).await;
            let made = app.automation.triggers().list().pop().expect("an automation");
            assert_eq!(made.input.provider.as_deref(), Some("codex"));
            app.automation.triggers().fire(&made.id, TriggerRunSource::Manual, None, no_tune(), Vec::new()).await;
            assert_eq!(on("Night"), "codex");
            // one saved before, for Claude: it stays there, and runs all the same without it
            let before = saved(&app, hook(&work, "Before", "Tidy."));
            app.automation.triggers().fire(&before.id, TriggerRunSource::Manual, None, no_tune(), Vec::new()).await;
            assert_eq!(on("Before"), if claude { "claude" } else { "codex" });

            let members = json!([{ "name": "Ada", "prompt": "Go" }, { "name": "Rex", "prompt": "Go", "model": "opus" }, { "name": "Zoe", "prompt": "Go", "provider": "claude" }]);
            let team = app.automation.teams().save(None, &json!({ "name": "Ship", "cwd": cwd, "lead": { "name": "Nora" }, "members": members })).await.unwrap();
            let run = app.automation.teams().launch(&team.id, "Ship it", None, &[], false, None).await.unwrap();
            assert_eq!(run.borrow().error, None);
            until("its steps", || app.sessions.manager.list().iter().any(|each| each.name == "Rex")).await;
            assert_eq!([on("Nora"), on("Ada")], ["codex", "codex"]);
            assert_eq!(on("Rex"), if claude { "claude" } else { "codex" }, "it names a model of Claude");
            if claude {
                until("the last step", || app.sessions.manager.list().iter().any(|each| each.name == "Zoe")).await;
                assert_eq!(on("Zoe"), "claude");
            } else {
                sleep(Duration::from_millis(100)).await;
                assert!(!app.sessions.manager.list().iter().any(|each| each.name == "Zoe"), "asked of Claude by name, never moved without a word");
            }
        })
        .await;
    }
}

/// What is written of a session, its title and its tag, is asked of its own agent: its words reach no other one, whichever
/// is the user's default.
#[cfg(unix)]
#[tokio::test]
async fn what_is_said_to_an_agent_is_never_sent_to_another() {
    use std::os::unix::fs::PermissionsExt;
    for default in ["codex", "claude"] {
        on_an_app("12", |app, work| async move {
            let root = work.parent().unwrap().to_owned();
            let (claudes, codexes) = (root.join("claudes"), root.join("codexes"));
            // a file for each process: those that start together would mix their lines
            std::fs::create_dir(&claudes).unwrap();
            let script = |name: &str, body: String| {
                let file = root.join(name);
                std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
                std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
                file.to_string_lossy().into_owned()
            };
            let claude = app.hub.claude().unwrap().binary.path.clone();
            let claude = script("claude-heard", format!("echo \"$*\" > '{}'/$$\nexec '{claude}' \"$@\"", claudes.display()));
            app.hub.set_claude(ClaudeBinary { path: claude, version: "2.1.337".to_owned() });
            app.accounts.put_agent("codex", &script("codex-heard", format!("pwd >> '{}'\nexec cat >/dev/null", codexes.display())));
            {
                let mut settings = app.hub.settings.borrow_mut();
                settings.preferences.default_provider = Some(default.to_owned());
                settings.preferences.auto_tag = true;
            }
            let read = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
            // the questions are asked outside the project, where the sessions are
            let asked_of_codex = || read(&codexes).lines().filter(|folder| !folder.ends_with("/work")).count();
            let heard = || std::fs::read_dir(&claudes).unwrap().flatten().map(|file| read(&file.path())).collect::<Vec<_>>().join("\n");
            let haiku_heard = |words: &str| heard().contains(&format!("Request:\n{words}"));
            let (page, _screen) = page(&app, Principal::Master, false).await;
            let start = |provider: &str, words: &str| {
                let options = json!({ "cwd": work, "text": words, "provider": provider, "trust": "folder" });
                app.hear(&page, json!({ "t": "create", "options": options }).to_string());
            };
            start("claude", "alpha words");
            until("the tag of the session on Claude", || haiku_heard("alpha words")).await;
            sleep(Duration::from_millis(200)).await;
            assert_eq!(asked_of_codex(), 0, "default {default}");
            start("codex", "beta words");
            until("the questions about the session on Codex", || asked_of_codex() > 0).await;
            sleep(Duration::from_millis(200)).await;
            assert!(!heard().contains("beta words"), "default {default}");
        })
        .await;
    }
}
