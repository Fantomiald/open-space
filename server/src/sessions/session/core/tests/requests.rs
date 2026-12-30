use serde_json::{Value, json};
use shared::types::{AttentionKind, OfficeEvent, PermissionDecision};

use super::*;

fn control_request_index() -> usize {
    fixture_lines("permission-allowed").iter().position(|line| line.contains("\"type\":\"control_request\"")).expect("the fixture asks")
}

fn to_permission() -> (Context, String) {
    let context = Context::sent("touch a file");
    context.process(0).feed_part("permission-allowed", 0, Some(control_request_index() + 1));
    let id = context.info().permissions[0].request_id.clone();
    (context, id)
}

fn gone(outcome: Result<(), String>) {
    assert!(outcome.expect_err("refused").contains("n’existe plus"));
}

/// enters perm on a control_request and counts it
#[tokio::test(start_paused = true)]
async fn enters_perm_on_a_control_request() {
    local(async {
        let (context, _) = to_permission();
        assert_eq!(context.state(), "perm");
        assert_eq!(*context.deps.attention.borrow(), [AttentionKind::Permission], "the user is told");
        let permissions = context.info().permissions;
        assert_eq!(permissions.iter().map(|prompt| prompt.tool.as_str()).collect::<Vec<_>>(), ["Bash"]);
        assert!(permissions[0].detail.contains("touch created-by-bureau.txt"));
    })
    .await;
}

/// answers yes: allow with the original input, back to work, then wait
#[tokio::test(start_paused = true)]
async fn answers_yes() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer(&id, &PermissionDecision::Allow).unwrap();
        let input = json!({ "command": "touch created-by-bureau.txt", "description": "Create empty file created-by-bureau.txt" });
        assert_eq!(*context.process(0).answers.borrow(), [json!({ "requestId": id, "answer": { "allow": true, "input": input, "updates": [] } })]);
        assert_eq!(context.state(), "work");
        assert!(context.info().permissions.is_empty());
        context.process(0).feed_part("permission-allowed", control_request_index() + 1, None);
        assert_eq!(context.state(), "wait");
        assert_eq!(context.states(), ["starting", "work", "perm", "work", "wait"]);
    })
    .await;
}

/// answers no
#[tokio::test(start_paused = true)]
async fn answers_no() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer(&id, &PermissionDecision::Deny).unwrap();
        assert_eq!(context.process(0).answers.borrow()[0]["answer"], json!({ "allow": false }));
        assert_eq!(context.state(), "work");
    })
    .await;
}

/// a word no page sends is not a yes
#[tokio::test(start_paused = true)]
async fn an_unknown_decision_is_a_no() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer(&id, &PermissionDecision::from("yes please")).unwrap();
        assert_eq!(context.process(0).answers.borrow()[0]["answer"], json!({ "allow": false }));
    })
    .await;
}

/// answers always: allow plus a rule scoped to the session
#[tokio::test(start_paused = true)]
async fn answers_always() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer(&id, &PermissionDecision::Always).unwrap();
        let answer = context.process(0).answers.borrow()[0]["answer"].clone();
        assert_eq!(answer["allow"], true);
        assert_eq!(
            answer["updates"],
            json!([{ "type": "addRules", "rules": [{ "toolName": "Bash", "ruleContent": "touch created-by-bureau.txt" }], "behavior": "allow", "destination": "session" }])
        );
    })
    .await;
}

/// rejects an answer to an unknown or already answered request
#[tokio::test(start_paused = true)]
async fn rejects_an_answer_to_an_unknown_request() {
    local(async {
        let (context, id) = to_permission();
        gone(context.session.answer("nope", &PermissionDecision::Allow));
        context.session.answer(&id, &PermissionDecision::Allow).unwrap();
        gone(context.session.answer(&id, &PermissionDecision::Allow));
    })
    .await;
}

/// cancels pending permissions at the end of the turn, so none can be answered afterwards
#[tokio::test(start_paused = true)]
async fn cancels_pending_permissions_at_the_end_of_the_turn() {
    local(async {
        let (context, id) = to_permission();
        context.process(0).emit(result("stopped"));
        assert_eq!(context.state(), "wait");
        assert!(context.info().permissions.is_empty());
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::AskDone { request_id, cancelled: Some(true), .. } if *request_id == id)));
        gone(context.session.answer(&id, &PermissionDecision::Allow));
    })
    .await;
}

/// a request withdrawn by Claude Code goes away, the session goes back to work
#[tokio::test(start_paused = true)]
async fn a_withdrawn_request_goes_away() {
    local(async {
        let (context, id) = to_permission();
        context.process(0).emit(json!({ "type": "control_cancel_request", "request_id": id }));
        assert!(context.info().permissions.is_empty());
        assert_eq!(context.state(), "work");
    })
    .await;
}

/// cancels pending permissions when the process dies
#[tokio::test(start_paused = true)]
async fn cancels_pending_permissions_when_the_process_dies() {
    local(async {
        let (context, _) = to_permission();
        context.process(0).exit(Some(1), None, "boom");
        assert_eq!(context.state(), "error");
        assert!(context.info().permissions.is_empty());
        assert_eq!(context.states().last().map(String::as_str), Some("error"));
    })
    .await;
}

fn questions() -> Value {
    json!([
        { "question": "Which colour?", "header": "Colour", "options": [{ "label": "Red", "description": "warm" }, { "label": "Blue", "description": "cold" }], "multiSelect": false },
        { "question": "Which sizes?", "header": "Sizes", "options": [{ "label": "S", "description": "" }, { "label": "M", "description": "" }], "multiSelect": true },
    ])
}

fn to_question() -> Context {
    let context = Context::sent("ask me");
    context.process(0).feed_part("simple-turn", 0, Some(3));
    context.process(0).emit(can_use_tool("q1", "AskUserQuestion", json!({ "questions": questions() })));
    context
}

fn answers(pairs: Value) -> Json {
    pairs.as_object().expect("an object").clone()
}

/// waits for the user with the questions and their options
#[tokio::test(start_paused = true)]
async fn waits_for_the_user_with_the_questions() {
    local(async {
        let context = to_question();
        assert_eq!(context.state(), "perm");
        assert_eq!(serde_json::to_value(&context.info().permissions[0].questions).unwrap(), questions());
        assert_eq!(*context.deps.attention.borrow(), [AttentionKind::Question]);
    })
    .await;
}

/// refuses a yes/no, and answers with the original input plus the answers of known questions
#[tokio::test(start_paused = true)]
async fn refuses_a_yes_or_no_to_questions() {
    local(async {
        let context = to_question();
        assert!(context.session.answer("q1", &PermissionDecision::Allow).unwrap_err().contains("pas un oui ou un non"));
        context.session.reply("q1", &answers(json!({ "Which colour?": "Blue", "Which sizes?": " S, M ", "Unknown?": "x" }))).unwrap();
        let input = json!({ "questions": questions(), "answers": { "Which colour?": "Blue", "Which sizes?": "S, M" } });
        assert_eq!(*context.process(0).answers.borrow(), [json!({ "requestId": "q1", "answer": { "allow": true, "input": input, "updates": [] } })]);
        assert_eq!(context.state(), "work");
        assert!(context.info().permissions.is_empty());
    })
    .await;
}

/// refuses empty answers and a reply to a yes/no request
#[tokio::test(start_paused = true)]
async fn refuses_empty_answers() {
    local(async {
        let context = to_question();
        assert!(context.session.reply("q1", &answers(json!({ "Which colour?": "  " }))).unwrap_err().contains("Choisis une réponse"));
        context.process(0).emit(can_use_tool("r1", "Bash", json!({ "command": "ls" })));
        assert!(context.session.reply("r1", &answers(json!({ "Which colour?": "Blue" }))).is_err());
    })
    .await;
}

fn to_elicitation(request: Value) -> Context {
    let context = Context::sent("delete the app");
    context.process(0).feed_part("simple-turn", 0, Some(3));
    let mut body = json!({ "subtype": "elicitation", "mcp_server_name": "coolify" });
    body.as_object_mut().unwrap().extend(request.as_object().unwrap().clone());
    context.process(0).emit(json!({ "type": "control_request", "request_id": "e1", "request": body }));
    context
}

/// asks a confirmation as a yes or no, and sends back accept or decline
#[tokio::test(start_paused = true)]
async fn asks_a_confirmation_as_a_yes_or_no() {
    local(async {
        let accepted = to_elicitation(json!({ "message": "Delete app hello-app?", "requested_schema": { "type": "object", "properties": {} } }));
        let prompt = accepted.info().permissions[0].clone();
        assert_eq!(accepted.state(), "perm");
        assert_eq!((prompt.tool.as_str(), prompt.detail.as_str(), prompt.questions, prompt.can_always), ("coolify", "Delete app hello-app?", None, false));
        accepted.session.answer("e1", &PermissionDecision::Allow).unwrap();
        assert_eq!(*accepted.process(0).elicitations.borrow(), [json!({ "requestId": "e1", "answer": { "action": "accept", "content": {} } })]);
        assert!(accepted.process(0).answers.borrow().is_empty());
        assert_eq!(accepted.state(), "work");

        let declined = to_elicitation(json!({ "message": "Delete?", "title": "Bash" }));
        let spoofed = declined.info().permissions[0].clone();
        assert_eq!((spoofed.tool.as_str(), spoofed.detail.as_str()), ("coolify", "Bash\nDelete?"));
        declined.session.answer("e1", &PermissionDecision::Deny).unwrap();
        assert_eq!(*declined.process(0).elicitations.borrow(), [json!({ "requestId": "e1", "answer": { "action": "decline" } })]);
    })
    .await;
}

/// asks a question per value, in the server order, and sends the answers typed by the schema
#[tokio::test(start_paused = true)]
async fn asks_a_question_per_value() {
    local(async {
        let context = to_elicitation(json!({
            "message": "Confirm the deletion",
            "requested_schema": { "type": "object", "properties": {
                "volumes": { "type": "boolean", "title": "Delete volumes" },
                "keep": { "type": "integer", "title": "Days kept", "description": "Before the backups go" },
                "reason": { "type": "string", "enum": ["test", "old"] },
            } },
            "property_order": ["reason", "volumes", "keep"],
        }));
        let prompt = context.info().permissions[0].clone();
        assert_eq!(prompt.declinable, Some(true));
        let asked = prompt.questions.unwrap();
        let shown: Vec<_> = asked.iter().map(|each| (each.question.as_str(), each.options.iter().map(|option| option.label.as_str()).collect::<Vec<_>>())).collect();
        assert_eq!(shown, [("reason", vec!["test", "old"]), ("Delete volumes", vec!["Oui", "Non"]), ("Days kept", vec![])]);
        assert_eq!(asked.iter().map(|each| each.hint.as_deref()).collect::<Vec<_>>(), [None, None, Some("Before the backups go")]);
        assert!(context.session.answer("e1", &PermissionDecision::Allow).unwrap_err().contains("pas un oui ou un non"));
        let wrong = json!({ "reason": "test", "Delete volumes": "Oui", "Days kept": "2.5" });
        assert!(context.session.reply("e1", &answers(wrong)).unwrap_err().contains("attend un nombre"));
        context.session.reply("e1", &answers(json!({ "reason": "test", "Delete volumes": "Non", "Days kept": " 7 " }))).unwrap();
        assert_eq!(
            *context.process(0).elicitations.borrow(),
            [json!({ "requestId": "e1", "answer": { "action": "accept", "content": { "reason": "test", "volumes": false, "keep": 7 } } })]
        );
        assert!(context.info().permissions.is_empty());
    })
    .await;
}

/// lets the user refuse the questions
#[tokio::test(start_paused = true)]
async fn lets_the_user_refuse_the_questions() {
    local(async {
        let context = to_elicitation(json!({ "message": "Name?", "requested_schema": { "type": "object", "properties": { "name": { "type": "string" } } } }));
        context.session.answer("e1", &PermissionDecision::Deny).unwrap();
        assert_eq!(*context.process(0).elicitations.borrow(), [json!({ "requestId": "e1", "answer": { "action": "decline" } })]);
    })
    .await;
}

fn asking(tool: &str, input: Value) -> Context {
    let context = Context::sent("go");
    context.process(0).emit(can_use_tool("r1", tool, input));
    context
}

fn whole_of(tool: &str, input: Value) -> (String, bool) {
    let whole = asking(tool, input).session.whole_request("r1").expect("a request waits");
    (whole.text, whole.whole)
}

fn project_file(context: &Context, name: &str) -> String {
    context.deps.dir.path().join("project-a").join(name).to_string_lossy().into_owned()
}

fn asked_of(context: &Context, tool: &str, input: Value) -> (String, bool) {
    context.send("go");
    context.process(0).emit(can_use_tool("r1", tool, input));
    let whole = context.session.whole_request("r1").expect("a request waits");
    (whole.text, whole.whole)
}

fn pretty(value: &Value) -> String {
    crate::base::json::stringify_pretty(value)
}

/// gives an MCP tool's input whole while the prompt stays short
#[tokio::test(start_paused = true)]
async fn gives_an_mcp_input_whole() {
    local(async {
        let input = json!({ "body": "x".repeat(3000) });
        let context = asking("mcp__mail__send", input.clone());
        let whole = context.session.whole_request("r1").unwrap();
        assert_eq!((whole.text, whole.whole), (pretty(&input), true));
        assert_eq!(context.info().permissions[0].detail.encode_utf16().count(), 1500);
    })
    .await;
}

/// gives a long command whole
#[tokio::test(start_paused = true)]
async fn gives_a_long_command_whole() {
    local(async {
        let command = format!("echo {}", "x".repeat(20_000));
        assert_eq!(whole_of("Bash", json!({ "command": command.clone() })), (command, true));
    })
    .await;
}

/// gives a command and an input as they were asked, never rewritten for reading
#[tokio::test(start_paused = true)]
async fn gives_a_command_as_asked() {
    local(async {
        let folder = project_file(&Context::new(), "");
        for command in ["rm -rf ./".to_owned(), "./deploy.sh".to_owned(), format!("cd /tmp && rm -rf {folder}/build"), format!("cd {folder} && printf \"a{}b\"", " ".repeat(30))] {
            assert_eq!(whole_of("Bash", json!({ "command": command.clone() })), (command, true));
        }
        let input = json!({ "path": "./", "root": folder });
        assert_eq!(whole_of("mcp__files__remove", input.clone()), (pretty(&input), true));
    })
    .await;
}

/// gives what a Write over a file changes
#[tokio::test(start_paused = true)]
async fn gives_what_a_write_changes() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "over.txt");
        std::fs::write(&file, "one\ntwo\n").unwrap();
        assert_eq!(asked_of(&context, "Write", json!({ "file_path": file, "content": "one\nTWO\n" })), (format!("{file}\n\n one\n-two\n+TWO"), true));
    })
    .await;
}

/// gives every line of a new file, after its path
#[tokio::test(start_paused = true)]
async fn gives_every_line_of_a_new_file() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "new-long.txt");
        let lines: Vec<String> = (0..1000).map(|index| if index == 700 { "y".repeat(900) } else { format!("line {index}") }).collect();
        let added: Vec<String> = lines.iter().map(|line| format!("+{line}")).collect();
        let content = format!("{}\n", lines.join("\n"));
        assert_eq!(asked_of(&context, "Write", json!({ "file_path": file, "content": content })), (format!("{file}\n\n{}", added.join("\n")), true));
    })
    .await;
}

/// says that an Edit replaces them all
#[tokio::test(start_paused = true)]
async fn says_that_an_edit_replaces_them_all() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "all.txt");
        std::fs::write(&file, "a\nfoo\nb\nfoo\n").unwrap();
        let input = json!({ "file_path": file, "old_string": "foo", "new_string": "bar", "replace_all": true });
        assert_eq!(asked_of(&context, "Edit", input), (format!("{file}\n\nreplace_all: true\n-foo\n+bar"), true));
    })
    .await;
}

/// marks where each further hunk starts
#[tokio::test(start_paused = true)]
async fn marks_where_each_further_hunk_starts() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "hunks.txt");
        std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
        let edits = json!([{ "old_string": "one", "new_string": "1" }, { "old_string": "three", "new_string": "3" }]);
        assert_eq!(asked_of(&context, "MultiEdit", json!({ "file_path": file, "edits": edits })), (format!("{file}\n\n-one\n+1\n@@ line 3 @@\n-three\n+3"), true));
    })
    .await;
}

/// gives the input of a change it has no diff of
#[tokio::test(start_paused = true)]
async fn gives_the_input_of_a_change_without_a_diff() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "book.ipynb");
        let rest = json!({ "cell_id": "c1", "new_source": format!("print(\"{}\")", "z".repeat(3000)) });
        let mut input = rest.clone();
        input.as_object_mut().unwrap().shift_insert(0, "notebook_path".to_owned(), json!(file));
        assert_eq!(asked_of(&context, "NotebookEdit", input), (format!("{file}\n\n{}", pretty(&rest)), true));
    })
    .await;
}

/// says it has not the whole of an edit that gives only a path
#[tokio::test(start_paused = true)]
async fn says_it_has_not_the_whole_of_an_edit() {
    local(async {
        let context = Context::new();
        let file = project_file(&context, "gone.txt");
        assert_eq!(asked_of(&context, "Edit", json!({ "file_path": file })), (file.clone(), false));
    })
    .await;
}

/// gives each file of an external agent's edit
#[tokio::test(start_paused = true)]
async fn gives_each_file_of_an_agents_edit() {
    local(async {
        let context = Context::new();
        let (made, changed) = (project_file(&context, "made.txt"), project_file(&context, "changed.txt"));
        std::fs::write(&changed, "a\nb\n").unwrap();
        let others = json!([{ "file_path": changed, "old_string": "a\nb\n", "new_string": "a\nc\n" }, { "file_path": format!("{made}.2"), "content": "yo\n" }]);
        let whole = asked_of(&context, "Write", json!({ "file_path": made, "content": "hi\n", "others": others }));
        assert_eq!(whole, (format!("{made}\n\n+hi\n\n{changed}\n\n a\n-b\n+c\n \n\n{made}.2\n\n+yo"), true));
    })
    .await;
}

/// has nothing for an answered request, an unknown one or an unknown session
#[tokio::test(start_paused = true)]
async fn has_nothing_for_an_answered_request() {
    local(async {
        let context = asking("Bash", json!({ "command": "ls" }));
        assert!(context.session.whole_request("nope").is_none());
        context.session.answer("r1", &PermissionDecision::Allow).unwrap();
        assert!(context.session.whole_request("r1").is_none());
    })
    .await;
}

/// leaves a question and an elicitation to their prompt, which is never cut
#[tokio::test(start_paused = true)]
async fn leaves_a_question_to_its_prompt() {
    local(async {
        let context = asking("AskUserQuestion", json!({ "questions": [{ "question": "Which?", "header": "h", "options": [{ "label": "a", "description": "" }] }] }));
        assert!(context.session.whole_request("r1").is_none());
        let other = asking("Bash", json!({ "command": "ls" }));
        other.process(0).emit(json!({ "type": "control_request", "request_id": "e1", "request": { "subtype": "elicitation", "mcp_server_name": "docker", "message": "Sure?" } }));
        assert!(other.session.whole_request("e1").is_none());
    })
    .await;
}

fn run(context: &Context) {
    context.session.set().info.trigger = Some(serde_json::from_value(json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap());
}

/// is refused on its own after the delay of the settings, for a trigger's run only
#[tokio::test(start_paused = true)]
async fn is_refused_after_the_delay_for_a_run_only() {
    local(async {
        let asked = |is_run: bool| {
            let context = Context::new();
            context.deps.run_permission_ms.set(30);
            if is_run {
                run(&context);
            }
            context.send("touch a file");
            context.process(0).feed_part("permission-allowed", 0, Some(control_request_index() + 1));
            context
        };
        let (nightly, plain) = (asked(true), asked(false));
        assert_eq!(nightly.state(), "perm");
        wait(60).await;
        assert_eq!(nightly.process(0).answers.borrow()[0]["answer"], json!({ "allow": false }));
        assert!(nightly.info().permissions.is_empty());
        assert!(nightly.events().iter().any(|ev| matches!(ev, OfficeEvent::Note { text } if text.contains("personne n’a répondu en"))));
        assert!(plain.process(0).answers.borrow().is_empty(), "a session of the user waits for the user");
        assert_eq!(plain.state(), "perm");
    })
    .await;
}

/// waits for the user when the delay is off
#[tokio::test(start_paused = true)]
async fn waits_for_the_user_when_the_delay_is_off() {
    local(async {
        let context = Context::new();
        run(&context);
        context.send("touch a file");
        context.process(0).feed_part("permission-allowed", 0, Some(control_request_index() + 1));
        wait(3_600_000).await;
        assert_eq!(context.state(), "perm");
        assert!(context.process(0).answers.borrow().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_command_that_leaves_the_sandbox_waits_for_a_yes() {
    local(async {
        let context = Context::new();
        let ask = || context.session.ask_command("os-secret run KEY -- git push", "/work/app", &["KEY".to_owned()]);
        assert!(ask().is_err(), "outside a turn");
        context.send("go");
        context.process(0).emit(init("s1"));
        for (decision, allowed) in [(PermissionDecision::Allow, true), (PermissionDecision::Deny, false)] {
            let asked = ask().ok().unwrap();
            assert_eq!(context.state(), "perm");
            let prompt = context.info().permissions[0].clone();
            assert_eq!((prompt.tool.as_str(), prompt.detail.as_str(), prompt.can_always), ("Bash", "os-secret run KEY -- git push", false));
            let reason = prompt.reason.unwrap();
            assert!(reason.contains("/work/app") && reason.contains("KEY"), "{reason}");
            context.session.answer(&prompt.request_id, &decision).unwrap();
            assert_eq!(asked.await, allowed);
            assert_eq!(context.state(), "work");
        }
        assert!(context.process(0).answers.borrow().is_empty(), "the agent itself asked nothing");
        drop(ask().ok().unwrap());
        assert!(context.info().permissions.is_empty(), "the command that asked is gone");
        let cut = ask().ok().unwrap();
        context.process(0).emit(result("done"));
        assert!(!cut.await);
    })
    .await;
}

/// a key box waits for the user, then gives the command the names given, or nothing when refused or when the turn ends
#[tokio::test(start_paused = true)]
async fn a_key_box_goes_on_with_the_names_given() {
    local(async {
        let context = Context::new();
        *context.deps.secrets.borrow_mut() = Some(vec!["API".to_owned()]);
        assert!(context.session.ask_secrets(vec!["API".to_owned()], "to call it", None).is_err(), "outside a turn");
        context.send("go");
        context.process(0).emit(init("s1"));
        let asked = context.session.ask_secrets(vec!["API".to_owned()], "to call it", None).ok().unwrap();
        assert_eq!(context.state(), "perm");
        let id = context.info().permissions[0].request_id.clone();
        context.session.secrets_given(&id).unwrap();
        assert_eq!(asked.await, Some(vec!["API".to_owned()]));
        assert_eq!(context.state(), "work");

        let refused = context.session.ask_secrets(vec!["API".to_owned()], "again", None).ok().unwrap();
        let id = context.info().permissions[0].request_id.clone();
        context.session.answer(&id, &PermissionDecision::Deny).unwrap();
        assert_eq!(refused.await, None);

        let cut = context.session.ask_secrets(vec!["API".to_owned()], "once more", None).ok().unwrap();
        context.process(0).emit(result("done"));
        assert_eq!(cut.await, None);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_no_says_why() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer_because(&id, &PermissionDecision::Deny, Some("Use the script".to_owned())).unwrap();
        assert_eq!(context.process(0).answers.borrow()[0]["answer"], json!({ "allow": false, "reason": "Use the script" }));
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::AskDone { allow: false, reason: Some(reason), .. } if reason == "Use the script")));
        assert_eq!((context.process(0).sent(), context.queued()), (vec!["touch a file".to_owned()], Vec::new()), "nothing more is sent");
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_yes_drops_the_reason() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer_because(&id, &PermissionDecision::Allow, Some("Use the script".to_owned())).unwrap();
        assert!(context.events().iter().any(|ev| matches!(ev, OfficeEvent::AskDone { allow: true, reason: None, .. })));
        assert!(context.queued().is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn another_agent_gets_the_reason_as_a_message() {
    local(async {
        let (context, id) = to_permission();
        context.session.set().info.provider = Some("codex".to_owned());
        context.session.answer_because(&id, &PermissionDecision::Deny, Some("Use the script".to_owned())).unwrap();
        assert_eq!(context.queued(), ["Use the script"]);
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn always_outlives_the_process() {
    local(async {
        let (context, id) = to_permission();
        let rule = "Bash(touch created-by-bureau.txt)";
        context.session.answer(&id, &PermissionDecision::Always).unwrap();
        assert_eq!(context.info().always_allowed, Some(vec![rule.to_owned()]));
        context.process(0).emit(result("done"));
        context.process(0).exit(Some(0), None, "");
        context.send("again");
        assert_eq!(context.process(1).launch.always_allowed, [rule]);
        context.process(1).emit(result("done"));
        context.session.forget_allowed("Bash(another)");
        assert!(context.process(1).alive.get(), "a rule it does not have changes nothing");
        context.session.forget_allowed(rule);
        assert_eq!(context.info().always_allowed, None);
        wait(100).await;
        assert!(!context.process(1).alive.get(), "a process keeps its rules: it has to go");
        context.send("once more");
        assert!(context.process(2).launch.always_allowed.is_empty());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn forgetting_a_rule_waits_for_the_turn() {
    local(async {
        let (context, id) = to_permission();
        context.session.answer(&id, &PermissionDecision::Always).unwrap();
        context.session.forget_allowed("Bash(touch created-by-bureau.txt)");
        assert!(context.process(0).alive.get());
        context.process(0).emit(result("done"));
        wait(100).await;
        assert!(!context.process(0).alive.get());
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_rule_escapes_its_parentheses() {
    local(async {
        let context = Context::sent("print");
        let mut asked = can_use_tool("r1", "Bash", json!({ "command": "echo (1)" }));
        asked["request"]["permission_suggestions"] =
            json!([{ "type": "addRules", "rules": [{ "toolName": "Bash", "ruleContent": "echo (1)" }], "behavior": "allow", "destination": "localSettings" }]);
        context.process(0).emit(asked);
        context.session.answer("r1", &PermissionDecision::Always).unwrap();
        assert_eq!(context.info().always_allowed, Some(vec!["Bash(echo \\(1\\))".to_owned()]));
    })
    .await;
}
