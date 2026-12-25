use serde_json::json;
use shared::types::{Language, SavedTag, SessionInfo};

use super::*;
use crate::base::json::Value;
use crate::i18n::st;

fn request() -> AsideRequest {
    AsideRequest {
        cwd: ".".into(),
        session_id: "11111111-2222-3333-4444-555555555555".to_owned(),
        resume: true,
        model: "opus".to_owned(),
        untrusted: false,
        question: "-v ça marche ?".to_owned(),
    }
}

fn has(args: &[String], flag: &str) -> bool {
    args.iter().any(|arg| arg == flag)
}

/// What follows `flag`.
fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    &args[args.iter().position(|arg| arg == flag).expect(flag) + 1]
}

/// forks the conversation without saving the fork, asks for no permission, and puts the question after "--"
#[test]
fn forks_without_saving_and_asks_for_no_permission() {
    let args = build_aside_args(&request());
    assert_eq!(args[..4], ["-p", "--resume", &request().session_id, "--fork-session"]);
    assert!(has(&args, "--no-session-persistence"));
    assert!(!has(&args, "--permission-prompt-tool"), "what needs a permission is refused");
    assert!(!has(&args, "--tools"));
    assert_eq!(args[args.len() - 4..], ["--append-system-prompt", st().prompt.aside, "--", "-v ça marche ?"]);
    assert!(!has(&build_aside_args(&AsideRequest { resume: false, ..request() }), "--resume"), "no conversation yet: a fresh one");
    assert_eq!(after(&build_aside_args(&AsideRequest { untrusted: true, ..request() }), "--setting-sources"), "user");
}

/// reads the answer as it is written, then the result
#[test]
fn reads_the_answer_as_it_is_written_then_the_result() {
    let delta =
        |text: &str| json!({ "type": "stream_event", "parent_tool_use_id": null, "event": { "type": "content_block_delta", "delta": { "type": "text_delta", "text": text } } });
    let text = |text: &str| AsideRead { text: Some(text.to_owned()), result: None };
    assert_eq!(read_aside_line(&delta("Le dossier"), ""), text("Le dossier"));
    assert_eq!(read_aside_line(&delta(" a 4 entrées."), "Le dossier"), text("Le dossier a 4 entrées."));
    let block = |kind: &str| json!({ "type": "stream_event", "event": { "type": "content_block_start", "content_block": { "type": kind } } });
    assert_eq!(read_aside_line(&block("thinking"), "Le"), AsideRead::default(), "thinking adds nothing");
    assert_eq!(read_aside_line(&block("text"), "Le"), text("Le\n\n"), "a second block of text starts a paragraph");
    assert_eq!(read_aside_line(&block("text"), ""), AsideRead::default());
    let mut of_a_sub_agent = delta("aside");
    of_a_sub_agent["parent_tool_use_id"] = json!("toolu_1");
    assert_eq!(read_aside_line(&of_a_sub_agent, ""), AsideRead::default());
    let result = json!({ "type": "result", "subtype": "success", "is_error": false, "result": "Le dossier a 4 entrées." });
    assert_eq!(read_aside_line(&result, ""), AsideRead { text: None, result: Some(AsideResult { ok: true, text: "Le dossier a 4 entrées.".to_owned() }) });
    assert_eq!(read_aside_line(&json!({ "type": "result", "subtype": "success", "is_error": true }), "").result, Some(AsideResult { ok: false, text: String::new() }));
    assert_eq!(read_aside_line(&json!({ "type": "assistant" }), "x"), AsideRead::default());
    assert_eq!(read_aside_line(&Value::Null, "x"), AsideRead::default());
}

/// keeps a short title only, without its quotes nor its final dot
#[test]
fn keeps_a_short_title_only() {
    assert_eq!(clean_title("« Rendu Mermaid du fil »\n").as_deref(), Some("Rendu Mermaid du fil"));
    assert_eq!(clean_title("\"PROJ-1371 omnichat improvements.\"").as_deref(), Some("PROJ-1371 omnichat improvements"));
    let long = "x".repeat(61);
    for none in ["-", "", "  ", "Je n’ai pas assez de contexte pour donner un titre à cette conversation", &long] {
        assert_eq!(clean_title(none), None, "{none}");
    }
}

fn named(names: &[&str]) -> Vec<SavedTag> {
    names.iter().map(|name| SavedTag { name: (*name).to_owned(), hint: String::new(), hue: None }).collect()
}

/// keeps two words at most, without quotes, punctuation or capitals
#[test]
fn keeps_two_words_at_most() {
    for (answer, tag) in [("Paywall", "paywall"), ("\"Session renommée.\"", "session renommée"), ("dark mode for the blog", "dark mode"), ("auto-tag", "auto-tag")] {
        assert_eq!(clean_tag(answer, false).as_deref(), Some(tag));
    }
    for none in ["-", "  ", "Je n'ai pas assez de contexte pour donner un tag."] {
        assert_eq!(clean_tag(none, false), None, "{none}");
    }
}

/// follows the user's rule, capitals included
#[test]
fn follows_the_users_rule() {
    assert_eq!(clean_tag("PROJ-1576", true).as_deref(), Some("PROJ-1576"));
    assert!(build_tag_args("PROJ-1576 fix the login", "the ticket key", &[]).contains(&tag_prompt("the ticket key", &[])));
    assert!(tag_prompt("the ticket key", &[]).ends_with("the ticket key"));
    assert!(!tag_prompt("", &[]).contains("rule"));
}

/// picks among the user's tags, spelled as theirs, with what each is for
#[test]
fn picks_among_the_users_tags() {
    let choices = [SavedTag { name: "Pro".to_owned(), hint: "work tickets".to_owned(), hue: None }, SavedTag { name: "Acme Media".to_owned(), hint: String::new(), hue: None }];
    assert!(tag_prompt("", &choices).contains("\"Pro\" (work tickets), \"Acme Media\""));
    assert!(!tag_prompt("", &[]).contains("files their sessions"));
    let choices = named(&["Pro", "Acme Media"]);
    assert!(build_tag_args("fix the paywall", "", &choices).contains(&tag_prompt("", &choices)));
    let answered = |answer: &str| json!({ "result": answer }).to_string();
    assert_eq!(read_tag_output(&answered("\"acme média\"."), false, &choices).as_deref(), Some("Acme Media"));
    let long = named(&["Acme Media Digital"]);
    assert_eq!(read_tag_output(&answered("Acme Media Digital"), false, &long).as_deref(), Some("Acme Media Digital"), "a saved tag may be longer than two words");
    assert_eq!(read_tag_output(&answered("Paywall"), false, &named(&["Pro"])).as_deref(), Some("paywall"), "none fits: a tag of its own, lowercase");
}

/// reads the answer of claude -p, and nothing from an error
#[test]
fn reads_the_answer_of_claude_and_nothing_from_an_error() {
    let read = |output: Value| read_tag_output(&output.to_string(), false, &[]);
    assert_eq!(read(json!({ "type": "result", "is_error": false, "result": "listagents" })).as_deref(), Some("listagents"));
    assert_eq!(read(json!({ "type": "result", "is_error": true, "result": "Not logged in" })), None);
    assert_eq!(read_tag_output("not json", false, &[]), None);
    assert_eq!(read_haiku_answer("[\"result\"]"), None);
    assert_eq!(read_haiku_answer("{\"result\": 4}").as_deref(), Some(""));
}

/// asks Haiku without the folder's settings, MCP servers nor commands, the message after "--"
#[test]
fn asks_haiku_without_settings_servers_nor_commands() {
    let args = build_tag_args("--help me with the paywall", "", &[]);
    assert_eq!(after(&args, "--model"), "haiku");
    for flag in ["--no-session-persistence", "--strict-mcp-config", "--disable-slash-commands"] {
        assert!(has(&args, flag), "{flag}");
    }
    assert!(!has(&args, "--tools"));
    assert_eq!(args[args.len() - 2..], ["--", "Request:\n--help me with the paywall"]);
}

/// is asked in the language of the page
#[test]
fn is_asked_in_the_language_of_the_page() {
    assert!(result_prompt(&Language::Fr).contains("write French only"));
    assert!(result_prompt(&Language::En).contains("write English only"));
}

/// is one plain sentence, or nothing
#[test]
fn is_one_plain_sentence_or_nothing() {
    for (answer, result) in [
        ("RESULT: **Le panier** marche — 12 tests passent.\n", "Le panier marche, 12 tests passent."),
        ("RESULT: \"La page `/prix` charge en 1,1 s.\"", "La page /prix charge en 1,1 s."),
        ("RESULT: Le champ first_name est obligatoire.", "Le champ first_name est obligatoire."),
    ] {
        assert_eq!(clean_result(answer).as_deref(), Some(result));
    }
    let long = format!("RESULT: {}", "x".repeat(300));
    for none in ["NONE", "RESULT: NONE", "Le message ne contient aucun résultat.", &long] {
        assert_eq!(clean_result(none), None, "{none}");
    }
}

/// A session that just finished, `more` over it.
fn session(more: Value) -> SessionInfo {
    let mut info = json!({ "id": "s", "name": "s", "cwd": "/w", "model": "", "activeModel": "", "permissionMode": "default", "state": "wait", "stateSince": 1500,
        "createdAt": 0, "turns": 2, "lastSeq": 9, "seenSeq": 4, "permissions": [], "subagents": [], "command": "", "lastMessage": "", "resumable": true });
    info.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    serde_json::from_value(info).unwrap()
}

/// is asked once per turn, for a finished session nobody read since
#[test]
fn is_asked_once_per_turn_for_a_finished_session_nobody_read() {
    assert!(awaits_result(&session(json!({})), 1000.0));
    assert!(!awaits_result(&session(json!({})), 1600.0));
    for more in [
        json!({ "state": "work" }),
        json!({ "turns": 0 }),
        json!({ "seenSeq": 9 }),
        json!({ "quietFrom": 4 }),
        json!({ "turnFailed": true }),
        json!({ "result": { "text": "done", "turn": 2 } }),
        json!({ "hidden": true }),
        json!({ "subagents": [{ "id": "a", "name": "a", "type": "t" }] }),
        json!({ "background": [{ "id": "b", "description": "d" }] }),
        json!({ "background": [] }),
        json!({ "pausedUntil": 9000 }),
        json!({ "team": { "runId": "r", "teamId": "t", "name": "n", "member": "m" } }),
    ] {
        assert!(!awaits_result(&session(more.clone()), 1000.0), "{more}");
    }
    assert!(awaits_result(&session(json!({ "result": { "text": "done", "turn": 1 }, "pausedUntil": 0 })), 1000.0));
}

/// What `claude` is run for, against a program of ours in its place.
#[cfg(unix)]
mod running {
    use std::cell::RefCell;
    use std::path::Path;
    use std::process::Stdio;
    use std::rc::Rc;
    use std::time::Duration;

    use tokio::sync::oneshot;
    use tokio::task::LocalSet;
    use tokio::time::{Instant, sleep, timeout};

    use super::*;
    use crate::base::environment::Environment;
    use crate::claude::process::ClaudeBinary;

    /// A program made of a shell script, written by a shell of its own: a file this process held open for writing while
    /// another test forks cannot be run on Linux ("text file busy").
    fn claude(folder: &Path, body: &str) -> ClaudeBinary {
        use std::io::Write;

        let file = folder.join("claude");
        let mut writer = std::process::Command::new("/bin/sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(&file).stdin(Stdio::piped()).spawn().unwrap();
        writer.stdin.take().unwrap().write_all(format!("#!/bin/sh\n{body}\n").as_bytes()).unwrap();
        assert!(writer.wait().unwrap().success());
        ClaudeBinary { path: file.to_string_lossy().into_owned(), version: "2.1.305".to_owned() }
    }

    fn environment() -> Environment {
        Environment::from([("PATH".to_owned(), "/usr/bin:/bin".to_owned()), ("SAID".to_owned(), "here".to_owned())])
    }

    #[derive(Default)]
    struct Heard {
        texts: Vec<String>,
        ends: Vec<AsideResult>,
    }

    fn ask(binary: ClaudeBinary, cwd: &Path) -> (AsideStop, Rc<RefCell<Heard>>, oneshot::Receiver<()>) {
        let heard = Rc::new(RefCell::new(Heard::default()));
        let (ended, end) = oneshot::channel();
        let (texts, ends) = (heard.clone(), heard.clone());
        let handlers = AsideHandlers {
            on_text: Box::new(move |text| texts.borrow_mut().texts.push(text.to_owned())),
            on_end: Box::new(move |result| {
                ends.borrow_mut().ends.push(result);
                let _ = ended.send(());
            }),
        };
        let stop = create_aside_runner(binary, environment())(AsideRequest { cwd: cwd.to_owned(), ..request() }, handlers);
        assert!(heard.borrow().ends.is_empty(), "nothing is told before the runner returns");
        (stop, heard, end)
    }

    fn line(value: Value) -> String {
        format!("printf '%s\\n' '{value}'")
    }

    fn delta(text: &str) -> String {
        line(json!({ "type": "stream_event", "event": { "type": "content_block_delta", "delta": { "type": "text_delta", "text": text } } }))
    }

    async fn answered(binary: ClaudeBinary, cwd: &Path) -> (Vec<String>, Vec<AsideResult>) {
        let (_stop, heard, end) = ask(binary, cwd);
        timeout(Duration::from_secs(20), end).await.unwrap().unwrap();
        // what it wrote after its result, and its exit, say nothing more
        sleep(Duration::from_millis(100)).await;
        let heard = heard.borrow();
        (heard.texts.clone(), heard.ends.clone())
    }

    async fn gone(pid: &Path) -> bool {
        let pid: i32 = std::fs::read_to_string(pid).unwrap().trim().parse().unwrap();
        for _ in 0..200 {
            // SAFETY: signal 0 only asks whether there is such a process
            if unsafe { libc::kill(pid, 0) } != 0 {
                return true;
            }
            sleep(Duration::from_millis(25)).await;
        }
        false
    }

    async fn written(file: &Path) {
        while std::fs::read_to_string(file).map_or(true, |text| !text.ends_with('\n')) {
            sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn tells_the_answer_as_it_is_written_then_once_that_it_ended() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let body = ["echo noise", &delta("Deux"), &delta(""), &delta(" fichiers."), &line(json!({ "type": "result", "subtype": "success", "result": "" }))].join("\n");
                let (texts, ends) = answered(claude(folder.path(), &body), folder.path()).await;
                assert_eq!(texts, ["Deux", "Deux fichiers."], "no noise, nor the same text twice");
                assert_eq!(ends, [AsideResult { ok: true, text: "Deux fichiers.".to_owned() }], "an empty result is what was written");
            })
            .await;
    }

    #[tokio::test]
    async fn says_why_one_that_stopped_without_answering_did() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let body = "echo first >&2; echo \"$SAID in $(basename \"$PWD\")\" >&2; echo last >&2; echo >&2; exit 1";
                let name = folder.path().file_name().unwrap().to_string_lossy().into_owned();
                let (_, ends) = answered(claude(folder.path(), body), folder.path()).await;
                assert_eq!(ends, [AsideResult { ok: false, text: format!("here in {name} last") }]);
                let (_, ends) = answered(claude(folder.path(), "exit 0"), folder.path()).await;
                assert_eq!(ends, [AsideResult { ok: false, text: st().aside.stopped_without_answer.to_owned() }]);
                let missing = ClaudeBinary { path: "/nowhere/claude".to_owned(), version: String::new() };
                let (_, ends) = answered(missing, folder.path()).await;
                assert!(!ends[0].ok && ends[0].text.contains("/nowhere/claude"), "{}", ends[0].text);
            })
            .await;
    }

    #[tokio::test]
    async fn is_withdrawn_at_once_with_all_it_started() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let pid = folder.path().join("pid");
                let body = format!("sleep 60 & echo $! > '{}'; wait", pid.display());
                let (stop, heard, _end) = ask(claude(folder.path(), &body), folder.path());
                written(&pid).await;
                stop();
                assert_eq!(heard.borrow().ends, [AsideResult { ok: false, text: st().aside.withdrawn.to_owned() }]);
                assert!(gone(&pid).await, "what it started is stopped with it");
                stop();
                assert_eq!(heard.borrow().ends.len(), 1);
            })
            .await;
    }

    #[tokio::test]
    async fn gives_up_one_that_takes_too_long() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let pid = folder.path().join("pid");
                let body = format!("sleep 60 & echo $! > '{}'; {}; wait", pid.display(), delta("Un début"));
                let (_stop, heard, end) = ask(claude(folder.path(), &body), folder.path());
                while heard.borrow().texts.is_empty() {
                    sleep(Duration::from_millis(10)).await;
                }
                tokio::time::pause();
                let before = Instant::now();
                end.await.unwrap();
                assert!(before.elapsed() > Duration::from_secs(150) && before.elapsed() <= Duration::from_secs(180), "{:?}", before.elapsed());
                tokio::time::resume();
                assert_eq!(heard.borrow().ends, [AsideResult { ok: false, text: st().aside.too_long.to_owned() }]);
                assert!(gone(&pid).await);
            })
            .await;
    }

    #[tokio::test]
    async fn asks_haiku_outside_any_folder() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                // the answer says where it ran and what it was given: an exit code of 1 changes nothing, its output is read
                let binary = claude(folder.path(), "cat; pwd -P; echo \"$SAID $*\"; echo lost >&2; exit 1");
                let said = ask_haiku(&binary, &environment(), vec!["one".to_owned(), "two words".to_owned()]).await.unwrap();
                assert_eq!(said, format!("{}\nhere one two words\n", std::env::temp_dir().canonicalize().unwrap().display()));
                let missing = ClaudeBinary { path: "/nowhere/claude".to_owned(), version: String::new() };
                assert_eq!(ask_haiku(&missing, &environment(), Vec::new()).await, None);
            })
            .await;
    }

    #[tokio::test]
    async fn gives_up_haiku_after_half_a_minute_even_when_nobody_waits_yet() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let pid = folder.path().join("pid");
                let binary = claude(folder.path(), &format!("sleep 60 & echo $! > '{}'; wait", pid.display()));
                let answer = ask_haiku(&binary, &environment(), Vec::new());
                written(&pid).await;
                tokio::time::pause();
                let before = Instant::now();
                sleep(Duration::from_secs(31)).await;
                assert_eq!(answer.await, None);
                assert!(before.elapsed() < Duration::from_secs(32), "{:?}", before.elapsed());
                tokio::time::resume();
                assert!(gone(&pid).await);
            })
            .await;
    }

    #[tokio::test]
    async fn gives_the_title_the_tag_and_the_result_haiku_says() {
        LocalSet::new()
            .run_until(async {
                let folder = tempfile::tempdir().unwrap();
                let asked = folder.path().join("asked");
                let says = |result: &str| claude(folder.path(), &format!("printf '%s' \"$*\" > '{}'; echo '{}'", asked.display(), json!({ "result": result })));
                let last_asked = || std::fs::read_to_string(&asked).unwrap();

                let title = create_titler(says("\"Fil des messages.\""), environment())(&format!("{}TOO FAR", "é".repeat(4000))).await;
                assert_eq!(title.as_deref(), Some("Fil des messages"));
                assert!(last_asked().ends_with(&format!("<message>\n{}\n</message>\n\nThe title of this conversation:", "é".repeat(4000))), "the message is cut");

                let tag = create_tagger(says("PROJ-1"), environment())(&format!("{}TOO FAR", "a".repeat(2000)), "the ticket key", &[]).await;
                assert_eq!(tag.as_deref(), Some("PROJ-1"));
                assert!(last_asked().ends_with(&format!("Request:\n{}", "a".repeat(2000))));
                assert_eq!(create_tagger(says("PROJ-1"), environment())("x", "", &[]).await.as_deref(), Some("proj-1"));

                let result = create_result_writer(says("RESULT: Done."), environment())(&format!("TOO OLD{}", "b".repeat(6000)), &Language::En).await;
                assert_eq!(result.as_deref(), Some("Done."));
                assert!(last_asked().ends_with(&format!("<text>\n{}\n</text>\n\nRESULT: and the headline in English, or NONE when the text holds no result.", "b".repeat(6000))));
            })
            .await;
    }
}
