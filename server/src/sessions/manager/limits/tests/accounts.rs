//! The Claude accounts.

use std::cell::RefCell;
use std::collections::HashSet;

use serde_json::json;
use shared::accounts::api::{counts_at_end, parse_account_api};
use shared::accounts::usage::cost_of;
use shared::types::{BackgroundTask, Num, OfficeEvent, Quota, QuotaWindow, SessionState, SubagentInfo, Tokens};

use super::*;
use crate::i18n::st;
use crate::settings::accounts::Accounts as Kept;

fn two(set: impl FnOnce(&mut Accounts)) -> Rc<Accounts> {
    let mut accounts = Accounts { ids: vec!["taf"], ..Accounts::default() };
    set(&mut accounts);
    Rc::new(accounts)
}

fn with(accounts: Rc<Accounts>, fallback: bool) -> impl FnOnce(&Deps) {
    move |deps| {
        *deps.accounts.borrow_mut() = Some(accounts);
        deps.account_fallback.set(fallback);
    }
}

fn folder(server: &Server, index: usize) -> Option<String> {
    server.process(index).launch.env.get("CLAUDE_CONFIG_DIR").cloned()
}

fn account(server: &Server, id: &str) -> Option<String> {
    server.find(id).account
}

fn taf() -> Option<String> {
    Some("taf".to_owned())
}

/// starts a session on its account, the default one when none is asked, and keeps each account's usage apart
#[tokio::test(start_paused = true)]
async fn starts_a_session_on_its_account() {
    local(async {
        let world = World::new();
        let server = world
            .server(RESET - HOUR, |deps| {
                *deps.accounts.borrow_mut() = Some(two(|_| {}));
                *deps.default_account.borrow_mut() = "taf".to_owned();
            })
            .await;
        let on_default = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        let on_main = server.create(json!({ "cwd": world.a(), "text": "go", "account": "" })).await;
        assert_eq!(account(&server, &on_default), taf());
        assert_eq!(account(&server, &on_main), None);
        assert_eq!(folder(&server, 0).as_deref(), Some("/accounts/taf"));
        assert_eq!(folder(&server, 1), None);
        server.hit(0);
        assert!(server.manager.quota_of("taf").is_some());
        assert_eq!(server.manager.quota_of(""), None, "the main account did not report anything");
        server.stop().await;
    })
    .await;
}

/// moves a waiting session to another account: its process is released and the next message starts on it
#[tokio::test(start_paused = true)]
async fn moves_a_waiting_session_to_another_account() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.process(0).feed("simple-turn");
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        assert_eq!(account(&server, &id), taf());
        assert!(server.manager.account_changed(&id), "its process runs on the other one: it is to be released");
        // what the release on a change of account does, when it has not already
        server.manager.release(&id);
        server.settle().await;
        assert!(!server.process(0).alive.get());
        server.send(&id, "again");
        wait(100).await;
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert!(server.process(1).launch.resume, "the conversation goes on");
        assert_eq!(server.manager.set_account(&id, "nobody", false), Ok(false));
        server.stop().await;
    })
    .await;
}

fn stored_quota(world: &World, quota: Value) {
    world.stored(json!({ "quota": quota }));
}

/// starts new sessions on another account when the default one is at its limit, if the setting is on
#[tokio::test(start_paused = true)]
async fn starts_new_sessions_on_another_account_at_the_limit() {
    local(async {
        let world = World::new();
        stored_quota(&world, json!({ "fiveHour": 0.95, "resetsAt": RESET, "windows": [] }));
        let server = world.server(RESET - HOUR, with(two(|_| {}), true)).await;
        let spare = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        assert_eq!(account(&server, &spare), taf());
        let asked = server.create(json!({ "cwd": world.a(), "text": "go", "account": "" })).await;
        assert_eq!(account(&server, &asked), None, "an account asked for is kept");
        server.deps.account_fallback.set(false);
        let off = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        assert_eq!(account(&server, &off), None);
        server.stop().await;
    })
    .await;
}

/// a default account with only the week (Max Ultra) at its limit sends new sessions to another account
#[tokio::test(start_paused = true)]
async fn a_week_at_its_limit_sends_new_sessions_elsewhere() {
    local(async {
        let world = World::new();
        stored_quota(&world, json!({ "fiveHour": null, "resetsAt": null, "windows": [{ "name": "seven_day", "utilization": 0.95, "resetsAt": RESET / 1000.0 }] }));
        let server = world.server(RESET - HOUR, with(two(|_| {}), true)).await;
        let week = QuotaWindow { name: "seven_day".to_owned(), utilization: Num(0.95), resets_at: Some(Num(RESET / 1000.0)) };
        assert_eq!(server.manager.quota(), Some(Quota { five_hour: None, resets_at: None, windows: vec![week], seen_at: None }), "kept until its week resets");
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        assert_eq!(account(&server, &id), taf());
        server.stop().await;
    })
    .await;
}

/// a session stopped by the usage limit goes on at once on another signed-in account, the conversation kept
#[tokio::test(start_paused = true)]
async fn goes_on_at_once_on_another_account() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        assert_eq!(server.processes(), 2);
        assert_eq!(account(&server, &id), taf());
        assert_eq!(server.find(&id).paused_until, None);
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert!(server.process(1).sent()[0].starts_with("La limite est repartie à zéro"));
        assert!(server.process(1).launch.resume);
        server.stop().await;
    })
    .await;
}

/// a session the user moved to an account by hand stays on it at the limit: the fallback never moves it again
#[tokio::test(start_paused = true)]
async fn an_account_chosen_by_hand_is_never_left() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        assert_eq!(account(&server, &id), taf(), "the fallback moved it");
        assert!(!server.find(&id).account_chosen, "a move of the fallback is not a choice");
        server.process(1).feed("simple-turn");
        assert_eq!(server.manager.set_account(&id, "", false), Ok(true), "the user moves it back to the main account");
        assert!(server.find(&id).account_chosen);
        server.manager.release(&id);
        server.settle().await;
        server.send(&id, "again");
        server.settle().await;
        assert_eq!(server.processes(), 3);
        assert_eq!(folder(&server, 2), None, "it starts on the main account");
        server.hit(2);
        server.settle().await;
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)), "it waits for the main account to reset");
        assert_eq!(account(&server, &id), None);
        assert_eq!(server.processes(), 3, "nothing started on another account");
        server.stop().await;
    })
    .await;
}

/// stays paused when no other account is signed in
#[tokio::test(start_paused = true)]
async fn stays_paused_without_another_account() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|accounts| accounts.signed_out = vec!["taf"]), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)));
        assert_eq!(account(&server, &id), None);
        assert_eq!(server.processes(), 1);
        server.stop().await;
    })
    .await;
}

/// Sub-agents keep the process: it cannot move to the other account now, and keeps the account it runs on.
#[tokio::test(start_paused = true)]
async fn a_session_that_cannot_move_keeps_its_account() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        let busy = SubagentInfo { id: "task-1".to_owned(), name: "Ada".to_owned(), r#type: "general-purpose".to_owned(), task: None };
        server.manager.session(&id).expect("the session is there").set().info.subagents.push(busy);
        server.hit(0);
        server.settle().await;
        assert_eq!(account(&server, &id), None);
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)));
        assert_eq!(server.processes(), 1);
        server.stop().await;
    })
    .await;
}

/// The account picked in the limit's question takes the session over like one picked from its own menu: what still ran in
/// the background is stopped, and the thread says so.
#[tokio::test(start_paused = true)]
async fn the_account_answered_takes_over_a_session_with_background_work() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, |deps| {
            with(two(|_| {}), false)(deps);
            *deps.ready.borrow_mut() = vec!["codex".to_owned()];
        });
        let server = server.await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        let busy = SubagentInfo { id: "task-1".to_owned(), name: "Ada".to_owned(), r#type: "general-purpose".to_owned(), task: None };
        server.manager.session(&id).expect("the session is there").set().info.subagents.push(busy);
        server.hit(0);
        server.settle().await;
        assert!(server.answer(&server.question(), "account:taf"));
        server.settle().await;
        assert_eq!(account(&server, &id), taf());
        assert_eq!(server.find(&id).paused_until, None);
        assert_eq!(server.processes(), 2);
        assert!(notes(&server, &id).contains(&st().sessions.work_stopped.to_owned()));
        server.stop().await;
    })
    .await;
}

/// A turn under way keeps the session where it is: the thread says so, and the question is asked again.
#[tokio::test(start_paused = true)]
async fn an_account_that_cannot_take_over_now_is_said_and_asked_again() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, |deps| {
            with(two(|_| {}), false)(deps);
            *deps.ready.borrow_mut() = vec!["codex".to_owned()];
        });
        let server = server.await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        server.manager.session(&id).expect("the session is there").set().context = SessionState::Work;
        assert!(server.answer(&server.question(), "account:taf"));
        assert_eq!(account(&server, &id), None);
        assert_eq!(notes(&server, &id).last(), Some(&(st().sessions.account_refused)("taf")));
        assert_eq!(server.question().sessions, [id]);
        server.stop().await;
    })
    .await;
}

/// The accounts store of the server, as the list asks it.
struct Store {
    kept: RefCell<Kept>,
    now: f64,
}

impl Store {
    fn new(world: &World, name: &str, provider: &str, now: f64) -> (Rc<Self>, String) {
        let home = world.path("home").to_string_lossy().into_owned();
        let mut kept = Kept::new(world.path("data"), Environment::new(), home, Box::new(|_| "sk-1".to_owned().into()));
        kept.load();
        let api = parse_account_api(&json!({ "provider": provider, "budget": 0.03 })).expect("an account on a key");
        let id = kept.add(name, Some(api)).expect("the account is added").id;
        (Rc::new(Self { kept: RefCell::new(kept), now }), id)
    }

    fn spent(&self, id: &str) -> f64 {
        self.kept.borrow().spent_of(id, self.now)
    }
}

impl ClaudeAccounts for Store {
    fn env(&self, _id: &str) -> Result<Environment, String> {
        Ok(Environment::new())
    }
    fn has(&self, id: &str) -> bool {
        id.is_empty() || self.kept.borrow().has(id)
    }
    fn name_of(&self, id: &str) -> String {
        id.to_owned()
    }
    fn ids(&self) -> Vec<String> {
        self.kept.borrow().list().iter().map(|account| account.id.clone()).collect()
    }
    fn signed_in(&self, _id: &str) -> bool {
        true
    }
    fn on_key(&self, id: &str) -> bool {
        self.kept.borrow().api_of(id).is_some()
    }
    fn over_budget(&self, id: &str) -> bool {
        self.kept.borrow().over_budget(id, self.now)
    }
    fn settles(&self, id: &str) -> bool {
        counts_at_end(self.kept.borrow().api_of(id).map(|api| &api.provider))
    }
    fn spend(&self, id: &str, dollars: f64, uncounted: Option<&str>) {
        self.kept.borrow_mut().spend(id, dollars, self.now, uncounted).expect("the spending is kept");
    }
}

fn tokens(input: f64, cache_read: f64, output: f64) -> Tokens {
    Tokens { input: Num(input), output: Num(output), cache_read: Num(cache_read), cache_write_5m: Num(0.0), cache_write_1h: Num(0.0) }
}

fn close_to(spent: f64, cost: f64) {
    assert!((spent - cost).abs() < 1e-9, "spent {spent}, cost {cost}");
}

/// counts an OpenRouter account at its answers' end and at its results, up to its budget
#[tokio::test(start_paused = true)]
async fn counts_an_openrouter_account() {
    local(async {
        let world = World::new();
        let now = RESET - HOUR;
        let (store, account) = Store::new(&world, "OpenRouter", "openrouter", now);
        let kept = store.clone();
        let server = world.server(now, move |deps| *deps.accounts.borrow_mut() = Some(kept)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "account": account })).await;
        let say = |message: Value| server.process(server.processes() - 1).emit(message);
        let model = "mistralai/mistral-5-flash";
        let stream = |event: Value| say(json!({ "type": "stream_event", "event": event }));
        let zeros = json!({ "input_tokens": 0, "output_tokens": 0 });
        let done = |usage: Value| say(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok", "duration_ms": 5, "modelUsage": usage }));
        stream(json!({ "type": "message_start", "message": { "id": "msg_1", "model": model, "usage": zeros } }));
        say(json!({ "type": "assistant", "message": { "id": "msg_1", "model": model, "usage": zeros, "content": [{ "type": "text", "text": "Hi" }] } }));
        stream(json!({ "type": "message_delta", "delta": {}, "usage": { "input_tokens": 40_000, "output_tokens": 1000 } }));
        done(json!({ model: { "inputTokens": 40_000, "outputTokens": 1000 }, "acme/unknown": { "inputTokens": 10 } }));
        let cost = |input: f64| cost_of(model, &tokens(input, 0.0, 1000.0), false, None);
        close_to(store.spent(&account), cost(40_000.0));
        assert_eq!(store.kept.borrow().uncounted_of(&account, now), ["acme/unknown"]);

        // the process goes, the next one resumes the conversation: its totals go on, only its own part is added
        server.process(0).exit(Some(0), None, "");
        server.send(&id, "again");
        assert_eq!(server.processes(), 2);
        done(json!({ model: { "inputTokens": 141_362, "outputTokens": 1000 }, "acme/unknown": { "inputTokens": 10 } }));
        close_to(store.spent(&account), cost(141_362.0));

        assert!(store.kept.borrow().over_budget(&account, now));
        let before = server.processes();
        let options = serde_json::from_value(json!({ "cwd": world.a(), "text": "go", "account": account })).expect("options");
        assert!(server.manager.create(options, Started::default()).await.is_err());
        assert_eq!(server.processes(), before, "no process starts past the budget");
        server.stop().await;
    })
    .await;
}

/// counts what a DeepSeek account wrote, sub-agents included, up to its budget
#[tokio::test(start_paused = true)]
async fn counts_what_a_deepseek_account_wrote() {
    local(async {
        let world = World::new();
        // outside DeepSeek's peak hours, which double its price
        let off_peak = 1_797_663_600_000.0;
        let (store, account) = Store::new(&world, "DeepSeek", "deepseek", off_peak);
        let kept = store.clone();
        let server = world.server(off_peak, move |deps| *deps.accounts.borrow_mut() = Some(kept)).await;
        server.create(json!({ "cwd": world.a(), "text": "go", "account": account })).await;
        let say = |message: Value| server.process(0).emit(message);
        let model = "deepseek-flash";
        // as DeepSeek streams it: the input at the start, the output only in message_delta
        let start = json!({ "input_tokens": 10_000, "cache_read_input_tokens": 50_000, "output_tokens": 0 });
        say(json!({ "type": "stream_event", "event": { "type": "message_start", "message": { "id": "msg_1", "model": model, "usage": start } } }));
        say(json!({ "type": "assistant", "message": { "id": "msg_1", "model": model, "usage": start, "content": [{ "type": "text", "text": "Hi" }] } }));
        let end = json!({ "input_tokens": 10_000, "cache_read_input_tokens": 50_000, "output_tokens": 100_000 });
        say(json!({ "type": "stream_event", "event": { "type": "message_delta", "delta": {}, "usage": end } }));
        let cost = |input: f64, output: f64| cost_of(model, &tokens(input, 50_000.0, output), false, Some(off_peak));
        close_to(store.spent(&account), cost(10_000.0, 100_000.0));

        let small = json!({ "input_tokens": 4000, "output_tokens": 0 });
        say(json!({ "type": "assistant", "parent_tool_use_id": "task1", "message": { "id": "msg_sub", "model": model, "usage": small, "content": [] } }));
        let usage = json!({ model: { "inputTokens": 14_000, "cacheReadInputTokens": 50_000, "outputTokens": 120_000 } });
        let done = json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok", "duration_ms": 5, "modelUsage": usage });
        say(done.clone());
        say(done);
        close_to(store.spent(&account), cost(14_000.0, 120_000.0));

        let before = server.processes();
        let options = serde_json::from_value(json!({ "cwd": world.a(), "text": "go", "account": account })).expect("options");
        assert!(server.manager.create(options, Started::default()).await.is_err());
        assert_eq!(server.processes(), before, "no process starts past the budget");
        server.stop().await;
    })
    .await;
}

/// never falls back on an account that runs on a key, keeps a conversation on its models, and counts its spend
#[tokio::test(start_paused = true)]
async fn never_falls_back_on_a_key() {
    local(async {
        let world = World::new();
        let accounts = two(|accounts| {
            accounts.paid = vec!["taf"];
            accounts.other_models = vec!["taf"];
        });
        let server = world.server(RESET - HOUR, with(accounts.clone(), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)), "paused rather than moved to a paid account");
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(false), "a Claude conversation does not go on on other models");
        let fresh = server.create(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).await;
        let usage = json!({ "input_tokens": 1_000_000, "output_tokens": 0 });
        server
            .process(server.processes() - 1)
            .emit(json!({ "type": "assistant", "message": { "id": "msg_1", "model": "deepseek-flash", "usage": usage, "content": [{ "type": "text", "text": "Hi" }] } }));
        assert_eq!(accounts.spent.borrow().iter().filter(|(account, _)| account == "taf").count(), 1);
        accounts.over.set(true);
        let before = server.processes();
        let options = serde_json::from_value(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).expect("options");
        assert!(server.manager.create(options, Started::default()).await.is_err());
        assert_eq!(server.processes(), before, "no session starts past the budget");
        assert!(!server.find(&fresh).id.is_empty());
        server.stop().await;
    })
    .await;
}

/// starts nothing on it, and is never the one a session falls back on
#[tokio::test(start_paused = true)]
async fn starts_nothing_on_a_moved_account() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, with(two(|accounts| accounts.moved = vec!["taf"]), false)).await;
        let options = serde_json::from_value(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).expect("options");
        assert!(server.manager.create(options, Started::default()).await.is_err());
        assert_eq!(server.processes(), 0, "no process on the moved account");
        server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        assert_eq!(server.processes(), 1, "the other accounts still start");
        server.stop().await;
    })
    .await;
}

/// The sessions of an account taken away go on on the main one, and its usage is forgotten.
#[tokio::test(start_paused = true)]
async fn a_removed_account_leaves_its_sessions_on_the_main_one() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|accounts| accounts.other_models = vec!["taf"]), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).await;
        server.hit(0);
        assert!(server.manager.quota_of("taf").is_some());
        server.manager.account_removed("taf");
        assert_eq!(account(&server, &id), None, "even a conversation its models could not have moved");
        assert!(!server.find(&id).account_chosen);
        assert_eq!(server.manager.quota_of("taf"), None);
        server.stop().await;
    })
    .await;
}

/// takes the Claude account it is moved to while it waits to go back to Claude
#[tokio::test(start_paused = true)]
async fn takes_an_account_while_it_waits_to_go_back_to_claude() {
    local(async {
        let world = World::new();
        let server = world
            .server(NOW, |deps| {
                *deps.accounts.borrow_mut() = Some(two(|_| {}));
                *deps.ready.borrow_mut() = vec!["codex".to_owned()];
            })
            .await;
        let id = server.create(json!({ "cwd": world.a(), "provider": "codex" })).await;
        assert_eq!(server.manager.set_account(&id, "", false), Ok(false));
        // as while its folder is made: nothing may hand over yet
        server.manager.session(&id).expect("the session is there").set().preparing = true;
        assert_eq!(server.manager.switch_by_hand(&id, "claude"), Ok(true));
        assert_eq!(server.find(&id).pending_switch.map(|pending| pending.to), Some("claude".to_owned()));
        assert_eq!(server.manager.set_account(&id, "", false), Ok(true));
        server.stop().await;
    })
    .await;
}

/// is never charged to a Claude account's budget when it runs on an agent
#[tokio::test(start_paused = true)]
async fn an_agent_is_never_charged_to_a_claude_account() {
    local(async {
        let world = World::new();
        let accounts = two(|_| {});
        let kept = accounts.clone();
        let server = world
            .server(NOW, move |deps| {
                *deps.accounts.borrow_mut() = Some(kept);
                *deps.ready.borrow_mut() = vec!["codex".to_owned()];
            })
            .await;
        server.create(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).await;
        let usage = json!({ "input_tokens": 1000, "output_tokens": 1000 });
        server
            .process(0)
            .emit(json!({ "type": "assistant", "message": { "id": "msg_1", "model": "claude-opus-5-5", "usage": usage, "content": [{ "type": "text", "text": "hi" }] } }));
        assert_eq!(accounts.spent.borrow().len(), 1, "a Claude session is charged to its account");
        assert_eq!(accounts.spent.borrow()[0].0, "taf");
        let on_agent = server.create(json!({ "cwd": world.a(), "provider": "codex", "account": "taf" })).await;
        // what the session is told an answer of its agent cost
        server.manager.session(&on_agent).expect("the session is there").deps.on_spend(3.0, None);
        assert_eq!(accounts.spent.borrow().len(), 1, "the agent's dollars stay out of every Claude account");
        server.stop().await;
    })
    .await;
}

fn configured(server: &Server, index: usize) -> bool {
    folder(server, index).is_some()
}

/// an expired sign-in marks its account, and signing in again takes its sessions up where they stopped
#[tokio::test(start_paused = true)]
async fn an_expired_sign_in_marks_its_account_until_signed_in_again() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).await;
        server.process(0).feed("signed-out");
        assert!(server.find(&id).signed_out);
        assert_eq!(server.manager.signed_out_accounts(), HashSet::from(["taf".to_owned()]));
        server.manager.account_signed_in("");
        server.settle().await;
        assert_eq!(server.processes(), 1, "another account signing in changes nothing");
        server.manager.account_signed_in("taf");
        server.settle().await;
        assert_eq!(server.processes(), 2);
        assert!(server.process(1).sent()[0].starts_with("Le compte est reconnecté"), "{:?}", server.process(1).sent());
        assert!(!server.find(&id).signed_out);
        assert_eq!(server.manager.signed_out_accounts(), HashSet::new());
        server.stop().await;
    })
    .await;
}

/// keeps the queue of a signed-out session, and takes the others up once an answer goes through on the account
#[tokio::test(start_paused = true)]
async fn keeps_the_queue_of_a_signed_out_session() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, with(two(|_| {}), false)).await;
        let stopped = server.create(json!({ "cwd": world.a(), "text": "go", "account": "taf" })).await;
        server.send(&stopped, "and then this");
        server.process(0).feed("signed-out");
        server.settle().await;
        assert_eq!(server.process(0).sent().len(), 1, "nothing more is sent on a dead sign-in");
        let queued: Vec<String> = server.find(&stopped).queued.unwrap_or_default().into_iter().map(|message| message.text).collect();
        assert_eq!(queued, ["and then this"]);
        let other = server.create(json!({ "cwd": world.a(), "text": "hello", "account": "taf" })).await;
        server.process(1).feed("simple-turn");
        server.settle().await;
        assert_eq!(server.processes(), 3);
        let told = server.process(2).sent()[0].clone();
        assert!(told.starts_with("Le compte est reconnecté") && told.ends_with("and then this"), "{told}");
        assert!(!server.find(&stopped).signed_out && !server.find(&other).signed_out);
        server.stop().await;
    })
    .await;
}

/// a session paused on a second account goes on on the first one as soon as that one resets, not at its own reset
#[tokio::test(start_paused = true)]
async fn goes_back_to_the_first_account_as_soon_as_it_resets() {
    local(async {
        let world = World::new();
        let main_reset = RESET - 2.0 * HOUR;
        stored_quota(&world, json!({ "fiveHour": 1, "resetsAt": main_reset, "windows": [] }));
        let server = world.server(main_reset - 600_000.0, with(two(|_| {}), true)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        let by_hand = server.create(json!({ "cwd": world.a(), "text": "go", "account": "" })).await;
        assert_eq!(server.manager.set_account(&by_hand, "taf", false), Ok(true));
        assert_eq!(account(&server, &id), taf(), "the first account is at its limit");
        server.hit(0);
        server.settle().await;
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)), "both are: it waits");
        server.deps.clock.set(main_reset);
        wait(61_000).await;
        assert_eq!(server.find(&id).paused_until, Some(Num(RESET)), "a minute is left after the reset");
        server.deps.clock.set(main_reset + 60_000.0);
        wait(61_000).await;
        assert_eq!(account(&server, &id), None, "back on the first account");
        assert_eq!(server.find(&id).paused_until, None);
        let last = server.processes() - 1;
        assert!(!configured(&server, last));
        assert!(server.process(last).sent()[0].starts_with("La limite est repartie à zéro"));
        assert_eq!(account(&server, &by_hand), taf(), "one chosen by hand is left alone");
        server.stop().await;
    })
    .await;
}

/// a command left running in the background: it would die with the process
fn run_in_background(server: &Server, id: &str) {
    let task = BackgroundTask { id: "bash-1".to_owned(), description: "npm run build".to_owned(), kind: None };
    server.manager.session(id).expect("the session is there").set().info.background = Some(vec![task]);
}

/// the main account's five hours are used up
fn fill_main(server: &Server) {
    server.manager.set_quota(Quota { five_hour: Some(Num(1.0)), resets_at: Some(Num(RESET / 1000.0)), windows: Vec::new(), seen_at: None }, "");
}

fn notes(server: &Server, id: &str) -> Vec<String> {
    let session = server.manager.session(id).expect("the session is there");
    let events = session.deps.log().in_memory();
    events.into_iter().filter_map(|logged| if let OfficeEvent::Note { text } = logged.ev { Some(text) } else { None }).collect()
}

/// a session on the main account, its first turn over
async fn waiting(world: &World) -> (Server, String) {
    let server = world.server(RESET - HOUR, with(two(|_| {}), false)).await;
    let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
    server.process(0).feed("simple-turn");
    (server, id)
}

/// The old account is at its limit: the next message leaves on the new one, background work or not.
#[tokio::test(start_paused = true)]
async fn leaves_an_account_at_its_limit_despite_background_work() {
    local(async {
        let world = World::new();
        let (server, id) = waiting(&world).await;
        run_in_background(&server, &id);
        fill_main(&server);
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.send(&id, "again");
        server.settle().await;
        assert!(!server.process(0).alive.get());
        assert_eq!(server.process(0).sent().len(), 1, "nothing more goes to the old account");
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert!(server.process(1).launch.resume);
        assert_eq!(server.process(1).sent(), ["again"]);
        assert!(notes(&server, &id).iter().any(|note| note.contains("arrière-plan")), "{:?}", notes(&server, &id));
        server.stop().await;
    })
    .await;
}

/// Moved by hand while the limit pauses it: it goes on at once, and the question about the limit leaves it alone.
#[tokio::test(start_paused = true)]
async fn a_paused_session_moved_by_hand_goes_on_at_once() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        assert!(server.find(&id).paused_until.is_some());
        run_in_background(&server, &id);
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.settle().await;
        assert_eq!(server.find(&id).paused_until, None);
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert!(server.process(1).sent()[0].starts_with("La limite est repartie à zéro"));
        assert!(server.manager.open_limit_questions().is_empty());
        assert!(notes(&server, &id).iter().any(|note| note.contains("arrière-plan")), "{:?}", notes(&server, &id));
        server.stop().await;
    })
    .await;
}

/// Moved by hand to an account past its month's budget, where no process can start: the pause goes on, and nothing is
/// stopped for it.
#[tokio::test(start_paused = true)]
async fn a_paused_session_moved_past_a_budget_is_left_as_it_is() {
    local(async {
        let world = World::new();
        let now = RESET - HOUR;
        let (store, account) = Store::new(&world, "OpenRouter", "openrouter", now);
        store.spend(&account, 1.0, None);
        let kept = store.clone();
        let server = world.server(now, move |deps| *deps.accounts.borrow_mut() = Some(kept)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        run_in_background(&server, &id);
        assert_eq!(server.manager.set_account(&id, &account, false), Ok(true));
        server.settle().await;
        assert!(server.find(&id).paused_until.is_some());
        assert!(server.process(0).alive.get(), "its background work goes on");
        assert_eq!(server.processes(), 1);
        assert!(!notes(&server, &id).iter().any(|note| note.contains("arrière-plan")), "{:?}", notes(&server, &id));
        server.stop().await;
    })
    .await;
}

/// Nothing can start once the old process is gone: paused again, and tried later rather than at once over and over.
#[tokio::test(start_paused = true)]
async fn a_paused_session_moved_by_hand_waits_when_nothing_starts() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        server.deps.claude.set(false);
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.settle().await;
        assert!(server.find(&id).paused_until.is_some());
        assert!(!server.process(0).alive.get());
        assert_eq!(server.processes(), 1);
        server.stop().await;
    })
    .await;
}

/// The new process it goes on with is asked for Remote Control as the old one had it.
#[tokio::test(start_paused = true)]
async fn a_paused_session_moved_by_hand_keeps_remote_control() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.hit(0);
        server.settle().await;
        let session = server.manager.session(&id).expect("the session is there");
        session.set_remote(true).await.expect("Remote Control is on");
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.settle().await;
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert!(session.get().remote.is_some(), "Remote Control is on again");
        server.stop().await;
    })
    .await;
}

/// The old account has room: background work holds the process, the thread says so once, and the switch follows it.
#[tokio::test(start_paused = true)]
async fn a_switch_waits_for_background_work_and_says_so() {
    local(async {
        let world = World::new();
        let (server, id) = waiting(&world).await;
        run_in_background(&server, &id);
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.send(&id, "again");
        server.process(0).feed("simple-turn");
        server.send(&id, "and again");
        server.process(0).feed("simple-turn");
        assert_eq!(server.process(0).sent()[1..], ["again", "and again"]);
        let told = notes(&server, &id).iter().filter(|note| note.contains("attend")).count();
        assert_eq!(told, 1, "{:?}", notes(&server, &id));
        server.manager.session(&id).expect("the session is there").set().info.background = None;
        server.send(&id, "now");
        server.settle().await;
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert_eq!(server.process(1).sent(), ["now"]);
        server.stop().await;
    })
    .await;
}

/// A message queued during the turn leaves on the new account.
#[tokio::test(start_paused = true)]
async fn a_message_queued_during_a_switch_leaves_on_the_new_account() {
    local(async {
        let world = World::new();
        let server = world.server(NOW, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        server.send(&id, "then this");
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.process(0).feed("simple-turn");
        server.settle().await;
        assert_eq!(server.process(0).sent().len(), 1);
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        assert_eq!(server.process(1).sent(), ["then this"]);
        server.stop().await;
    })
    .await;
}

/// Switched during a turn that then hits the old account's limit: it goes on on the new one, and the usage the old
/// process reports stays the old account's.
#[tokio::test(start_paused = true)]
async fn a_limit_of_the_old_process_stays_with_the_old_account() {
    local(async {
        let world = World::new();
        let server = world.server(RESET - HOUR, with(two(|_| {}), false)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go" })).await;
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.hit(0);
        server.settle().await;
        assert_eq!(server.manager.quota_of("taf"), None);
        assert!(server.manager.quota_of("").is_some());
        assert_eq!(server.find(&id).paused_until, None);
        assert_eq!(folder(&server, 1).as_deref(), Some("/accounts/taf"));
        server.stop().await;
    })
    .await;
}

/// Switched away and back before any message: its process is the right one, nothing restarts.
#[tokio::test(start_paused = true)]
async fn a_switch_taken_back_restarts_nothing() {
    local(async {
        let world = World::new();
        let (server, id) = waiting(&world).await;
        run_in_background(&server, &id);
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        assert_eq!(server.manager.set_account(&id, "", false), Ok(true));
        server.send(&id, "again");
        server.settle().await;
        assert_eq!(server.processes(), 1);
        assert_eq!(server.process(0).sent()[1..], ["again"]);
        assert!(!notes(&server, &id).iter().any(|note| note.contains("attend")));
        server.stop().await;
    })
    .await;
}

/// Remote Control alone holds nothing: the process is replaced, and it is asked for again on the new one.
#[tokio::test(start_paused = true)]
async fn remote_control_goes_on_after_a_switch() {
    local(async {
        let world = World::new();
        let (server, id) = waiting(&world).await;
        let session = server.manager.session(&id).expect("the session is there");
        session.set_remote(true).await.expect("Remote Control is on");
        assert_eq!(server.manager.set_account(&id, "taf", false), Ok(true));
        server.send(&id, "again");
        server.settle().await;
        assert!(!server.process(0).alive.get());
        assert_eq!(server.process(1).sent(), ["again"]);
        assert!(session.get().remote.is_some(), "Remote Control is on again");
        server.stop().await;
    })
    .await;
}

/// An account past its month's budget is at its limit too: switched away from, its process is not kept.
#[tokio::test(start_paused = true)]
async fn leaves_an_account_past_its_budget_despite_background_work() {
    local(async {
        let world = World::new();
        let now = RESET - HOUR;
        let (store, account) = Store::new(&world, "OpenRouter", "openrouter", now);
        let kept = store.clone();
        let server = world.server(now, move |deps| *deps.accounts.borrow_mut() = Some(kept)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "account": account })).await;
        let used = json!({ "mistralai/mistral-5-flash": { "inputTokens": 141_362, "outputTokens": 1000 } });
        server.process(0).emit(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok", "duration_ms": 5, "modelUsage": used }));
        run_in_background(&server, &id);
        assert_eq!(server.manager.set_account(&id, "", false), Ok(true));
        assert_eq!(server.manager.send(&id, "again", Vec::new(), Vec::new(), false), Ok(()));
        server.settle().await;
        assert!(!server.process(0).alive.get());
        assert_eq!(server.process(1).sent(), ["again"]);
        server.stop().await;
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_living_process_stops_at_the_budget() {
    local(async {
        let world = World::new();
        let now = RESET - HOUR;
        let (store, account) = Store::new(&world, "OpenRouter", "openrouter", now);
        let kept = store.clone();
        let server = world.server(now, move |deps| *deps.accounts.borrow_mut() = Some(kept)).await;
        let id = server.create(json!({ "cwd": world.a(), "text": "go", "account": account })).await;
        let used = json!({ "mistralai/mistral-5-flash": { "inputTokens": 141_362, "outputTokens": 1000 } });
        server.process(0).emit(json!({ "type": "result", "subtype": "success", "is_error": false, "result": "ok", "duration_ms": 5, "modelUsage": used }));
        assert!(store.kept.borrow().over_budget(&account, now));
        let refused = server.manager.send(&id, "again", Vec::new(), Vec::new(), false);
        assert!(refused.is_err_and(|why| why.contains("budget")), "it says why");
        assert_eq!((server.process(0).sent().len(), server.processes()), (1, 1), "nothing left for Claude Code");
        let waiting = server.find(&id).queued.unwrap_or_default();
        assert_eq!(waiting.iter().map(|message| message.text.as_str()).collect::<Vec<_>>(), ["again"]);
        server.stop().await;
    })
    .await;
}
