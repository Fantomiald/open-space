//! Side questions, names, mentions and the keys asked with os-secret.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};
use shared::types::{AsideState, PermissionDecision, SecretEntry, SessionState};

use super::*;
use crate::claude::asides::{AsideHandlers, AsideRequest, AsideResult, AsideRunner};
use crate::keys::secrets::{KeyConsent, StoreOptions};

/// A side question answered at once with its number; what was asked.
fn answered(server: &Server) -> Rc<RefCell<Vec<String>>> {
    let asked: Rc<RefCell<Vec<String>>> = Rc::default();
    let seen = asked.clone();
    let runner: AsideRunner = Rc::new(move |request: AsideRequest, handlers: AsideHandlers| {
        seen.borrow_mut().push(request.question);
        let number = seen.borrow().len();
        (handlers.on_end)(AsideResult { ok: true, text: format!("answer {number}") });
        Box::new(|| {})
    });
    *server.deps.ask_aside.borrow_mut() = Some(runner);
    asked
}

fn in_order(text: &str, words: &[&str]) -> bool {
    let mut rest = text;
    words.iter().all(|word| rest.split_once(word).map(|(_, after)| rest = after).is_some()) && text.ends_with(words.last().unwrap())
}

/// asks a reply with the exchange so far, and starts over after a new question
#[tokio::test(start_paused = true)]
async fn asks_a_reply_with_the_exchange_so_far() {
    local(async {
        let world = World::new();
        let server = world.server();
        let asked = answered(&server);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.manager.aside(&id, "ça va ?", false).unwrap();
        server.manager.aside(&id, "vas-y", true).unwrap();
        assert!(in_order(&asked.borrow()[1], &["ça va ?", "answer 1", "vas-y"]), "{}", asked.borrow()[1]);
        server.manager.aside(&id, "et après ?", true).unwrap();
        assert!(in_order(&asked.borrow()[2], &["ça va ?", "answer 1", "vas-y", "answer 2", "et après ?"]), "{}", asked.borrow()[2]);
        let last = server.messages().into_iter().rev().find_map(|message| if let OwnMessage::Aside { aside, .. } = message { aside } else { None }).unwrap();
        let earlier: Vec<String> = last.earlier.unwrap().into_iter().map(|exchange| exchange.question).collect();
        assert_eq!(earlier, ["ça va ?", "vas-y"]);
        server.manager.aside(&id, "autre chose", false).unwrap();
        assert_eq!(asked.borrow()[3], "autre chose");
        server.manager.shutdown().await;
    })
    .await;
}

/// A side question still asked is withdrawn when it is put away or replaced; its answer is told while it is written, not
/// more often than every 80 ms, and nothing of one put away.
#[tokio::test(start_paused = true)]
async fn tells_a_side_answer_while_it_is_written() {
    local(async {
        let world = World::new();
        let server = world.server();
        let handlers: Rc<RefCell<Vec<AsideHandlers>>> = Rc::default();
        let stopped: Rc<RefCell<u32>> = Rc::default();
        let (held, count) = (handlers.clone(), stopped.clone());
        *server.deps.ask_aside.borrow_mut() = Some(Rc::new(move |_: AsideRequest, asked: AsideHandlers| {
            held.borrow_mut().push(asked);
            let count = count.clone();
            Box::new(move || *count.borrow_mut() += 1)
        }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        let told = || server.messages().into_iter().filter_map(|message| if let OwnMessage::Aside { aside, .. } = message { Some(aside) } else { None }).collect::<Vec<_>>();
        server.manager.aside(&id, "why?", false).unwrap();
        assert_eq!(told().len(), 1, "asked");
        let mut first = handlers.borrow_mut().pop().unwrap();
        (first.on_text)("be");
        (first.on_text)("because");
        assert_eq!(told().len(), 1, "not before its time");
        wait(100).await;
        assert_eq!(told().len(), 2);
        assert_eq!(told()[1].as_ref().unwrap().answer, "because");
        server.manager.close_aside(&id);
        assert_eq!((*stopped.borrow(), told().len()), (1, 3));
        assert!(told()[2].is_none());
        (first.on_text)("late");
        (first.on_end)(AsideResult { ok: true, text: "late".into() });
        wait(100).await;
        assert_eq!(told().len(), 3, "nothing of a question put away");

        server.manager.aside(&id, "again?", false).unwrap();
        server.manager.aside(&id, "and?", false).unwrap();
        assert_eq!(*stopped.borrow(), 2, "a new one replaces the last");
        let second = handlers.borrow_mut().pop().unwrap();
        (second.on_end)(AsideResult { ok: false, text: "no".into() });
        assert_eq!(told().last().unwrap().as_ref().unwrap().state, AsideState::Failed);
        server.manager.shutdown().await;
    })
    .await;
}

/// What a question put away still writes never lands in the one asked after it.
#[tokio::test(start_paused = true)]
async fn a_question_put_away_writes_nowhere() {
    local(async {
        let world = World::new();
        let server = world.server();
        let handlers: Rc<RefCell<Vec<AsideHandlers>>> = Rc::default();
        let held = handlers.clone();
        *server.deps.ask_aside.borrow_mut() = Some(Rc::new(move |_: AsideRequest, asked: AsideHandlers| {
            held.borrow_mut().push(asked);
            Box::new(|| {})
        }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.manager.aside(&id, "first?", false).unwrap();
        server.manager.close_aside(&id);
        server.manager.aside(&id, "second?", false).unwrap();
        let first = handlers.borrow_mut().remove(0);
        (first.on_end)(AsideResult { ok: true, text: "about the first".into() });
        let last = server.messages().into_iter().rev().find_map(|message| if let OwnMessage::Aside { aside, .. } = message { aside } else { None }).unwrap();
        assert_eq!((last.question.as_str(), last.answer.as_str(), last.state), ("second?", "", AsideState::Asking));
        server.manager.shutdown().await;
    })
    .await;
}

/// cuts a name too long, whoever renames it (the open-space tools too)
#[tokio::test(start_paused = true)]
async fn cuts_a_name_too_long() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.manager.rename(&id, &format!("  {}", "Zéphyrin ".repeat(20))).unwrap();
        assert_eq!(server.find(&id).name, "Zéphyrin Zéphyrin Zéphyrin Zéphyrin Zéph");
        assert!(server.manager.rename(&id, "   ").is_err());
        assert!(server.manager.rename("gone", "x").is_err());
        server.manager.shutdown().await;
    })
    .await;
}

fn renames(process: &FakeProcess) -> Vec<Value> {
    process.controls.borrow().iter().filter(|control| control["subtype"] == "rename_session").map(|control| control["title"].clone()).collect()
}

/// never gives two sessions the same name, in any case: a name taken gets a number
#[tokio::test(start_paused = true)]
async fn never_gives_two_sessions_the_same_name() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        server.create(json!({ "cwd": world.a(), "name": "Margot", "text": "hi" })).await;
        let other = server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "hi" })).await.id;
        server.process(0).feed("simple-turn");
        server.process(1).feed("simple-turn");
        server.manager.rename(&other, "margot").unwrap();
        wait(1).await;
        assert_eq!(server.find(&other).name, "margot 2");
        assert_eq!(renames(&server.process(1)), [json!("margot 2")], "its process takes a name of its own");
        server.manager.rename(&other, "Margot 2").unwrap();
        assert_eq!(server.find(&other).name, "Margot 2", "its own name is not taken from itself");
        let third = server.create(json!({ "cwd": world.a(), "name": "MARGOT", "text": "hi" })).await;
        assert_eq!(third.name, "MARGOT 3");
        assert_eq!(server.process(2).launch.name, "MARGOT 3");
        server.create(json!({ "cwd": world.a(), "name": "x".repeat(40) })).await;
        assert_eq!(server.manager.free_name(&"x".repeat(40), ""), format!("{} 2", "x".repeat(38)), "a number never makes it too long");
        server.manager.shutdown().await;
    })
    .await;
}

fn title(server: &Server, title: &str) {
    *server.deps.script.title.borrow_mut() = title.to_owned();
}

/// gives the name SendMessage reaches a session by when it is not its name: its title, or the name its process kept
#[tokio::test(start_paused = true)]
async fn gives_the_name_send_message_reaches_it_by() {
    local(async {
        let world = World::new();
        let server = world.server();
        title(&server, "Connexion Google");
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "corrige la connexion google" })).await.id;
        wait(1).await;
        let address = || server.manager.address(&id);
        assert_eq!(address().as_deref(), Some("Connexion Google"), "titled: other sessions know it by its title");
        server.process(0).feed("simple-turn");
        server.manager.rest(&id).await.unwrap();
        assert_eq!(address().as_deref(), Some("Connexion Google"), "resting: it will be launched under its title");
        server.send(&id, "reprends");
        server.deps.script.refuses_rename.set(true);
        server.manager.rename(&id, "Paywall").unwrap();
        wait(1).await;
        assert_eq!(address().as_deref(), Some("Connexion Google"), "rename refused: its process keeps the old name");
        server.deps.script.refuses_rename.set(false);
        server.manager.rename(&id, "Paywall").unwrap();
        wait(1).await;
        assert_eq!(address(), None, "renamed at once: none while it answers by its name");
        server.manager.shutdown().await;
    })
    .await;
}

/// finds a session by its tag, and gives Claude its name to write to it
#[tokio::test(start_paused = true)]
async fn finds_a_session_by_its_tag() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let pl = server.create(json!({ "cwd": world.a(), "name": "PL", "text": "hi" })).await.id;
        server.manager.set_tags(&pl, &["Pro".to_owned(), "paywall".to_owned()], false).unwrap();
        server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "demande à @Paywall où il en est" })).await;
        let sent = server.told("demande").sent()[0].clone();
        assert!(sent.contains("\n\n@paywall: la session « PL » de Snowkite, taguée « paywall »") && sent.contains("to: \"PL\""), "{sent}");
        server.manager.shutdown().await;
    })
    .await;
}

/// calls a session by its title, which its process answers to at once
#[tokio::test(start_paused = true)]
async fn calls_a_session_by_its_title() {
    local(async {
        let world = World::new();
        let server = world.server();
        title(&server, "Kit des mods");
        server.init().await;
        let kit = server.create(json!({ "cwd": world.a(), "text": "refais le kit" })).await;
        wait(1).await;
        title(&server, "");
        server.process(0).feed("simple-turn");
        let asking = server.create(json!({ "cwd": world.a(), "name": "Iris", "text": "demande à @Kit des mods" })).await.id;
        let iris = server.told("demande");
        let sent = iris.sent()[0].clone();
        assert!(sent.contains("\n\n@Kit des mods: la session « Kit des mods » de Snowkite (") && sent.contains("to: \"Kit des mods\""), "{sent}");
        server.send(&kit.id, "continue");
        let sent = server.process(0).last_sent();
        assert!(sent.contains("« Kit des mods »") && sent.ends_with("continue"), "{sent}");
        server.process(0).feed("simple-turn");
        server.manager.rest(&kit.id).await.unwrap();
        iris.feed("simple-turn");
        server.send(&asking, &format!("redemande à @{}", kit.name));
        assert_eq!(server.last_process().launch.name, "Kit des mods");
        let sent = iris.last_sent();
        assert!(sent.contains("« Kit des mods » de Snowkite (") && sent.contains("to: \"Kit des mods\""), "{sent}");
        server.manager.shutdown().await;
    })
    .await;
}

/// two sessions with the same title keep their own names as addresses
#[tokio::test(start_paused = true)]
async fn two_sessions_with_the_same_title_keep_their_names() {
    local(async {
        let world = World::new();
        let server = world.server();
        title(&server, "Salut");
        server.init().await;
        let first = server.create(json!({ "cwd": world.a(), "text": "salut" })).await;
        let second = server.create(json!({ "cwd": world.a(), "text": "salut" })).await;
        wait(1).await;
        title(&server, "");
        server.process(0).feed("simple-turn");
        server.process(1).feed("simple-turn");
        server.manager.rest(&first.id).await.unwrap();
        server.manager.rest(&second.id).await.unwrap();
        server.send(&first.id, "encore");
        server.send(&second.id, "encore");
        assert_eq!([server.process(2).launch.name.clone(), server.process(3).launch.name.clone()], [first.name, second.name]);
        server.manager.shutdown().await;
    })
    .await;
}

/// A session at work, with the keys asked of the user kept by the store.
async fn to_ask(world: &World) -> (Server, String, Rc<FakeProcess>, Rc<SecretStore>) {
    let server = world.server();
    let store = Rc::new(SecretStore::new(Box::new(|_| {}), Box::new(crate::base::now_ms), StoreOptions::default()));
    *server.deps.secrets.borrow_mut() = Some(store.clone());
    server.init().await;
    let id = server.create(json!({ "cwd": world.a(), "text": "deploy" })).await.id;
    let process = server.process(0);
    process.feed_part("simple-turn", 0, Some(3));
    (server, id, process, store)
}

fn key(name: &str, value: &str) -> Vec<SecretEntry> {
    serde_json::from_value(json!([{ "name": name, "value": value }])).expect("a key")
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

/// gives the session its address, waits for the user, then goes on with the names given only
#[tokio::test(start_paused = true)]
async fn gives_the_session_its_keys() {
    local(async {
        let world = World::new();
        let (server, id, process, store) = to_ask(&world).await;
        assert_eq!(process.launch.env.get("OPEN_SPACE_SECRETS"), Some(&format!("http://x/secrets/{id}/k")));
        let asked = server.manager.ask_secrets(&id, words(&["GEMINI_KEY"]), "the Gemini API", None).unwrap();
        let prompt = server.find(&id).permissions[0].clone();
        assert_eq!(server.find(&id).state, SessionState::Perm);
        assert_eq!(prompt.secrets, Some(words(&["GEMINI_KEY"])));
        server.manager.give_secrets(&id, Some(&prompt.request_id), &key("GEMINI_KEY", "gm-123"), &KeyConsent::default()).unwrap();
        assert_eq!(asked.await, Some(words(&["GEMINI_KEY"])));
        assert_eq!(server.find(&id).state, SessionState::Work);
        assert_eq!(server.find(&id).secrets, Some(words(&["GEMINI_KEY"])));
        assert_eq!(store.get(&id, "GEMINI_KEY", false).map(|key| key.expose().to_owned()).as_deref(), Some("gm-123"));
        let told = serde_json::to_string(&*server.deps.messages.borrow()).unwrap();
        assert!(!told.contains("gm-123"), "the value never goes to the page nor the thread");
        assert!(server.manager.give_secrets(&id, None, &[], &KeyConsent::default()).is_err(), "no key, nothing given");
        server.manager.shutdown().await;
    })
    .await;
}

/// says no when refused or when the turn ends, refuses outside a turn, and forgets the keys with the session
#[tokio::test(start_paused = true)]
async fn says_no_when_refused_or_the_turn_ends() {
    local(async {
        let world = World::new();
        let (server, id, process, store) = to_ask(&world).await;
        let manager = &server.manager;
        let refused = manager.ask_secrets(&id, words(&["A"]), "", None).unwrap();
        manager.answer(&id, &server.find(&id).permissions[0].request_id, &PermissionDecision::Deny).unwrap();
        assert_eq!(refused.await, None);
        let cut = manager.ask_secrets(&id, words(&["B"]), "", None).unwrap();
        process.feed_part("simple-turn", 3, None);
        assert_eq!(cut.await, None);
        let outside = manager.ask_secrets(&id, words(&["C"]), "", None).err().expect("refused outside a turn");
        assert!(outside.contains("pendant un tour"), "{outside}");
        manager.give_secrets(&id, None, &key("TOKEN", "t"), &KeyConsent::default()).unwrap();
        assert_eq!(server.find(&id).secrets, Some(words(&["TOKEN"])));
        manager.forget_secrets(&id, Some(&words(&["TOKEN"]))).unwrap();
        assert!(store.names(&id).is_empty());
        manager.give_secrets(&id, None, &key("TOKEN", "t"), &KeyConsent::default()).unwrap();
        manager.forget(&id, None).await.unwrap();
        assert!(store.names(&id).is_empty());
        manager.shutdown().await;
    })
    .await;
}

/// The list's own door to a session's settings and pull requests; an unknown session is said so.
#[tokio::test(start_paused = true)]
async fn asks_one_session_by_its_id() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "hi" })).await.id;
        let manager = &server.manager;
        assert_eq!(manager.set_pending(&id, &json!(["Clé Stripe à fournir"])).unwrap(), Vec::<String>::new());
        let item = server.find(&id).pending.unwrap()[0].id.clone();
        manager.dismiss_pending(&id, &item).unwrap();
        assert!(server.find(&id).pending.is_none());
        let link = json!({ "url": "https://github.com/a/b/pull/1", "forge": "github", "host": "github.com", "number": 1, "repo": "a/b", "title": "Fix", "state": "open", "checks": "none", "review": "none", "watched": false, "checkedAt": 0 });
        manager.set_pull_requests(&id, vec![serde_json::from_value(link).expect("a pull request")]);
        assert_eq!(server.find(&id).pull_requests.map(|links| links.len()), Some(1));
        server.turn(0, &id);
        manager.shell(&id, "true").await.ok();
        assert_eq!(manager.spent(&id), 0.0);
        assert_eq!(manager.spent("gone"), 0.0);
        for refused in [
            manager.set_pending("gone", &json!([])).map(|_| ()),
            manager.stop_shell("gone", "1"),
            manager.stop_task("gone", "1").await,
            manager.tune("gone", serde_json::from_value(json!({})).expect("a change")).await,
            manager.shell("gone", "true").await,
        ] {
            assert!(refused.is_err());
        }
        manager.apply_settings(&crate::base::json::Json::new()).await;
        manager.shutdown().await;
    })
    .await;
}
