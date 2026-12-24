//! The usage limit and the other agents: who takes over, and the questions asked.

use serde_json::json;
use shared::accounts::providers::{LimitedSession, agents_at_limit};
use shared::types::{LimitDirection, Num, SubagentInfo};

use super::*;
use crate::i18n::st;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|&each| each.to_owned()).collect()
}

/// A server with these agents signed in.
fn ready(agents: &'static [&'static str]) -> impl FnOnce(&Deps) {
    move |deps| *deps.ready.borrow_mut() = words(agents)
}

fn both() -> impl FnOnce(&Deps) {
    ready(&["codex", "gemini"])
}

fn provider(server: &Server, id: &str) -> Option<String> {
    server.find(id).provider
}

fn origin(server: &Server, id: &str) -> Option<String> {
    server.find(id).limit_origin.map(|origin| origin.agent)
}

fn back_at(server: &Server, id: &str) -> f64 {
    server.find(id).limit_origin.and_then(|origin| origin.back_at).expect("a time to go back").0
}

async fn go(world: &World, server: &Server, text: &str) -> String {
    server.create(json!({ "cwd": world.a(), "text": text })).await
}

/// A session on this agent, not started.
async fn on(world: &World, server: &Server, agent: &str) -> String {
    server.create(json!({ "cwd": world.a(), "provider": agent })).await
}

/// automatic: the session goes on with the first agent ready, and back once the limit resets
#[tokio::test(start_paused = true)]
async fn goes_on_with_the_first_agent_and_back() {
    local(async {
        let world = World::new();
        let set = |deps: &Deps| {
            both()(deps);
            deps.provider_fallback.set(true);
            *deps.order.borrow_mut() = Some(words(&["gemini", "codex"]));
        };
        let first = world.server(NOW, set).await;
        let id = go(&world, &first, "go").await;
        first.hit(0);
        first.settle().await;
        assert_eq!(provider(&first, &id).as_deref(), Some("gemini"));
        assert_eq!(origin(&first, &id).as_deref(), Some("claude"));
        assert!(back_at(&first, &id) > NOW);
        assert_eq!(first.find(&id).paused_until, None);
        assert_eq!(first.questions(), []);
        first.agent_said(&id, "gemini went on");
        let at = back_at(&first, &id);
        first.stop().await;
        let second = world.server(at + 120_000.0, set).await;
        second.settle().await;
        assert_eq!(provider(&second, &id), None);
        assert_eq!(second.processes(), 0, "Gemini had finished: Claude waits for the next message");
        second.send(&id, "and now?");
        second.settle().await;
        assert!(second.process(0).launch.resume);
        assert!(second.process(0).sent()[0].starts_with("Pendant ton absence, Gemini a pris la suite"), "{:?}", second.process(0).sent());
        second.stop().await;
    })
    .await;
}

/// asked: one question for every session of the limit, the answer moves them all, a later one follows it
#[tokio::test(start_paused = true)]
async fn asks_one_question_for_every_session() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let one = go(&world, &server, "first").await;
        let two = go(&world, &server, "second").await;
        server.hit(0);
        server.hit(1);
        let question = server.question();
        assert_eq!(question.direction, LimitDirection::Away);
        assert_eq!(question.sessions, [one.clone(), two.clone()]);
        assert_eq!(provider(&server, &one), None, "nothing moves before the answer");
        assert!(server.answer(&question, "codex"));
        server.settle().await;
        assert_eq!([provider(&server, &one), provider(&server, &two)], [Some("codex".to_owned()), Some("codex".to_owned())]);
        assert_eq!(server.questions(), []);
        let three = go(&world, &server, "third").await;
        server.hit(server.processes() - 1);
        server.settle().await;
        assert_eq!(provider(&server, &three).as_deref(), Some("codex"));
        server.stop().await;
    })
    .await;
}

fn router(deps: &Deps) {
    *deps.accounts.borrow_mut() = Some(Rc::new(Accounts { ids: vec!["router"], paid: vec!["router"], ..Accounts::default() }));
}

/// an API-key account (OpenRouter) is offered too: chosen, the session goes on on it in Claude Code, its conversation kept
#[tokio::test(start_paused = true)]
async fn offers_an_api_key_account() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, router).await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        let question = server.question();
        assert_eq!(server.choices(&question, true), ["account:router", "wait"], "asked although no agent is ready");
        assert!(server.answer(&question, "account:router"));
        server.settle().await;
        assert_eq!(server.processes(), 2);
        assert_eq!(server.find(&id).account.as_deref(), Some("router"));
        assert!(server.process(1).launch.resume);
        assert_eq!(server.process(1).launch.env.get("CLAUDE_CONFIG_DIR").map(String::as_str), Some("/accounts/router"));
        assert_eq!(provider(&server, &id), None);
        server.stop().await;
    })
    .await;
}

/// an answer naming an account that is not an API-key one leaves the question open
#[tokio::test(start_paused = true)]
async fn refuses_an_account_it_does_not_offer() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        go(&world, &server, "go").await;
        server.hit(0);
        let question = server.question();
        assert!(!server.answer(&question, "account:taf"));
        assert_eq!(server.manager.open_limit_questions(), [question]);
        server.stop().await;
    })
    .await;
}

/// tells the phones once per question, however many sessions join it
#[tokio::test(start_paused = true)]
async fn tells_the_phones_once() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        go(&world, &server, "first").await;
        go(&world, &server, "second").await;
        server.hit(0);
        server.hit(1);
        let told: Vec<(LimitDirection, usize)> = server.deps.told.borrow().iter().map(|question| (question.direction.clone(), question.sessions.len())).collect();
        assert_eq!(told, [(LimitDirection::Away, 1)]);
        server.stop().await;
    })
    .await;
}

/// an agent at its own quota asks too: Claude or the other agent, saying which agent is out
#[tokio::test(start_paused = true)]
async fn an_agent_at_its_quota_asks_too() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let id = on(&world, &server, "codex").await;
        server.pause(&id);
        assert!(server.find(&id).paused_until.is_some());
        let question = server.question();
        assert_eq!(question.agent.as_deref(), Some("codex"));
        assert_eq!(server.choices(&question, false), ["claude", "gemini", "wait"]);
        assert!(server.answer(&question, "claude"));
        server.settle().await;
        assert_eq!(server.processes(), 1);
        assert_eq!(provider(&server, &id), None);
        assert_eq!(server.find(&id).paused_until, None);
        server.stop().await;
    })
    .await;
}

/// an agent at its own quota, automatic: the next agent of the order takes over, never itself
#[tokio::test(start_paused = true)]
async fn the_next_agent_takes_over_from_an_agent() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                both()(deps);
                deps.provider_fallback.set(true);
                *deps.default_provider.borrow_mut() = Some("codex".to_owned());
                *deps.order.borrow_mut() = Some(words(&["codex", "gemini"]));
            })
            .await;
        let id = on(&world, &server, "codex").await;
        server.pause(&id);
        server.settle().await;
        assert_eq!(provider(&server, &id).as_deref(), Some("gemini"));
        assert_eq!(origin(&server, &id).as_deref(), Some("codex"), "it goes back to Codex, not Claude");
        server.stop().await;
    })
    .await;
}

/// some of the sessions only: those go on, the others wait, and a later one asks again
#[tokio::test(start_paused = true)]
async fn moves_some_of_the_sessions_only() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let one = go(&world, &server, "first").await;
        let two = go(&world, &server, "second").await;
        server.hit(0);
        server.hit(1);
        let question = server.question();
        assert!(!server.manager.limit_answer(&question.id, "codex", Some(&words(&["nobody"]))));
        assert!(server.manager.limit_answer(&question.id, "codex", Some(std::slice::from_ref(&two))));
        server.settle().await;
        assert_eq!(provider(&server, &two).as_deref(), Some("codex"));
        assert_eq!(provider(&server, &one), None);
        assert!(server.find(&one).paused_until.is_some());
        assert_eq!(server.questions(), []);
        let three = go(&world, &server, "third").await;
        server.hit(server.processes() - 1);
        assert_eq!(server.question().sessions, [three]);
        server.stop().await;
    })
    .await;
}

/// nobody to take over: nothing is asked
#[tokio::test(start_paused = true)]
async fn asks_nothing_with_nobody_to_take_over() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, |_| {}).await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        assert!(server.find(&id).paused_until.is_some());
        assert_eq!(server.questions(), []);
        server.stop().await;
    })
    .await;
}

/// goes back to the agent it left, asked, even after another limit on the way
#[tokio::test(start_paused = true)]
async fn goes_back_to_the_agent_it_left() {
    local(async {
        let world = World::new();
        let agents = ready(&["codex", "gemini", "kimi"]);
        let first = world.server(NOW, agents).await;
        let id = on(&world, &first, "gemini").await;
        first.pause(&id);
        assert!(first.answer(&first.question(), "codex"));
        first.settle().await;
        first.pause(&id);
        let again = first.question();
        assert_eq!(again.agent.as_deref(), Some("codex"));
        assert_eq!(first.choices(&again, false), ["claude", "kimi", "wait"], "Gemini is still at its limit");
        assert!(first.answer(&again, "kimi"));
        first.settle().await;
        assert_eq!(origin(&first, &id).as_deref(), Some("gemini"));
        first.agent_said(&id, "ok");
        let at = back_at(&first, &id);
        first.stop().await;

        let late = world.server(at + 120_000.0, ready(&["codex", "kimi"])).await;
        late.settle().await;
        assert_eq!(late.questions(), [], "Gemini is not signed in: not asked yet");
        assert!(late.find(&id).limit_origin.is_some_and(|origin| origin.back_at.is_some()));
        // signed in again: asked at the next look, a minute later at most
        *late.deps.ready.borrow_mut() = words(&["codex", "gemini", "kimi"]);
        late.pass(61_000.0).await;
        let back = late.question();
        assert_eq!(back.direction, LimitDirection::Back);
        assert_eq!(back.agent.as_deref(), Some("gemini"));
        assert_eq!(late.choices(&back, false), ["gemini", "stay"]);
        assert!(late.manager.limit_words(&back).title.starts_with("Gemini est de retour"));
        assert!(!late.answer(&back, "codex"), "only where it came from");
        assert!(late.answer(&back, "gemini"));
        assert_eq!(provider(&late, &id).as_deref(), Some("gemini"));
        assert_eq!(late.find(&id).limit_origin, None);
        late.stop().await;
    })
    .await;
}

/// staying from its own banner drops the offer for that session alone
#[tokio::test(start_paused = true)]
async fn staying_from_its_banner_drops_the_offer() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        assert!(server.answer(&server.question(), "codex"));
        server.settle().await;
        assert_eq!(server.manager.switch_by_hand(&id, "codex"), Ok(true));
        assert_eq!(provider(&server, &id).as_deref(), Some("codex"));
        assert_eq!(server.find(&id).limit_origin, None);
        assert_eq!(server.manager.switch_by_hand(&id, "opencode"), Ok(false), "not signed in");
        server.stop().await;
    })
    .await;
}

/// wait keeps the sessions paused
#[tokio::test(start_paused = true)]
async fn waiting_keeps_the_sessions_paused() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        assert!(server.answer(&server.question(), "wait"));
        server.settle().await;
        assert_eq!(provider(&server, &id), None);
        assert!(server.find(&id).paused_until.is_some());
        server.stop().await;
    })
    .await;
}

/// back asked: stay keeps them on the agent with no more offer
#[tokio::test(start_paused = true)]
async fn stay_keeps_them_on_the_agent() {
    local(async {
        let world = World::new();
        let first = world.server(NOW, both()).await;
        let id = go(&world, &first, "go").await;
        first.hit(0);
        assert!(first.answer(&first.question(), "codex"));
        first.settle().await;
        first.agent_said(&id, "ok");
        let at = back_at(&first, &id);
        first.stop().await;
        let second = world.server(at + 120_000.0, both()).await;
        let back = second.question();
        assert_eq!(back.direction, LimitDirection::Back);
        assert_eq!(back.sessions, std::slice::from_ref(&id));
        assert!(second.answer(&back, "stay"));
        assert_eq!(provider(&second, &id).as_deref(), Some("codex"));
        assert_eq!(second.find(&id).limit_origin, None);
        second.stop().await;
    })
    .await;
}

/// restart keeps the question
#[tokio::test(start_paused = true)]
async fn a_restart_keeps_the_question() {
    local(async {
        let world = World::new();
        let first = world.server(NOW, both()).await;
        go(&world, &first, "go").await;
        first.hit(0);
        let question = first.question();
        first.stop().await;
        let second = world.server(NOW, both()).await;
        assert_eq!(second.manager.open_limit_questions(), [question]);
        second.stop().await;
    })
    .await;
}

/// untrusted sessions never join
#[tokio::test(start_paused = true)]
async fn untrusted_sessions_never_join() {
    local(async {
        let world = World::new();
        let session = json!({ "id": "u-1", "name": "Iris", "cwd": world.a(), "state": "wait", "model": "", "turns": 1, "resumable": true, "untrusted": true });
        world.stored(json!({ "sessions": [session] }));
        let server = world.server(NOW, both()).await;
        server.send("u-1", "go");
        server.hit(0);
        assert!(server.find("u-1").paused_until.is_some());
        assert_eq!(server.questions(), []);
        server.stop().await;
    })
    .await;
}

/// a limit answer naming an agent at its own limit is refused, and works again once its session goes on
#[tokio::test(start_paused = true)]
async fn refuses_an_agent_at_its_own_limit() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let on_codex = on(&world, &server, "codex").await;
        server.pause(&on_codex);
        go(&world, &server, "go").await;
        server.hit(0);
        let question = server.questions().into_iter().find(|each| each.agent.is_none()).expect("Claude's question");
        assert!(!server.answer(&question, "codex"));
        assert!(server.manager.open_limit_questions().iter().any(|each| each.id == question.id), "still open");
        assert_eq!(server.manager.resume_now(&on_codex), Ok(()));
        let info = server.find(&on_codex);
        let limited = LimitedSession {
            provider: info.provider.as_deref(),
            paused_until: info.paused_until,
            limit_origin: info.limit_origin.as_ref(),
            agent_limits: info.agent_limits.as_ref(),
        };
        assert!(agents_at_limit(&[limited], NOW).is_empty());
        assert!(server.answer(&question, "codex"));
        server.stop().await;
    })
    .await;
}

/// a limit answer naming an agent that is not ready, or Claude when Claude Code is missing, is refused
#[tokio::test(start_paused = true)]
async fn refuses_who_cannot_take_over() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                both()(deps);
                deps.claude.set(false);
            })
            .await;
        let id = on(&world, &server, "codex").await;
        server.pause(&id);
        let question = server.question();
        assert_eq!(server.choices(&question, false), ["gemini", "wait"], "no Claude without Claude Code");
        assert!(!server.answer(&question, "claude"));
        *server.deps.ready.borrow_mut() = words(&["codex"]);
        assert!(!server.answer(&question, "gemini"));
        assert_eq!(server.manager.open_limit_questions(), [question]);
        server.stop().await;
    })
    .await;
}

/// an agent at its own limit is never taken again before its reset: from Claude to Codex to Gemini, then the session stays paused
#[tokio::test(start_paused = true)]
async fn never_takes_an_agent_again_before_its_reset() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                both()(deps);
                deps.provider_fallback.set(true);
                *deps.order.borrow_mut() = Some(words(&["codex", "gemini"]));
            })
            .await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        server.settle().await;
        assert_eq!(provider(&server, &id).as_deref(), Some("codex"));
        server.pause(&id);
        server.settle().await;
        assert_eq!(provider(&server, &id).as_deref(), Some("gemini"));
        server.pause(&id);
        server.settle().await;
        assert_eq!(provider(&server, &id).as_deref(), Some("gemini"), "Codex has not reset yet, nor has Claude");
        assert_eq!(server.processes(), 1);
        let info = server.find(&id);
        assert!(info.paused_until.is_some());
        let limited = LimitedSession {
            provider: info.provider.as_deref(),
            paused_until: info.paused_until,
            limit_origin: info.limit_origin.as_ref(),
            agent_limits: info.agent_limits.as_ref(),
        };
        let mut held = agents_at_limit(&[limited], NOW);
        held.sort();
        assert_eq!(held, ["codex", "gemini"], "the page sees both from the session");
        server.stop().await;
    })
    .await;
}

fn second(paid: bool) -> Rc<Accounts> {
    Rc::new(Accounts { ids: vec!["second"], paid: if paid { vec!["second"] } else { Vec::new() }, ..Accounts::default() })
}

/// follows one order for accounts and agents: Claude, then Codex, then the second Claude account
#[tokio::test(start_paused = true)]
async fn follows_one_order_for_accounts_and_agents() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                ready(&["codex"])(deps);
                *deps.accounts.borrow_mut() = Some(second(false));
                deps.account_fallback.set(true);
                deps.provider_fallback.set(true);
                *deps.order.borrow_mut() = Some(words(&["claude", "codex", "account:second"]));
            })
            .await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        server.settle().await;
        assert_eq!(provider(&server, &id).as_deref(), Some("codex"));
        assert_eq!(server.find(&id).account, None);
        server.pause(&id);
        server.settle().await;
        assert_eq!(provider(&server, &id), None);
        assert_eq!(server.find(&id).account.as_deref(), Some("second"));
        assert_eq!(server.process(server.processes() - 1).launch.env.get("CLAUDE_CONFIG_DIR").map(String::as_str), Some("/accounts/second"));
        server.stop().await;
    })
    .await;
}

/// goes on an account paid per use only once the user put it in the order, and never for a run
#[tokio::test(start_paused = true)]
async fn goes_on_a_paid_account_only_when_in_the_order() {
    local(async {
        for (order, run, account) in [(&["claude"][..], false, None), (&["claude", "account:second"][..], false, Some("second")), (&["claude", "account:second"][..], true, None)] {
            let world = World::new();
            let server = world
                .server(NOW, |deps| {
                    *deps.accounts.borrow_mut() = Some(second(true));
                    deps.account_fallback.set(true);
                    *deps.order.borrow_mut() = Some(words(order));
                })
                .await;
            let trigger = run.then(|| serde_json::from_value(json!({ "id": "t1", "name": "Nightly" })).expect("a trigger"));
            let id = server.create_as(json!({ "cwd": world.a(), "text": "go" }), Started { trigger, ..Started::default() }).await;
            server.hit(0);
            server.settle().await;
            assert_eq!(server.find(&id).account.as_deref(), account, "{order:?}, a run: {run}");
            server.stop().await;
        }
    })
    .await;
}

/// a limit question offers the other subscription when moving on its own is off
#[tokio::test(start_paused = true)]
async fn offers_the_other_subscription() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                ready(&["codex"])(deps);
                *deps.accounts.borrow_mut() = Some(second(false));
            })
            .await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        let question = server.question();
        assert!(server.choices(&question, true).contains(&"account:second".to_owned()));
        assert!(!server.choices(&question, false).contains(&"account:second".to_owned()));
        assert!(server.answer(&question, "account:second"));
        server.settle().await;
        assert_eq!(server.processes(), 2);
        assert_eq!(server.find(&id).account.as_deref(), Some("second"));
        server.stop().await;
    })
    .await;
}

/// a limit question answered after its session went back to Claude leaves it there
#[tokio::test(start_paused = true)]
async fn a_late_answer_leaves_a_session_that_went_back() {
    local(async {
        let world = World::new();
        let first = world.server(NOW, both()).await;
        let id = go(&world, &first, "go").await;
        first.hit(0);
        assert!(first.answer(&first.question(), "codex"));
        first.settle().await;
        let at = back_at(&first, &id);
        // Codex's own limit, which resets long after Claude's
        first.pause_until(&id, at + 2.0 * HOUR);
        let codex_out = first.question();
        assert_eq!(codex_out.agent.as_deref(), Some("codex"));
        first.stop().await;
        let second = world.server(at + 120_000.0, both()).await;
        let back = second.manager.open_limit_questions().into_iter().find(|question| question.direction == LimitDirection::Back).expect("asked to go back");
        assert!(second.answer(&back, "claude"));
        second.settle().await;
        assert_eq!(provider(&second, &id), None);
        second.answer(&codex_out, "gemini");
        second.settle().await;
        assert_eq!(second.find(&id).pending_switch, None);
        assert_eq!(provider(&second, &id), None);
        second.stop().await;
    })
    .await;
}

/// A question whose sessions have all moved on goes away, and the page is told.
#[tokio::test(start_paused = true)]
async fn a_session_that_resumes_leaves_the_question() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let id = go(&world, &server, "go").await;
        server.hit(0);
        assert_eq!(server.questions().len(), 1);
        assert_eq!(server.manager.resume_now(&id), Ok(()));
        assert_eq!(server.questions(), []);
        assert_eq!(server.manager.resume_now("gone"), Err(st().sessions.not_found.to_owned()));
        server.stop().await;
    })
    .await;
}

/// A trigger's run waits for the reset: nobody is asked for it.
#[tokio::test(start_paused = true)]
async fn a_run_asks_nobody() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, both()).await;
        let trigger = serde_json::from_value(json!({ "id": "t1", "name": "Nightly" })).expect("a trigger");
        let id = server.create_as(json!({ "cwd": world.a(), "text": "go" }), Started { trigger: Some(trigger), ..Started::default() }).await;
        let busy = SubagentInfo { id: "task-1".to_owned(), name: "Ada".to_owned(), r#type: "general-purpose".to_owned(), task: None };
        server.manager.session(&id).expect("the session is there").set().info.subagents.push(busy);
        server.hit(0);
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)));
        assert_eq!(server.questions(), []);
        server.stop().await;
    })
    .await;
}
