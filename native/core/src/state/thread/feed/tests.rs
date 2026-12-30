//! The cases of `src/state/logic.test.ts` about the thread.

use serde_json::{Value, json};

use super::*;
use crate::protocol::PlanStatus;
use crate::words;

fn logged(seq: u64, ev: Value) -> Logged {
    serde_json::from_value(json!({ "seq": seq, "at": seq * 1000, "ev": ev })).expect("an event")
}

fn log_of(events: &[Value]) -> Vec<Logged> {
    events.iter().enumerate().map(|(i, ev)| logged(i as u64 + 1, ev.clone())).collect()
}

fn built(events: &[Value]) -> Feed {
    let mut feed = Feed::default();
    for event in &log_of(events) {
        feed.push(event);
    }
    feed
}

fn name(item: &Item) -> &'static str {
    match item.kind {
        Kind::User { .. } => "user",
        Kind::Assistant { .. } => "assistant",
        Kind::Tool(_) => "tool",
        Kind::Subagent(_) => "subagent",
        Kind::Permission(_) => "permission",
        Kind::Peer { .. } => "peer",
        Kind::Turn { .. } => "turn",
        Kind::Notice(_) => "notice",
        Kind::Branch { .. } => "branch",
        Kind::Files { .. } => "files",
        Kind::Artifact { .. } => "artifact",
        Kind::Shell(_) => "shell",
        Kind::Rewound { .. } => "rewound",
        Kind::Forked { .. } => "forked",
    }
}

fn names(feed: &Feed) -> Vec<&'static str> {
    feed.items().iter().map(name).collect()
}

/// The entries of a tab, as `threadOf` names them.
fn entries(feed: &Feed, agent: Option<&str>, detailed: bool) -> Vec<&'static str> {
    thread_of(feed.items(), agent, detailed)
        .iter()
        .map(|row| match row {
            Row::Item(at) => name(&feed.items()[*at]),
            Row::Tools(_) => "tools",
            Row::Action(at) => match &feed.items()[*at].kind {
                Kind::Tool(call) if call.diff.is_some() => "diff",
                _ => "action",
            },
            Row::Pictures(_) => "pictures",
        })
        .collect()
}

fn subagent(item: &Item) -> &Subagent {
    match &item.kind {
        Kind::Subagent(card) => card,
        other => panic!("not a sub-agent: {other:?}"),
    }
}

fn say(text: &str) -> Value {
    json!({ "k": "say", "who": "chef", "text": text })
}

fn start(text: &str) -> Value {
    json!({ "k": "start", "text": text })
}

fn end() -> Value {
    json!({ "k": "end", "ok": true, "text": "", "ms": 1 })
}

fn act(who: &str, id: &str, tool: &str, detail: &str) -> Value {
    json!({ "k": "act", "who": who, "id": id, "tool": tool, "detail": detail })
}

fn done(id: &str, ok: bool) -> Value {
    json!({ "k": "act_done", "who": "chef", "id": id, "ok": ok })
}

/// shows the note, not the handed-over conversation as a message of the user
#[test]
fn a_handoff_shows_its_note_not_the_thread_handed_over() {
    let feed = built(&[
        json!({ "k": "note", "text": "Codex prend la suite." }),
        json!({ "k": "start", "text": "(Conversation transmise à Codex)", "handoff": true }),
        json!({ "k": "say", "who": "chef", "text": "ok", "provider": "codex" }),
        end(),
    ]);
    assert!(!names(&feed).contains(&"user"));
    assert!(names(&feed).contains(&"assistant"));
}

fn hire(id: &str) -> Value {
    json!({ "k": "hire", "id": id, "type": "image", "name": "Codex", "task": "un phare", "prompt": "un phare", "worker": "codex" })
}

fn picture(name: &str, run: Option<&str>) -> Value {
    let mut generated = json!({ "by": "codex", "prompt": "un phare", "width": 1200, "height": 500 });
    if let Some(run) = run {
        generated["run"] = json!(run);
    }
    json!({ "k": "files", "who": "chef", "caption": "Générée par Codex", "generated": generated, "files": [{ "title": name, "stored": name, "image": true, "size": 9 }] })
}

/// takes the place of its run: one entry, without the call that asked for it nor its report
#[test]
fn a_generated_picture_takes_the_place_of_its_run() {
    let feed = built(&[
        act("chef", "t0", "ToolSearch", "select:mcp__open-space__generate_image"),
        done("t0", true),
        act("chef", "t1", "mcp__open-space__generate_image", "generate image"),
        hire("w1"),
        done("t1", true),
        picture("p.png", Some("w1")),
        json!({ "k": "report", "who": "w1", "text": "Rapport de Codex (image): …" }),
        json!({ "k": "leave", "who": "w1", "ok": true, "tokens": 0, "tools": 1, "ms": 5 }),
        json!({ "k": "start", "text": "Rapport de Codex (image): …", "quiet": true }),
        say("Voilà le phare."),
    ]);
    assert_eq!(entries(&feed, None, false), ["pictures", "assistant"]);
    let run = &thread_of(feed.items(), None, false)[0];
    let Row::Pictures(runs) = run else { panic!("{run:?}") };
    let pictures: Vec<&str> = subagent(&feed.items()[runs[0]]).image.as_ref().unwrap().pictures.iter().map(|drawn| drawn.file.title.as_str()).collect();
    assert_eq!(pictures, ["p.png"]);
}

/// gathers runs in a row, keeps a call that failed, and shows alone a picture made outside a run
#[test]
fn runs_in_a_row_are_gathered_and_a_picture_outside_a_run_shows_alone() {
    let feed = built(&[hire("w1"), hire("w2"), picture("own.png", None), act("chef", "t1", "mcp__open-space__generate_image", "generate image"), done("t1", false)]);
    assert_eq!(entries(&feed, None, false), ["pictures", "files", "tools"]);
    assert!(matches!(&thread_of(feed.items(), None, false)[0], Row::Pictures(runs) if runs.len() == 2));
}

/// follows who draws from one agent to the next, and why each gave up
#[test]
fn who_draws_is_followed_from_one_agent_to_the_next() {
    let limit = json!({ "by": "codex", "cause": "limit", "reason": "HTTP 429" });
    let refusal = json!({ "by": "gemini", "cause": "noImage", "reason": "Je ne dessine pas ça." });
    let mut events = vec![
        hire("w1"),
        act("w1", "a1", "Image generation", ""),
        json!({ "k": "say", "who": "w1", "text": "Gemini prend le relais.", "renamed": "Gemini", "relay": { "to": "gemini", "failure": limit } }),
    ];
    let relayed = built(&events);
    let card = subagent(&relayed.items()[0]);
    let run = card.image.as_ref().unwrap();
    assert_eq!((card.name.as_str(), run.by.as_str(), run.drawing), ("Gemini", "gemini", false));
    assert_eq!(run.failures.iter().map(|failure| failure.reason.as_str()).collect::<Vec<_>>(), ["HTTP 429"]);
    let signed: Vec<Option<&str>> =
        relayed.items().iter().filter_map(|item| if let Kind::Assistant { author, .. } = &item.kind { Some(author.as_deref()) } else { None }).collect();
    assert_eq!(signed, [Some("Codex")], "the handover is signed by the one before");
    events.push(json!({ "k": "leave", "who": "w1", "ok": false, "tokens": 0, "tools": 1, "ms": 5, "failure": refusal }));
    let over = built(&events);
    let card = subagent(&over.items()[0]);
    assert_eq!(card.status, SubagentStatus::Failed);
    assert_eq!(card.image.as_ref().unwrap().failures.iter().map(|failure| failure.by.as_str()).collect::<Vec<_>>(), ["codex", "gemini"]);
}

/// gives the image runs Escape stops first, never a review nor a task
#[test]
fn only_the_image_runs_are_stopped_first() {
    let session: Session = serde_json::from_value(json!({ "workers": [
        { "id": "w1", "name": "Codex", "worker": "codex", "since": 1, "kind": "image" },
        { "id": "w2", "name": "Codex", "worker": "codex", "since": 1, "kind": "task" },
        { "id": "w3", "name": "Codex", "worker": "codex", "since": 1, "kind": "image" },
    ] }))
    .unwrap();
    assert_eq!(running_drawings(&session), ["w1", "w3"]);
    assert!(running_drawings(&Session::default()).is_empty());
}

/// lists the "!" commands started and not ended yet
#[test]
fn the_shell_commands_still_running_are_listed() {
    let events = log_of(&[
        json!({ "k": "shell", "id": "a", "command": "ls" }),
        json!({ "k": "shell", "id": "b", "command": "npm run dev" }),
        json!({ "k": "shell_done", "id": "a", "code": 0, "output": "", "ms": 5 }),
    ]);
    assert_eq!(running_shells(&events), ["b"]);
}

fn whole() -> Feed {
    built(&[
        start("/kit:new"),
        say("On y va."),
        json!({ "k": "plan", "items": [{ "text": "a", "status": "in_progress" }] }),
        json!({ "k": "hire", "id": "t1", "type": "x", "name": "Bob", "task": "look", "prompt": "" }),
        act("t1", "c1", "Read", "/a"),
        json!({ "k": "act_done", "who": "t1", "id": "c1", "ok": true }),
        json!({ "k": "report", "who": "t1", "text": "found" }),
        json!({ "k": "leave", "who": "t1", "ok": true, "tokens": 1, "tools": 1, "ms": 1 }),
        json!({ "k": "ask", "who": "chef", "requestId": "r1", "tool": "Bash", "detail": "touch x", "canAlways": true }),
        json!({ "k": "ask_done", "requestId": "r1", "allow": false }),
        json!({ "k": "error", "message": "boom" }),
        json!({ "k": "state", "state": "closed", "reason": "Closed by the user." }),
        json!({ "k": "state", "state": "work" }),
        json!({ "k": "end", "ok": true, "text": "done", "ms": 1500 }),
    ])
}

/// builds the thread in order, updating tools, sub-agents and permissions in place
#[test]
fn the_thread_is_built_in_order_and_updated_in_place() {
    let feed = whole();
    assert_eq!(names(&feed), ["user", "assistant", "subagent", "tool", "permission", "notice", "notice", "turn"]);
    let Kind::Tool(call) = &feed.items()[3].kind else { panic!() };
    assert_eq!((call.ok, call.author.as_deref()), (Some(true), Some("look")));
    let card = subagent(&feed.items()[2]);
    assert_eq!((card.status, card.report.as_str()), (SubagentStatus::Done, "found"));
    assert!(matches!(&feed.items()[4].kind, Kind::Permission(asked) if asked.status == PermissionStatus::Denied));
}

/// shows the conversation without the sub-agents' work, each sub-agent in its own thread, and gathers tool calls in a row
#[test]
fn each_agent_has_its_tab_and_calls_in_a_row_are_gathered() {
    let feed = whole();
    assert_eq!(entries(&feed, None, false), ["user", "assistant", "subagent", "permission", "notice", "notice", "turn"]);
    let bob = thread_of(feed.items(), Some("t1"), false);
    assert!(matches!(&bob[..], [Row::Tools(calls)] if calls.len() == 1), "{bob:?}");
}

/// shows a call waiting for the user's go or refused only by its permission line, and the call again once allowed
#[test]
fn a_call_waiting_or_refused_shows_only_its_permission_line() {
    let asked = |allow: Option<bool>| {
        let mut events = vec![
            start("go"),
            act("chef", "c9", "Bash", "ls -la"),
            json!({ "k": "ask", "who": "chef", "requestId": "r9", "tool": "Bash", "detail": "ls -la", "canAlways": false, "callId": "c9" }),
        ];
        if let Some(allow) = allow {
            events.extend([json!({ "k": "ask_done", "requestId": "r9", "allow": allow }), done("c9", allow)]);
        }
        built(&events)
    };
    assert_eq!(entries(&asked(None), None, false), ["user", "permission"]);
    assert_eq!(entries(&asked(Some(false)), None, false), ["user", "permission"]);
    assert_eq!(entries(&asked(Some(false)), None, true), ["user", "permission"]);
    assert_eq!(entries(&asked(Some(true)), None, false), ["user", "tools", "permission"]);
}

/// keeps the latest plan apart from the thread
#[test]
fn the_latest_plan_is_kept_apart() {
    assert_eq!(whole().plan(), [PlanItem { text: "a".into(), status: PlanStatus::InProgress }]);
}

/// puts a message from another session at the top of the turn it started, though it comes with its end
#[test]
fn a_message_from_another_session_heads_its_turn() {
    let feed = built(&[
        start("Salut"),
        say("Salut !"),
        end(),
        json!({ "k": "init", "model": "m" }),
        act("chef", "c1", "SendMessage", "→ Margot: ça va"),
        say("Je lui ai répondu."),
        json!({ "k": "peer", "from": "Margot", "text": "Comment tu vas ?" }),
        end(),
    ]);
    assert_eq!(names(&feed), ["user", "assistant", "turn", "peer", "tool", "assistant", "turn"]);
    assert_eq!(entries(&feed, None, false), ["user", "assistant", "turn", "peer", "tools", "assistant", "turn"]);
}

/// knows the turn under way, when it started and what the session does in it; its word stays the same once it is over
#[test]
fn the_turn_under_way_is_known() {
    let mut events = vec![start("one"), say("done"), end(), json!({ "k": "state", "state": "starting" }), start("two"), act("chef", "c1", "Bash", "npm test")];
    let feed = built(&events);
    assert_eq!(current_turn(feed.items(), None), Some(Turn { start_id: 5, at: 5000.0 }));
    assert_eq!(turn_phase(feed.items()), Some("Bash"));
    events.extend([done("c1", true), end()]);
    let over = built(&events);
    assert_eq!(current_turn(over.items(), None), None);
    assert_eq!(turn_phase(over.items()), None, "thinking");
    let turns: Vec<u64> = over.items().iter().filter_map(|item| if let Kind::Turn { start_id, .. } = item.kind { Some(start_id) } else { None }).collect();
    assert_eq!(turns, [1, 5], "the turn remembers its first event");
    let words = ["a", "b"];
    assert_eq!(turn_word(5, &words), turn_word(5, &words));
    assert_eq!(turn_word(5, &words), Some(&"b"));
}

fn artifact(who: &str, title: &str, url: &str, stored: Option<&str>) -> Value {
    json!({ "k": "artifact", "who": who, "title": title, "url": url, "stored": stored })
}

fn pages(feed: &Feed, session: &str) -> Vec<(String, String, Option<String>)> {
    published_pages(feed.items(), session).into_iter().map(|page| (page.url, page.title, page.copy)).collect()
}

/// lists the pages published on claude.ai once each, the latest first, with the title of their last publish
#[test]
fn published_pages_are_listed_once_the_latest_first() {
    let feed = built(&[
        artifact("chef", "Plan", "https://claude.ai/artifact/a", None),
        artifact("t1", "Report", "https://claude.ai/artifact/b", None),
        artifact("chef", "Plan v2", "https://claude.ai/artifact/a", Some("f00.html")),
    ]);
    assert_eq!(
        pages(&feed, ""),
        [("https://claude.ai/artifact/a".into(), "Plan v2".into(), Some("/attachments/f00.html".into())), ("https://claude.ai/artifact/b".into(), "Report".into(), None)]
    );
    // a page of a machine: its single stored copy, fetched through this computer
    assert_eq!(pages(&feed, "abcd1234_s1")[0].2.as_deref(), Some("/machines/abcd1234/attachments/f00.html"));
    assert_eq!(page_copy(Some("f00.site"), Some("f00.html"), "abcd1234_s1").as_deref(), Some("/machines/abcd1234/attachments/f00.html"));
    assert_eq!(page_copy(Some("f00.site"), Some("f00.html"), "s1").as_deref(), Some("/pages/f00/"));
}

/// lists the claude.ai pages the messages link to, and the last one the user sent or the session published
#[test]
fn linked_pages_are_listed_and_the_last_one_is_found() {
    let feed = built(&[
        start("look at https://claude.ai/artifact/shared1 please"),
        say("Published: https://claude.ai/artifact/a"),
        artifact("chef", "Plan", "https://claude.ai/artifact/a", None),
        start("and https://claude.ai/artifact/shared2"),
    ]);
    let listed: Vec<(String, String)> = pages(&feed, "").into_iter().map(|(url, title, _)| (url, title)).collect();
    assert_eq!(
        listed,
        [
            ("https://claude.ai/artifact/shared2".into(), String::new()),
            ("https://claude.ai/artifact/a".into(), "Plan".into()),
            ("https://claude.ai/artifact/shared1".into(), String::new())
        ]
    );
    assert_eq!(last_new_page(feed.items()).map(|(_, url)| url).as_deref(), Some("https://claude.ai/artifact/shared2"));
    assert_eq!(last_new_page(&feed.items()[..3]).map(|(_, url)| url).as_deref(), Some("https://claude.ai/artifact/a"), "a page the session published");
}

/// counts a turn from when the session got to work, not from a compaction done while it was idle
#[test]
fn a_turn_after_an_idle_compaction_starts_when_the_session_got_to_work() {
    let feed = built(&[start("one"), end(), json!({ "k": "compact", "auto": true, "before": 90_000, "after": 9_000, "idle": true }), start("two")]);
    assert_eq!(current_turn(feed.items(), Some(4000.0)), Some(Turn { start_id: 3, at: 4000.0 }));
    assert_eq!(current_turn(feed.items(), Some(1000.0)), Some(Turn { start_id: 3, at: 3000.0 }), "a turn that follows another without a pause keeps its own start");
}

/// shows a command run with "!" with its output once it ended, outside the turns
#[test]
fn a_shell_command_shows_its_output_outside_the_turns() {
    let feed =
        built(&[json!({ "k": "shell", "id": "s1", "command": "git status" }), start("hi"), json!({ "k": "shell_done", "id": "s1", "code": 0, "output": "clean", "ms": 40 })]);
    let first = &feed.items()[0];
    let ran = Shell { shell_id: "s1".into(), command: "git status".into(), output: "clean".into(), code: Some(0), done: true, ms: 40.0, by_user: false };
    assert_eq!((first.id, first.at, &first.kind), (1, 1000.0, &Kind::Shell(ran)));
    assert_eq!(current_turn(feed.items(), None), Some(Turn { start_id: 2, at: 2000.0 }), "the turn starts with the message, not the command");
    let stopped =
        built(&[json!({ "k": "shell", "id": "s2", "command": "npm run dev" }), json!({ "k": "shell_done", "id": "s2", "code": null, "output": "", "ms": 900, "byUser": true })]);
    assert!(matches!(&stopped.items()[0].kind, Kind::Shell(shell) if shell.by_user && shell.done && shell.code.is_none()));
}

fn notice(item: &Item) -> String {
    match &item.kind {
        Kind::Notice(notice) => notice.text(),
        other => panic!("not a notice: {other:?}"),
    }
}

/// tells a compaction in the thread
#[test]
fn a_compaction_is_told() {
    let feed = built(&[json!({ "k": "compact", "auto": false, "before": 29998, "after": 5250 })]);
    assert_eq!(feed.items().len(), 1);
    assert_eq!(notice(&feed.items()[0]), "Conversation compactée: 30\u{a0}k → 5,3\u{a0}k jetons");
    // worded when it is shown, so it follows the language
    words::follow(Some("en"));
    assert_ne!(notice(&feed.items()[0]), "Conversation compactée: 30\u{a0}k → 5,3\u{a0}k jetons");
    words::follow(Some("fr"));
}

/// empties the thread on a new conversation (/clear), leaving its notice and what comes after
#[test]
fn a_new_conversation_empties_the_thread() {
    let feed = built(&[
        start("Corrige le test"),
        say("Corrigé."),
        json!({ "k": "plan", "items": [{ "text": "Corriger le test", "status": "completed" }] }),
        json!({ "k": "end", "ok": true, "text": "Corrigé.", "ms": 1200 }),
        start("/clear"),
        json!({ "k": "cleared" }),
        end(),
        start("On repart de zéro"),
    ]);
    assert_eq!(names(&feed), ["notice", "turn", "user"]);
    assert_eq!(notice(&feed.items()[0]), "Nouvelle conversation: l’agent repart de zéro (/clear).");
    assert!(feed.plan().is_empty(), "the plan went with the old conversation");
}

/// keeps the sub-agents’ hand-backs of older logs out of the conversation
#[test]
fn hand_backs_of_older_logs_are_left_out() {
    let feed = built(&[json!({ "k": "peer", "from": "general-purpose", "text": "[Subagent hand-back] The text below is the final report…" })]);
    assert!(feed.items().is_empty());
}

/// shows a message another session sent through Snowkite as that session's, never as the user's
#[test]
fn another_sessions_message_is_not_the_users() {
    let feed = built(&[json!({ "k": "start", "text": "ready?", "sender": { "id": "s2", "name": "Margot" } })]);
    assert!(matches!(&feed.items()[0].kind, Kind::Peer { from, text, subagent: None } if from == "Margot" && text == "ready?"));
}

/// names a sub-agent’s message after the sub-agent, and folds its report under its card
#[test]
fn a_sub_agents_message_bears_its_name() {
    let feed = built(&[
        json!({ "k": "hire", "id": "task1", "type": "general-purpose", "name": "Mila", "task": "Tableau", "prompt": "go" }),
        json!({ "k": "peer", "from": "general-purpose", "text": "Done: server side.", "subagent": "task1" }),
        json!({ "k": "report", "who": "task1", "text": "All done." }),
    ]);
    let writer = feed.items().iter().find_map(|item| if let Kind::Peer { subagent, .. } = &item.kind { subagent.clone() } else { None });
    assert_eq!(writer, Some(("task1".into(), "Mila".into())));
    assert_eq!(feed.items().iter().find_map(|item| if let Kind::Subagent(card) = &item.kind { Some(card.report.as_str()) } else { None }), Some("All done."));
}

/// survives an empty log and events about unknown sub-agents
#[test]
fn an_empty_log_and_unknown_sub_agents_are_survived() {
    let empty = Feed::default();
    assert!(empty.items().is_empty() && empty.plan().is_empty());
    let feed = built(&[json!({ "k": "report", "who": "ghost", "text": "x" }), done("nope", true)]);
    assert!(feed.items().is_empty());
    // a sub-agent never announced is still named as one
    let said = built(&[json!({ "k": "say", "who": "ghost", "text": "boo" })]);
    assert!(matches!(&said.items()[0].kind, Kind::Assistant { author, .. } if author_name(author.as_deref()) == Some("Sous-agent")));
}

fn answers() -> Feed {
    built(&[
        start("salut"),
        say("premier"),
        json!({ "k": "hire", "id": "a1", "type": "x", "name": "Bob", "task": "look" }),
        json!({ "k": "say", "who": "a1", "text": "du sous-agent" }),
        say("second"),
    ])
}

/// copies the session’s own answers from the end, not a sub-agent’s
#[test]
fn the_sessions_own_answers_are_copied_from_the_end() {
    let feed = answers();
    assert_eq!(answer_from_end(feed.items(), 1), Some("second"));
    assert_eq!(answer_from_end(feed.items(), 2), Some("premier"));
    assert_eq!(answer_from_end(feed.items(), 3), None);
}

/// exports the messages and the answers, each with its time
#[test]
fn the_conversation_is_exported_as_markdown() {
    let feed = answers();
    let heading = Heading { name: "Iris", folder: "~/app", you: "Toi", clock: &|_| "14:02".into() };
    assert_eq!(conversation_markdown(feed.items(), &heading), "# Iris\n\n~/app\n\n**Toi** · 14:02\n\nsalut\n\n**Iris** · 14:02\n\npremier\n\n**Iris** · 14:02\n\nsecond\n");
}

/// are named as Claude Code names them, an MCP server’s tool included
#[test]
fn a_tools_name_is_written_as_claude_code_does() {
    assert_eq!(action_name("Bash"), "Bash");
    assert_eq!(action_name("mcp__claude-in-chrome__navigate"), "claude-in-chrome - navigate (MCP)");
    assert_eq!(action_name("mcp__nothing"), "mcp__nothing");
}

#[test]
fn the_events_of_the_feed_say_which_item_changed_first() {
    let mut feed = Feed::default();
    let log =
        log_of(&[start("go"), act("chef", "1", "Read", "a"), say("x"), done("1", true), json!({ "k": "init", "model": "m" }), json!({ "k": "peer", "from": "M", "text": "hi" })]);
    let changed: Vec<Option<usize>> = log.iter().map(|event| feed.push(event)).collect();
    assert_eq!(changed, [Some(0), Some(1), Some(2), Some(1), None, Some(1)]);
    // the message came before them: the calls are found where they are now
    feed.push(&logged(7, done("1", false)));
    assert!(matches!(&feed.items()[2].kind, Kind::Tool(call) if call.ok == Some(false)));
}

/// The calls of `src/state/edit-diff.test.ts`: a file read, a file changed, a command run.
fn worked() -> Feed {
    built(&[
        start("go"),
        act("chef", "r1", "Read", "cart.js"),
        act("chef", "e1", "Edit", "cart.js"),
        json!({ "k": "diff", "who": "chef", "id": "e1", "diff": { "path": "cart.js", "created": false, "added": 1, "removed": 1, "hunks": [{ "oldStart": 2, "newStart": 2, "lines": ["-a", "+b"] }] } }),
        done("e1", true),
        act("chef", "b1", "Bash", "npm test"),
        json!({ "k": "act_done", "who": "chef", "id": "b1", "ok": true, "output": { "lines": ["ok 1", "ok 2"], "total": 2 } }),
    ])
}

/// each stand on its own when detailed, the changed file with its diff, the others with what they gave back
#[test]
fn detailed_actions_each_stand_on_their_own() {
    let feed = worked();
    assert_eq!(entries(&feed, None, true), ["user", "action", "diff", "action"]);
    let rows = thread_of(feed.items(), None, true);
    let call = |row: &Row| match row {
        Row::Action(at) => match &feed.items()[*at].kind {
            Kind::Tool(call) => call.clone(),
            other => panic!("not a call: {other:?}"),
        },
        other => panic!("not an action: {other:?}"),
    };
    assert_eq!(call(&rows[2]).diff.expect("a diff").path, "cart.js");
    assert_eq!(call(&rows[3]).output.expect("what it gave back").total, 2);
}

/// stay in one run when not detailed
#[test]
fn actions_stay_in_one_run_when_not_detailed() {
    assert_eq!(entries(&worked(), None, false), ["user", "tools"]);
}

/// numbers the cards of a title and folds the older ones
#[test]
fn a_result_card_made_again_folds_the_one_before() {
    let card = |title: &str| json!({ "k": "files", "who": "chef", "files": [], "result": { "title": title, "labels": [], "checks": [] } });
    let sent = json!({ "k": "files", "who": "chef", "files": [{ "title": "a.txt" }] });
    let mut feed = built(&[card("Export button"), sent, card("Login"), card("Other")]);
    // told from the first that changed: it is drawn again
    assert_eq!(feed.push(&logged(5, card("export BUTTON"))), Some(0));
    assert_eq!(feed.push(&logged(6, card("New"))), Some(5));
    let seen: Vec<_> = feed
        .items()
        .iter()
        .map(|item| match &item.kind {
            Kind::Files { result, .. } => result.as_ref().map(|card| (card.0.title.as_str(), card.1.version, card.1.replaced)),
            _ => panic!("no files"),
        })
        .collect();
    assert_eq!(seen, [Some(("Export button", 1, true)), None, Some(("Login", 1, false)), Some(("Other", 1, false)), Some(("export BUTTON", 2, false)), Some(("New", 1, false))]);
}

/// leaves out the calls that make the card, one refused too: the agent does it again or answers without
#[test]
fn the_call_that_shows_a_result_is_its_card_and_nothing_else() {
    let events = [
        act("chef", "t0", "ToolSearch", "select:mcp__open-space__show_result"),
        act("chef", "t1", "mcp__open-space__show_result", "Export button"),
        done("t1", true),
        json!({ "k": "files", "who": "chef", "files": [], "result": { "title": "Export button" } }),
        act("w1", "t2", "mcp__open-space__show_result", "of an agent"),
        act("chef", "t3", "ToolSearch", "show_result and others"),
    ];
    let feed = built(&events);
    assert_eq!(entries(&feed, None, false), ["files", "tools"]);
    assert_eq!(entries(&feed, None, true), ["files", "action"], "only another search is a call of its own");
    assert_eq!(entries(&feed, Some("w1"), false), ["tools"], "its own thread says what it did");
    let refused = built(&[act("chef", "t1", "mcp__open-space__show_result", "Export button"), json!({ "k": "act_done", "who": "chef", "id": "t1", "ok": false })]);
    assert!(entries(&refused, None, false).is_empty() && entries(&refused, None, true).is_empty());
}

#[test]
fn a_new_session_from_a_message_says_which_it_goes_on_from() {
    let feed = built(&[json!({ "k": "forked", "from": "s0", "name": "Iris" }), json!({ "k": "start", "text": "on" }), json!({ "k": "peer", "from": "M", "text": "hi" })]);
    let said: Vec<String> = feed.items().iter().map(|item| format!("{:?}", item.kind)).collect();
    assert_eq!(said[0], r#"Forked { from: "s0", name: "Iris" }"#);
    assert_eq!(names(&feed)[1..], ["user", "peer"], "a turn starts after it");
}
