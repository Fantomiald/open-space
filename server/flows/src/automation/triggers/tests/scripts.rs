//! The old `triggers-scripts.test.ts`: the triggers that run a script first, or only a script.

use std::fs;

use shared::automation::triggers::KEPT_RUNS;
use shared::types::{Script, TriggerAuthor, TriggerRunOutcome, TriggerRunOutcome::*, TriggerRunSource::*, TriggerScript};

use super::*;
use crate::i18n::st;
use crate::scripts::run::ScriptOwner;

/// As in the old tests, the sessions of these runs are not looked at: each is gone once started.
fn setup() -> Setup {
    let it = super::setup();
    it.office.forgets.set(true);
    it
}

fn condition() -> TriggerScript {
    TriggerScript { script: Script { command: "check-news".into(), minutes: Num(5.0), keys: Vec::new() }, cwd: String::new(), only: false, give: false }
}

fn script_only() -> TriggerScript {
    TriggerScript { only: true, ..condition() }
}

fn news() -> TriggerInput {
    TriggerInput { name: "News".into(), prompt: "Read the news.".into(), script: Some(condition()), ..input() }
}

fn alone() -> TriggerInput {
    TriggerInput { prompt: String::new(), script: Some(script_only()), ..news() }
}

fn hook() -> TriggerInput {
    TriggerInput { kind: TriggerKind::Webhook, ..news() }
}

fn ended(code: i32) -> ScriptResult {
    result(Some(code), "", false)
}

fn wrote(code: i32, output: &str) -> ScriptResult {
    result(Some(code), output, false)
}

fn timed_out(output: &str) -> ScriptResult {
    let mut result = result(None, output, false);
    result.outcome.timed_out = true;
    result
}

fn stopped() -> ScriptResult {
    result(None, "", true)
}

impl Setup {
    /// Ends the oldest script still running, and waits for what follows it.
    async fn end(&self, run: &TriggerRun, value: ScriptResult) -> TriggerRun {
        until(|| !self.office.pending.borrow().is_empty()).await;
        let end = self.office.pending.borrow_mut().pop_front().expect("a script");
        let _ = end.send(value);
        until(|| self.run_of(&run.id).is_some_and(|run| !matches!(run.outcome, Script | Queued))).await;
        settled().await;
        self.run_of(&run.id).expect("the run")
    }

    async fn ran(&self, id: &str, value: ScriptResult) -> TriggerRun {
        let run = self.fire(id, Cron).await;
        self.end(&run, value).await
    }

    fn refusing(&self, refused: ScriptRefused) {
        self.office.script_mode.replace(ScriptMode::Refused(refused));
    }

    fn stop_asked(&self, request: usize) -> bool {
        self.office.requests.borrow()[request].stop.as_ref().is_some_and(|stop| *stop.borrow())
    }

    fn enabled(&self, id: &str) -> bool {
        self.triggers.get(id).expect("there").input.enabled
    }
}

/// answers at once, before its script ends, then starts the session when the script says go
#[test]
fn answers_at_once_before_its_script_ends() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        let run = it.call(&id, r#"{"a":1}"#).await;
        assert_eq!(run.outcome, Script);
        assert_eq!((it.started(), it.office.requests.borrow().len()), (0, 1));
        let done = it.end(&run, ended(0)).await;
        assert_eq!((done.outcome, done.session_id.as_deref()), (Started, Some("session-1")));
        assert_eq!(it.started(), 1);
        assert!(it.office.started.borrow()[0].1.contains("\"a\": 1"), "the webhook data is still given to the session");
    });
}

/// runs the script in its folder, with its keys and time limit, and the data on stdin only
#[test]
fn runs_the_script_in_its_folder_with_its_keys() {
    run(async {
        let it = setup();
        let mut script = condition();
        script.script.keys = vec!["API_TOKEN".into()];
        script.cwd = "/work/tools".into();
        let id = it.add(TriggerInput { script: Some(script), ..news() }).id;
        let body = "\"; rm -rf x";
        let run = it.call(&id, body).await;
        {
            let requests = it.office.requests.borrow();
            let request = &requests[0];
            assert_eq!(request.script.command, "check-news", "the data is never put in the command");
            assert_eq!((request.input.as_deref(), request.cwd.as_str(), request.script.minutes), (Some(body), "/work/tools", Num(5.0)));
            assert_eq!(request.script.keys, ["API_TOKEN"]);
            assert_eq!(request.owner, ScriptOwner::Trigger(id.clone()));
        }
        it.end(&run, ended(0)).await;
        let plain = it.add(TriggerInput { name: "Other".into(), ..news() }).id;
        it.ran(&plain, ended(0)).await;
        assert_eq!(it.office.requests.borrow().len(), 2);
    });
}

/// gives the trigger's folder and an empty stdin when nothing else is said
#[test]
fn gives_the_trigger_s_folder_and_an_empty_stdin() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        let run = it.fire(&id, Cron).await;
        {
            let requests = it.office.requests.borrow();
            assert_eq!((requests[0].cwd.as_str(), requests[0].input.as_deref()), ("/work/app", Some("")));
        }
        it.end(&run, ended(0)).await;
    });
}

/// gives what the script wrote to the session, as data, only when asked to
#[test]
fn gives_what_the_script_wrote() {
    run(async {
        let it = setup();
        let give = it.add(TriggerInput { script: Some(TriggerScript { give: true, ..condition() }), ..news() }).id;
        let said = |stdout: &str, output: &str| ScriptResult { stdout: stdout.into(), ..wrote(0, output) };
        it.ran(&give, said("two new tickets", "two new tickets\nsome noise")).await;
        let prompt = |at: usize| it.office.started.borrow()[at].1.clone();
        let tag = prompt(0).split_once("<script-output-").and_then(|(_, rest)| rest.split_once('>')).map(|(fence, _)| format!("script-output-{fence}")).expect("a fence");
        assert!(prompt(0).contains(&format!("<{tag}>\ntwo new tickets\n</{tag}>")), "{}", prompt(0));
        assert!(prompt(0).starts_with(&format!("Read the news.\n\n{}", (st().prompt.script_output)(&tag))));
        let silent = it.add(TriggerInput { name: "Other".into(), ..news() }).id;
        it.ran(&silent, said("two new tickets", "")).await;
        assert_eq!(prompt(1), "Read the news.");
        it.ran(&give, said("  \n", "")).await;
        assert_eq!(prompt(2), "Read the news.", "nothing written, no empty block");
    });
}

/// starts only on 0: 118 is skipped, any other code, a timeout and a stop are not
#[test]
fn starts_only_on_0() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        for (value, outcome) in [(ended(0), Started), (ended(118), Skipped), (ended(1), Failed), (ended(127), Failed), (timed_out(""), Failed), (stopped(), Cancelled)] {
            assert_eq!(it.ran(&id, value.clone()).await.outcome, outcome, "{value:?}");
        }
        assert_eq!(it.started(), 1);
        assert!(it.office.told.borrow().is_empty());
    });
}

/// says why: nothing to do, the code and the end of the output, or the time limit
#[test]
fn says_why() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        assert_eq!(it.ran(&id, ended(118)).await.error.as_deref(), Some(st().triggers.script_nothing));
        let output = format!("{}\ncurl: (6) no such host", "x".repeat(1000));
        let failed = it.ran(&id, wrote(6, &output)).await.error.expect("a reason");
        assert!(failed.starts_with(&(st().triggers.script_failed)(Some(6.0), "")), "{failed}");
        assert!(failed.ends_with("curl: (6) no such host"));
        assert!(failed.encode_utf16().count() <= 300, "kept whole by a reload");
        let late = it.ran(&id, timed_out("still waiting")).await;
        assert_eq!(late.error, Some(format!("{}\nstill waiting", (st().triggers.script_timed_out)(5.0))));
    });
}

/// tells the first failure in a row, after a reload too, and again once it had worked
#[test]
fn tells_the_first_failure_in_a_row() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        let other = it.add(TriggerInput { name: "Other".into(), ..news() }).id;
        let first = it.ran(&id, wrote(1, "no network")).await;
        assert_eq!(it.office.failures.borrow().iter().map(|run| run.id.clone()).collect::<Vec<_>>(), [first.id]);
        assert!(it.office.failures.borrow()[0].error.as_ref().is_some_and(|error| error.contains("no network")));
        it.ran(&id, timed_out("")).await;
        it.ran(&id, stopped()).await;
        it.ran(&id, ended(1)).await;
        assert_eq!(it.office.failures.borrow().len(), 1, "a stop in between says nothing of it");
        it.ran(&other, ended(1)).await;
        assert_eq!(it.office.failures.borrow().len(), 2, "each trigger has its own");
        let reloaded = it.file.with_extension("reloaded");
        fs::copy(&it.file, &reloaded).expect("copied");
        let again = on(reloaded, it.office.now.get());
        again.triggers.load();
        again.ran(&id, ended(1)).await;
        assert!(again.office.failures.borrow().is_empty());
        it.ran(&id, ended(118)).await;
        it.ran(&id, ended(1)).await;
        assert_eq!(it.office.failures.borrow().len(), 3, "nothing to do is a check that worked");
    });
}

/// tells a script that could not start, alone too
#[test]
fn tells_a_script_that_could_not_start() {
    run(async {
        let it = setup();
        it.refusing(ScriptRefused::Key("API_TOKEN".into()));
        let id = it.add(alone()).id;
        let run = it.fire(&id, Cron).await;
        until(|| it.run_of(&run.id).is_some_and(|run| run.outcome == Failed)).await;
        assert_eq!(it.office.failures.borrow().iter().map(|run| run.error.clone()).collect::<Vec<_>>(), [Some((st().scripts.missing_key)("API_TOKEN"))]);
    });
}

/// names the key that is missing, or the folder
#[test]
fn names_the_key_that_is_missing_or_the_folder() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        for (refused, reason) in
            [(ScriptRefused::Key("API_TOKEN".into()), (st().scripts.missing_key)("API_TOKEN")), (ScriptRefused::Folder("/x".into()), st().scripts.folder.to_owned())]
        {
            it.refusing(refused);
            let run = it.fire(&id, Cron).await;
            until(|| it.run_of(&run.id).is_some_and(|run| run.outcome == Failed)).await;
            assert_eq!(it.run_of(&run.id).expect("the run").error, Some(reason));
        }
        assert_eq!(it.started(), 0);
    });
}

/// counts while its script runs: a cron never runs two, a webhook three at most
#[test]
fn counts_while_its_script_runs() {
    run(async {
        let it = setup();
        let cron = it.add(news()).id;
        let first = it.fire(&cron, Cron).await;
        assert_eq!(it.outcome(&cron, Cron).await, Skipped);
        it.end(&first, ended(0)).await;
        let id = it.add(TriggerInput { name: "Hook".into(), ..hook() }).id;
        let mut runs = Vec::new();
        for index in 0..4 {
            runs.push(it.call(&id, &index.to_string()).await);
        }
        assert_eq!(runs.iter().map(|run| run.outcome.clone()).collect::<Vec<_>>(), [Script, Script, Script, Queued]);
        assert_eq!(it.office.requests.borrow().len(), 4);
        it.end(&runs[0], ended(118)).await;
        it.triggers.drain();
        until(|| it.run_of(&runs[3].id).is_some_and(|run| run.outcome == Script)).await;
        assert_eq!(it.office.requests.borrow().last().expect("asked").input.as_deref(), Some("3"));
    });
}

/// starts nothing when the trigger was deleted, paused, turned off or changed meanwhile
#[test]
fn starts_nothing_when_the_trigger_changed_meanwhile() {
    run(async {
        let it = setup();
        let gone = it.add(news()).id;
        let removed = it.fire(&gone, Cron).await;
        it.triggers.remove(&gone, TriggerAuthor::Page).expect("saved");
        settled().await;
        assert_eq!(it.office.pending.borrow().len(), 1);
        assert_eq!(it.run_of(&removed.id), None, "a deleted trigger keeps no run");
        it.office.pending.borrow_mut().clear();

        let id = it.add(news()).id;
        let paused = it.fire(&id, Cron).await;
        it.office.paused.set(true);
        assert_eq!(it.end(&paused, ended(0)).await.error.as_deref(), Some(st().triggers.paused));
        it.office.paused.set(false);

        let off = it.fire(&id, Cron).await;
        it.change(&id, TriggerInput { enabled: false, ..news() });
        assert_eq!(it.end(&off, ended(0)).await.error.as_deref(), Some(st().triggers.disabled));

        it.change(&id, news());
        let changed = it.fire(&id, Cron).await;
        let mut script = condition();
        script.script.command = "rm -rf x".into();
        it.change(&id, TriggerInput { script: Some(script), ..news() });
        let done = it.end(&changed, ended(0)).await;
        assert_eq!((done.outcome, done.error.as_deref()), (Failed, Some(st().triggers.changed_while_waiting)));
        assert_eq!(it.started(), 0);
    });
}

/// starts a run asked by hand on a trigger that is off
#[test]
fn starts_a_run_asked_by_hand_on_a_trigger_that_is_off() {
    run(async {
        let it = setup();
        let id = it.add(TriggerInput { enabled: false, ..news() }).id;
        let run = it.fire(&id, Manual).await;
        assert_eq!(it.end(&run, ended(0)).await.outcome, Started);
    });
}

/// turns a one-off trigger off only when the script says go
#[test]
fn turns_a_one_off_off_only_on_go() {
    run(async {
        let it = setup();
        let id = it.add(TriggerInput { once: true, ..news() }).id;
        it.ran(&id, ended(118)).await;
        assert!(it.enabled(&id));
        it.ran(&id, ended(1)).await;
        assert!(it.enabled(&id));
        assert_eq!(it.ran(&id, ended(0)).await.outcome, Started);
        assert!(!it.enabled(&id));
    });
}

/// starts a one-off webhook trigger once, even when two calls say go
#[test]
fn starts_a_one_off_webhook_once() {
    run(async {
        let it = setup();
        let id = it.add(TriggerInput { once: true, ..hook() }).id;
        let first = it.call(&id, "a").await;
        let second = it.call(&id, "b").await;
        it.end(&first, ended(0)).await;
        assert_eq!(it.end(&second, ended(0)).await.outcome, Failed);
        assert_eq!(it.started(), 1);
    });
}

/// is left out of a test run
#[test]
fn is_left_out_of_a_test_run() {
    run(async {
        let it = setup();
        let id = it.add(news()).id;
        assert_eq!(it.outcome(&id, Test).await, Started);
        assert_eq!((it.office.requests.borrow().len(), it.started()), (0, 1));
    });
}

/// ends as succeeded or errored with what the script gave, kept after a reload
#[test]
fn a_script_alone_ends_as_succeeded_or_errored() {
    run(async {
        let it = setup();
        let id = it.add(alone()).id;
        let mut good = wrote(0, "all good");
        good.outcome.ms = Num(40.0);
        good.stdout = "all good".into();
        let ok = it.ran(&id, good).await;
        assert_eq!((ok.outcome.clone(), ok.end.clone()), (Started, Some(RunEnd::Succeeded)));
        let kept = ok.script.clone().expect("what it gave");
        assert_eq!((kept.code, kept.ms, kept.output.as_str()), (Some(Num(0.0)), Num(40.0), "all good"));
        let bad = it.ran(&id, wrote(2, "disk full")).await;
        assert_eq!((bad.outcome.clone(), bad.end.clone()), (Started, Some(RunEnd::Errored)));
        assert_eq!(bad.error, Some((st().triggers.script_failed)(Some(2.0), "disk full")));
        let late = it.ran(&id, timed_out("partial")).await;
        assert_eq!(late.end, Some(RunEnd::Errored));
        let gave = late.script.clone().expect("what it gave");
        assert_eq!((gave.code, gave.ms, gave.output.as_str(), gave.timed_out), (None, Num(12.0), "partial", true));
        assert_eq!(it.started(), 0);
        assert_eq!(
            it.office.told.borrow().iter().map(|run| (run.id.clone(), run.error.clone())).collect::<Vec<_>>(),
            [(bad.id.clone(), bad.error.clone()), (late.id.clone(), late.error.clone())]
        );
        let again = on(it.file.clone(), it.office.now.get());
        again.triggers.load();
        assert_eq!(again.run_of(&ok.id).expect("kept").script, ok.script);
        assert_eq!(again.run_of(&late.id).expect("kept").script, late.script);
        assert_eq!(again.run_of(&bad.id).expect("kept").end, Some(RunEnd::Errored));
        again.triggers.watch_ends();
        assert!(again.office.told.borrow().is_empty(), "told once");
    });
}

/// turns itself off when its one run starts
#[test]
fn a_one_off_script_turns_itself_off_as_it_starts() {
    run(async {
        let it = setup();
        let id = it.add(TriggerInput { once: true, ..alone() }).id;
        let run = it.fire(&id, Cron).await;
        assert!(!it.enabled(&id));
        it.end(&run, ended(118)).await;
    });
}

/// keeps one run for the firings in a row that found nothing, and leaves the others' runs in place
#[test]
fn keeps_one_run_for_the_firings_that_found_nothing() {
    run(async {
        let it = setup();
        let other = it.add(TriggerInput { name: "Other".into(), script: None, ..hook() }).id;
        for _ in 0..KEPT_RUNS {
            it.fire(&other, Agent).await;
        }
        let news = it.add(alone()).id;
        let mut last = None;
        for index in 0..200 {
            it.office.now.set(1_000_000.0 + f64::from(index));
            last = Some(it.ran(&news, ended(118)).await);
        }
        let last = last.expect("a run");
        let runs = it.triggers.recent_runs();
        assert_eq!(runs.len(), KEPT_RUNS);
        assert_eq!(runs.iter().filter(|run| run.trigger_id == other).count(), KEPT_RUNS - 1);
        assert_eq!((last.outcome.clone(), last.times, last.at), (Skipped, Some(Num(200.0)), Num(1_000_199.0)));
        let again = on(it.file.clone(), it.office.now.get());
        again.triggers.load();
        assert_eq!(again.run_of(&last.id).expect("kept").times, Some(Num(200.0)));
        // one that found something ends the row
        it.ran(&news, ended(0)).await;
        assert_eq!(it.ran(&news, ended(118)).await.times, Some(Num(1.0)));
    });
}

/// adds up the calls of a webhook that find nothing side by side
#[test]
fn adds_up_the_calls_that_find_nothing() {
    run(async {
        let it = setup();
        let id = it.add(TriggerInput { kind: TriggerKind::Webhook, ..alone() }).id;
        let call = async || it.fire(&id, Webhook).await;
        let run = call().await;
        it.end(&run, ended(118)).await;
        let (first, second) = (call().await, call().await);
        it.end(&first, ended(118)).await;
        it.end(&second, ended(118)).await;
        assert_eq!(it.triggers.recent_runs().into_iter().map(|run| run.times).collect::<Vec<_>>(), [Some(Num(3.0))]);
    });
}

/// is stopped by cancel, by deleting the trigger and by stop
#[test]
fn a_script_is_stopped_by_cancel_delete_and_stop() {
    run(async {
        let it = setup();
        let id = it.add(alone()).id;
        let run = it.fire(&id, Manual).await;
        assert!(it.triggers.cancel(&run.id).expect("saved"));
        assert!(it.stop_asked(0));
        settled().await;
        assert_eq!(it.run_of(&run.id).expect("the run").outcome, Cancelled);
        assert!(!it.triggers.cancel(&run.id).expect("saved"));
        it.fire(&id, Manual).await;
        it.triggers.remove(&id, TriggerAuthor::Page).expect("saved");
        assert!(it.stop_asked(1));
        let other = it.add(alone()).id;
        let cut = it.fire(&other, Manual).await;
        it.triggers.stop();
        assert!(it.stop_asked(2));
        settled().await;
        assert_eq!(it.run_of(&cut.id).expect("the run").outcome, TriggerRunOutcome::Script, "left as running: the next start says it was stopped");
        let again = on(it.file.clone(), it.office.now.get());
        again.triggers.load();
        let read = again.run_of(&cut.id).expect("kept");
        assert_eq!((read.outcome.clone(), read.error.as_deref()), (Failed, Some(st().triggers.script_stopped)));
    });
}

/// cannot be tried without running
#[test]
fn a_script_alone_cannot_be_tried() {
    run(async {
        let it = setup();
        let id = it.add(alone()).id;
        let run = it.fire(&id, Test).await;
        assert_eq!((run.outcome, run.error.as_deref()), (Failed, Some(st().triggers.script_no_test)));
        assert!(it.office.requests.borrow().is_empty());
    });
}

/// runs for real, the webhook body on its standard input
#[cfg(unix)]
#[test]
fn runs_for_real() {
    use std::path::{Path, PathBuf};

    use shared::types::SecretEntry;

    use crate::base::environment::Environment;
    use crate::scripts::run::{ScriptHost, Scripts};
    use crate::scripts::shell::Shell;

    struct AnyFolder;
    impl ScriptHost for AnyFolder {
        fn allowed_folder(&self, cwd: &str) -> Option<PathBuf> {
            Some(cwd.into())
        }
        fn keys_of(&self, _: &ScriptOwner, _: &[String], _: &Path) -> Result<Vec<SecretEntry>, String> {
            Ok(Vec::new())
        }
    }

    run(async {
        let it = setup();
        let path = std::env::var("PATH").expect("a PATH");
        let shell = Shell::new(Environment::from([("PATH".to_owned(), path), ("SHELL".to_owned(), "/bin/sh".to_owned())]));
        it.office.script_mode.replace(ScriptMode::Real(Rc::new(Scripts::new(Rc::new(shell), Rc::new(AnyFolder)))));
        let folder = it.file.parent().expect("a folder").to_str().expect("a path").to_owned();
        let script = TriggerScript { script: Script { command: "cat; echo; exit 3".into(), ..condition().script }, ..script_only() };
        let id = it.add(TriggerInput { cwd: folder, script: Some(script), ..TriggerInput { kind: TriggerKind::Webhook, ..alone() } }).id;
        let run = it.call(&id, "\"; touch injected").await;
        until(|| it.run_of(&run.id).is_some_and(|run| run.outcome == Started)).await;
        let gave = it.run_of(&run.id).and_then(|run| run.script).expect("what it gave");
        assert_eq!((gave.output.trim_end(), gave.code), ("\"; touch injected", Some(Num(3.0))));
        assert!(!it.file.with_file_name("injected").exists());
    });
}
