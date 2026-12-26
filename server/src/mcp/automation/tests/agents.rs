//! The agents of the library, the roles, and the tools of the user's bots.

use serde_json::json;

use super::*;
use crate::mcp::server::tools_for;

/// lets a messenger's agent follow, mute or unfollow a session, and nothing else
#[tokio::test]
async fn lets_a_bot_follow_a_session() {
    let (api, server) = made();
    assert_eq!(ok(&server, &bot(), "follow_session", json!({ "sessionId": "s5", "mode": "mute" })).await, "mute");
    assert_eq!(refused(&server, &bot(), "follow_session", json!({ "sessionId": "s5", "mode": "loud" })).await, said().no_mode);
    assert_eq!(refused(&server, &bot(), "follow_session", json!({ "sessionId": "nope", "mode": "mute" })).await, (said().no_session)("nope"));
    refused(&server, &s1(), "follow_session", json!({ "sessionId": "s5", "mode": "follow" })).await;
    assert_eq!(*api.done.borrow(), ["follow bot00001 s5 mute"]);
}

/// lets a session or the external program write a text to the user's chat, never a messenger's agent
#[tokio::test]
async fn lets_a_session_write_to_the_chat() {
    let (api, server) = made();
    let given = |caller: Caller| tools_for(&caller, &[], false, &[], Default::default()).iter().any(|tool| tool["name"] == "notify");
    assert!(given(s1()) && given(EXTERNAL) && !given(bot()));
    ok(&server, &s1(), "notify", json!({ "text": "  Which branch?  " })).await;
    refused(&server, &s1(), "notify", json!({ "text": " " })).await;
    refused(&server, &bot(), "notify", json!({ "text": "hi" })).await;
    let sent = ok(&server, &EXTERNAL, "notify", json!({ "text": "  Build is green  " })).await;
    assert!(!sent.contains("reply"), "no reply comes back to the external program: {sent}");
    refused(&server, &EXTERNAL, "notify", json!({ "text": " " })).await;
    assert_eq!(*api.done.borrow(), ["notify bot00001 s1 Which branch?", "notify bot00001 - Build is green"]);
    api.bots.borrow_mut().clear();
    assert_eq!(refused(&server, &s1(), "notify", json!({ "text": "hi" })).await, said().no_bot);
}

/// lets a messenger's agent change its own model, and no one else
#[tokio::test]
async fn lets_a_bot_change_its_own_model() {
    let (api, server) = made();
    ok(&server, &bot(), "set_model", json!({ "model": "opus" })).await;
    refused(&server, &bot(), "set_model", json!({ "model": "gpt-5" })).await;
    refused(&server, &bot(), "set_model", json!({})).await;
    refused(&server, &s1(), "set_model", json!({ "model": "sonnet" })).await;
    refused(&server, &EXTERNAL, "set_model", json!({ "model": "sonnet" })).await;
    assert_eq!(*api.done.borrow(), ["model bot00001 opus"]);
}

#[tokio::test]
async fn adds_agents_to_the_library_and_lists_them_and_the_roles() {
    let (api, server) = made();
    let asked = json!({ "name": "Domo", "role": "Designer", "prompt": "Start from real apps.", "model": "bad model!", "skills": ["/kit:design", "bad skill!"] });
    assert!(ok(&server, &s1(), "create_agent", asked).await.contains(r#""id": "a1""#));
    let made_one = api.agents.borrow()[0].agent.clone();
    assert_eq!(
        (made_one.name.as_str(), made_one.role.as_str(), made_one.prompt.as_str(), made_one.model.as_str(), made_one.skills.clone()),
        ("Domo", "Designer", "Start from real apps.", "", vec!["kit:design".to_owned()])
    );
    refused(&server, &s1(), "create_agent", json!({ "name": " " })).await;
    let listed = parsed(&ok(&server, &s1(), "list_agents", json!({})).await);
    assert_eq!(listed, json!([{ "id": "a1", "name": "Domo", "role": "Designer", "model": "", "skills": ["kit:design"], "preset": false }]));
    assert!(ok(&server, &s1(), "list_roles", json!({})).await.contains("home-automation"));
    ok(&server, &s1(), "list_roles", json!({ "cwd": "/work/other" })).await;
    let asked: Vec<String> = api.done.borrow().iter().filter(|line| line.starts_with("roles")).cloned().collect();
    assert_eq!(asked, ["roles /work/app", "roles /work/other"]);
}
