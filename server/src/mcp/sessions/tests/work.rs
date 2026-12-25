//! Pull requests, external agents and images.

use serde_json::{Value, json};

use super::*;
use crate::mcp::server::{DelegateRequest, tools_for};

fn hire(api: &FakeApi, clis: &[&str]) {
    *api.workers.borrow_mut() = clis.iter().map(|cli| serde_json::from_value(json!(cli)).unwrap()).collect();
}

fn delegated(api: &FakeApi) -> Vec<(String, DelegateRequest)> {
    api.delegated.borrow().clone()
}

fn asked(worker: &str, kind: &str, task: &str, model: Option<&str>, scope: crate::agents::acp::types::WorkerScope) -> DelegateRequest {
    DelegateRequest {
        worker: serde_json::from_value(json!(worker)).unwrap(),
        kind: serde_json::from_value(json!(kind)).unwrap(),
        task: task.into(),
        model: model.map(str::to_owned),
        scope,
    }
}

/// lets a session link its pull requests by address or number, watched unless told not to, and nobody else
#[tokio::test]
async fn links_and_watches_pull_requests() {
    let (api, server) = made();
    assert!(!tools_for(&EXTERNAL, &[], false, &[], Default::default()).iter().any(|tool| tool["name"].as_str().unwrap().contains("pull_request")));
    ok(&server, &s1(), "link_pull_request", json!({ "number": "#12" })).await;
    ok(&server, &s1(), "link_pull_request", json!({ "url": " https://github.com/acme/app/pull/12 ", "watch": false })).await;
    let forges = &crate::i18n::st().forges;
    for wrong in [json!({}), json!({ "number": 0 }), json!({ "number": 1.5 }), json!({ "number": "x" })] {
        assert_eq!(refused(&server, &s1(), "link_pull_request", wrong).await, forges.no_target);
    }
    refused(&server, &EXTERNAL, "link_pull_request", json!({ "number": 12 })).await;
    ok(&server, &s1(), "watch_pull_request", json!({ "url": "https://github.com/acme/app/pull/13" })).await;
    assert_eq!(refused(&server, &s1(), "watch_pull_request", json!({})).await, forges.not_apull_request);
    assert_eq!(refused(&server, &s1(), "unwatch_pull_request", json!({ "url": "https://github.com/acme/app/pull/13" })).await, forges.not_linked);
    assert_eq!(
        done(&api),
        [
            "link s1 Number(12) true",
            r#"link s1 Url("https://github.com/acme/app/pull/12") false"#,
            "watch s1 https://github.com/acme/app/pull/13 true",
            r#"link s1 Url("https://github.com/acme/app/pull/13") true"#,
            "watch s1 https://github.com/acme/app/pull/13 false",
        ]
    );
    // already linked: watched without reading the forge again, and unwatched
    assert_eq!(answer(&server, &s1(), "watch_pull_request", json!({ "url": "https://github.com/acme/app/pull/12" })).await["watched"], true);
    assert_eq!(ok(&server, &s1(), "unwatch_pull_request", json!({ "url": "https://github.com/acme/app/pull/12" })).await, forges.unwatched);
    assert!(!done(&api).iter().any(|line| line.starts_with("link s1 Url(\"https://github.com/acme/app/pull/12\") true")));
}

/// delegates for the calling session, a review of the uncommitted changes by default
#[tokio::test]
async fn delegates_for_the_calling_session() {
    use crate::agents::acp::types::WorkerScope;
    let (api, server) = made();
    refused(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "review", "task": "x" })).await;
    hire(&api, &["codex"]);
    assert_eq!(answer(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "review", "task": "x" })).await, json!({ "id": "w1", "name": "Bob" }));
    assert_eq!(delegated(&api), [("s1".to_owned(), asked("codex", "review", "x", None, WorkerScope::Uncommitted))]);
    assert_eq!(refused(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "review", "task": "refused" })).await, "Too many workers.");
    refused(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "deploy", "task": "x" })).await;
    assert_eq!(delegated(&api).len(), 2);

    let words = &crate::i18n::st().workers.refuse;
    let refusals = [
        (json!({ "worker": "claude", "kind": "review", "task": "x" }), words.worker.to_owned()),
        (json!({ "worker": "codex", "kind": "image", "task": "x" }), words.kind.to_owned()),
        (json!({ "worker": "codex", "kind": "task", "task": " " }), words.task.to_owned()),
        (json!({ "worker": "codex", "kind": "task", "task": "x", "model": "--yolo" }), words.model.to_owned()),
        (json!({ "worker": "codex", "kind": "review", "task": "x", "scope": "all" }), words.scope.to_owned()),
        (json!({ "worker": "codex", "kind": "review", "task": "x", "scope": { "base": "--upload-pack=x" } }), (words.r#ref)("--upload-pack=x")),
        (json!({ "worker": "codex", "kind": "review", "task": "x", "scope": { "commit": "a..b" } }), (words.r#ref)("a..b")),
    ];
    for (args, why) in refusals {
        assert_eq!(refused(&server, &s1(), "delegate", args.clone()).await, why, "{args}");
    }
    assert_eq!(delegated(&api).len(), 2);
    ok(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "task", "task": " fix ", "model": " o4 ", "scope": { "base": "origin/main" } })).await;
    ok(&server, &s1(), "delegate", json!({ "worker": "codex", "kind": "review", "task": "x", "scope": { "commit": "abc123" } })).await;
    assert_eq!(delegated(&api)[2].1, asked("codex", "task", "fix", Some("o4"), WorkerScope::Base("origin/main".into())));
    assert_eq!(delegated(&api)[3].1.scope, WorkerScope::Commit("abc123".into()));
}

/// lists and stops the session workers, an unknown one an error
#[tokio::test]
async fn lists_and_stops_workers() {
    let (api, server) = made();
    hire(&api, &["codex"]);
    assert_eq!(answer(&server, &s1(), "list_workers", json!({})).await[0]["name"], "Bob");
    assert_eq!(ok(&server, &s1(), "stop_worker", json!({ "id": "w1" })).await, "stopped");
    assert_eq!(refused(&server, &s1(), "stop_worker", json!({ "id": "nope" })).await, (crate::i18n::st().workers.refuse.no_worker)("nope"));
}

/// hands the image to the first agent that draws for the calling session, and refuses an empty prompt or a bad model
#[tokio::test]
async fn hands_the_image_to_an_agent_that_draws() {
    let (api, server) = made();
    hire(&api, &["kimi"]);
    refused(&server, &s1(), "generate_image", json!({ "prompt": "un carré bleu" })).await;
    hire(&api, &["kimi", "codex", "gemini"]);
    refused(&server, &s1(), "generate_image", json!({ "prompt": "  " })).await;
    refused(&server, &s1(), "generate_image", json!({ "prompt": "x", "model": "--yolo" })).await;
    ok(&server, &s1(), "generate_image", json!({ "prompt": " un carré bleu ", "model": "gpt-5.5" })).await;
    let drawn = asked("gemini", "image", "un carré bleu", Some("gpt-5.5"), crate::agents::acp::types::WorkerScope::Uncommitted);
    assert_eq!(delegated(&api), [("s1".to_owned(), drawn)]);
    refused(&server, &EXTERNAL, "generate_image", json!({ "prompt": "x" })).await;
}

/// runs a tool not listed as before, with the same refusals
#[tokio::test]
async fn runs_an_unlisted_tool_the_same() {
    let (api, server) = among(vec![json!({ "id": "s1", "provider": "opencode" })]);
    ok(&server, &s1(), "list_sessions", json!({})).await;
    refused(&server, &s1(), "answer_permission", json!({ "sessionId": "s1", "requestId": "r1", "decision": "allow" })).await;
    refused(&server, &s1(), "switch_browser", json!({ "browser": "shared", "reason": "x" })).await;
    refused(&server, &s1(), "create_trigger", json!({ "name": "Push", "prompt": "Go", "kind": "cron", "allowedTools": ["Bash(git push *)"] })).await;
    let value: Value = Value::from(done(&api));
    assert_eq!(value, json!([]));
}
