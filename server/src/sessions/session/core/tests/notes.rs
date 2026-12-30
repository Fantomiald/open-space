//! What a session is launched with and what it is told once, with a message.

use super::*;
use crate::i18n::st;

fn turn(context: &Context) {
    context.process(context.processes() - 1).feed("simple-turn");
}

/// a new conversation learns its rules from the system prompt, never from a note
#[tokio::test(start_paused = true)]
async fn a_new_conversation_learns_the_rules_from_its_system_prompt() {
    local(async {
        let context = Context::new();
        context.deps.shared_browser.set(true);
        context.send("bonjour");
        assert_eq!(context.process(0).sent(), ["bonjour"]);
        assert!(context.info().told_shared_browser);
    })
    .await;
}

/// a conversation started before it is told once, with its next plain message
#[tokio::test(start_paused = true)]
async fn an_older_conversation_is_told_once() {
    local(async {
        let context = Context::sent("bonjour");
        turn(&context);
        context.session.clone().close(None).await;
        context.deps.shared_browser.set(true);
        context.send("/kit:status");
        assert_eq!(context.process(1).last_sent(), "/kit:status");
        turn(&context);
        context.send("tu vois GTM ?");
        let told = context.process(1).last_sent();
        assert!(told.contains("navigateur partagé") && told.ends_with("tu vois GTM ?"), "{told}");
        turn(&context);
        context.send("merci");
        assert_eq!(context.process(1).last_sent(), "merci");
    })
    .await;
}

/// a conversation /clear starts is told again, with its next plain message
#[tokio::test(start_paused = true)]
async fn a_conversation_clear_starts_is_told_again() {
    local(async {
        let context = Context::new();
        context.deps.shared_browser.set(true);
        context.send("bonjour");
        let process = context.process(0);
        let turn_of = |conversation: &str| {
            process.emit(init(conversation));
            process.emit(result("ok"));
        };
        turn_of("s1");
        context.send("encore");
        assert_eq!(process.last_sent(), "encore", "the same conversation: its system prompt has the rules");
        turn_of("s1");
        context.send("/clear");
        turn_of("new-conversation");
        assert!(!context.info().told_shared_browser);
        context.send("tu vois GTM ?");
        let told = process.last_sent();
        assert!(told.contains("navigateur partagé") && told.ends_with("tu vois GTM ?"), "{told}");
        assert!(context.info().told_shared_browser);
    })
    .await;
}

/// a session without it is never told
#[tokio::test(start_paused = true)]
async fn a_session_without_it_is_never_told() {
    local(async {
        let context = Context::sent("bonjour");
        turn(&context);
        context.send("encore");
        assert_eq!(context.process(0).last_sent(), "encore");
        assert!(!context.info().told_shared_browser);
    })
    .await;
}

/// launches with them when the setting is on, and only then
#[tokio::test(start_paused = true)]
async fn launches_with_prompt_suggestions_when_on() {
    local(async {
        let off = Context::sent("bonjour");
        assert!(!off.process(0).launch.prompt_suggestions);
        let on = Context::new();
        on.deps.prompt_suggestions.set(true);
        on.send("bonjour");
        assert!(on.process(0).launch.prompt_suggestions);
    })
    .await;
}

/// leaves them out of an automaton's run, where nobody types
#[tokio::test(start_paused = true)]
async fn leaves_prompt_suggestions_out_of_a_run() {
    local(async {
        let context = Context::new();
        context.deps.prompt_suggestions.set(true);
        context.session.set().info.trigger = Some(serde_json::from_value(serde_json::json!({ "id": "abcdef1234", "name": "Nightly" })).unwrap());
        context.send("go");
        assert!(!context.process(0).launch.prompt_suggestions);
    })
    .await;
}

/// offers the message Claude Code predicts after a turn, until the next message is sent
#[tokio::test(start_paused = true)]
async fn offers_the_predicted_message() {
    local(async {
        let context = Context::sent("un slogan");
        context.process(0).feed("prompt-suggestion");
        assert_eq!(context.info().suggestion.as_deref(), Some("Vérifie la disponibilité du nom"));
        context.send("autre chose");
        assert!(context.info().suggestion.is_none());
    })
    .await;
}

/// drops a suggestion that comes once the user has already written again
#[tokio::test(start_paused = true)]
async fn drops_a_late_suggestion() {
    local(async {
        let context = Context::sent("un slogan");
        context.process(0).feed_part("prompt-suggestion", 0, Some(2));
        context.send("plus court");
        context.process(0).feed_part("prompt-suggestion", 2, None);
        assert!(context.info().suggestion.is_none());
    })
    .await;
}

/// what it left pending comes back in a few words with each plain message, until it says it is settled
#[tokio::test(start_paused = true)]
async fn is_reminded_of_what_it_left_pending() {
    local(async {
        let context = Context::sent("bonjour");
        turn(&context);
        context.session.set_pending(&json!(["Ton go pour commiter", "x".repeat(200)]));
        context.send("go");
        let told = context.process(0).last_sent();
        assert_eq!(told, format!("{}go", (st().prompt.still_pending)(&format!("Ton go pour commiter · {}", "x".repeat(80)))));
        turn(&context);
        context.send("/compact");
        assert_eq!(context.process(0).last_sent(), "/compact");
        turn(&context);
        context.session.set_pending(&json!([]));
        context.send("merci");
        assert_eq!(context.process(0).last_sent(), "merci");
    })
    .await;
}
