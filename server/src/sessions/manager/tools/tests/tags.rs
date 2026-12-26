//! Automatic tags, a tag renamed everywhere, and the headline of a finished turn.

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::json;
use shared::types::{Language, SavedTag};
use tokio::sync::oneshot;

use super::*;

/// The messages a tagger was asked about, and the answer it still owes.
#[derive(Default)]
struct Tagging {
    asked: Rc<RefCell<Vec<String>>>,
    owed: Rc<RefCell<Option<oneshot::Sender<Option<String>>>>>,
}

impl Tagging {
    fn on(server: &Server, enabled: bool) -> Self {
        let tagging = Self::default();
        let (asked, owed) = (tagging.asked.clone(), tagging.owed.clone());
        *server.deps.tagger.borrow_mut() = Some(Rc::new(move |message: &str, _: &str, _: &[SavedTag]| {
            asked.borrow_mut().push(message.to_owned());
            let (answer, answered) = oneshot::channel();
            *owed.borrow_mut() = Some(answer);
            Box::pin(async move { answered.await.unwrap_or_default() })
        }));
        server.deps.auto_tag.set(enabled);
        tagging
    }

    async fn answer(&self, tag: &str) {
        let owed = self.owed.borrow_mut().take().expect("a tag is asked for");
        let _ = owed.send(Some(tag.to_owned()));
        wait(1).await;
    }

    fn asked(&self) -> Vec<String> {
        self.asked.borrow().clone()
    }
}

/// A tagger that answers at once, and what it was offered.
fn answering(server: &Server, tag: &'static str) -> Rc<RefCell<Vec<Vec<SavedTag>>>> {
    let offered: Rc<RefCell<Vec<Vec<SavedTag>>>> = Rc::default();
    let seen = offered.clone();
    *server.deps.tagger.borrow_mut() = Some(Rc::new(move |_: &str, _: &str, choices: &[SavedTag]| {
        seen.borrow_mut().push(choices.to_vec());
        Box::pin(async move { Some(tag.to_owned()) })
    }));
    server.deps.auto_tag.set(true);
    offered
}

fn saved(list: serde_json::Value) -> Vec<SavedTag> {
    serde_json::from_value(list).expect("tags")
}

fn tags(server: &Server, id: &str) -> Option<Vec<String>> {
    server.find(id).tags
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_owned()).collect()
}

/// tags a new session from its first message only, when the setting is on
#[tokio::test(start_paused = true)]
async fn tags_from_the_first_message_only() {
    local(async {
        let world = World::new();
        let server = world.server();
        let tagging = Tagging::on(&server, true);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "refais le paywall" })).await.id;
        assert_eq!(tagging.asked(), ["refais le paywall"]);
        tagging.answer("paywall").await;
        assert_eq!(tags(&server, &id), Some(words(&["paywall"])));
        server.turn(0, &id);
        server.send(&id, "et le bouton aussi");
        assert_eq!(tagging.asked().len(), 1);
        server.manager.shutdown().await;
    })
    .await;
}

/// asks once per turn what a finished session nobody read came to, from what its agent said
#[tokio::test(start_paused = true)]
async fn asks_once_per_turn_what_it_came_to() {
    local(async {
        let world = World::new();
        let server = world.server();
        let asked: Rc<RefCell<Vec<(String, Language)>>> = Rc::default();
        let seen = asked.clone();
        *server.deps.result_writer.borrow_mut() = Some(Rc::new(move |said: &str, language: &Language| {
            seen.borrow_mut().push((said.to_owned(), language.clone()));
            Box::pin(async { Some("Le panier marche.".to_owned()) })
        }));
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "corrige le panier" })).await.id;
        server.manager.write_results(0.0, &Language::Fr).await;
        assert!(asked.borrow().is_empty());
        server.process(0).emit(
            json!({ "type": "assistant", "session_id": id, "message": { "id": "m1", "role": "assistant", "content": [{ "type": "text", "text": "Le panier est corrigé." }] } }),
        );
        server.turn(0, &id);
        wait(100).await;
        server.manager.write_results(0.0, &Language::Fr).await;
        server.manager.write_results(0.0, &Language::Fr).await;
        assert_eq!(*asked.borrow(), [("Le panier est corrigé.".to_owned(), Language::Fr)]);
        let result = server.find(&id).result.expect("a result");
        assert_eq!((result.text.as_str(), result.turn.0), ("Le panier marche.", 1.0));
        server.manager.shutdown().await;
    })
    .await;
}

/// gives the tagger the user's tags
#[tokio::test(start_paused = true)]
async fn gives_the_tagger_the_users_tags() {
    local(async {
        let world = World::new();
        let server = world.server();
        let choices = saved(json!([{ "name": "Pro", "hint": "le travail" }, { "name": "Perso", "hint": "" }]));
        let offered = answering(&server, "Pro");
        *server.deps.tag_choices.borrow_mut() = choices.clone();
        *server.deps.tag_fallback.borrow_mut() = "suggest".to_owned();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "refais le paywall" })).await.id;
        wait(1).await;
        assert_eq!(*offered.borrow(), [choices]);
        assert_eq!(tags(&server, &id), Some(words(&["Pro"])));
        server.manager.shutdown().await;
    })
    .await;
}

/// suggests a tag outside the user's ones, or puts none, as set
#[tokio::test(start_paused = true)]
async fn suggests_a_tag_outside_the_users_or_puts_none() {
    local(async {
        for fallback in ["suggest", "none"] {
            let world = World::new();
            let server = world.server();
            answering(&server, "tilt");
            *server.deps.tag_choices.borrow_mut() = saved(json!([{ "name": "Pro", "hint": "" }]));
            *server.deps.tag_fallback.borrow_mut() = fallback.to_owned();
            server.init().await;
            let id = server.create(json!({ "cwd": world.a(), "text": "les captures de Tilt" })).await.id;
            wait(1).await;
            assert_eq!(tags(&server, &id), None);
            assert_eq!(server.find(&id).suggested_tag, (fallback == "suggest").then(|| "tilt".to_owned()));
            if fallback == "suggest" {
                server.manager.dismiss_suggested_tag(&id).unwrap();
                assert_eq!(server.find(&id).suggested_tag, None);
                server.manager.set_tags(&id, &words(&["tilt"]), false).unwrap();
                assert_eq!(server.find(&id).suggested_tag, None);
            }
            server.manager.shutdown().await;
        }
    })
    .await;
}

/// keeps a tag the user put meanwhile, waits for a message with words, and asks nothing when off
#[tokio::test(start_paused = true)]
async fn keeps_a_tag_the_user_put_meanwhile() {
    local(async {
        let world = World::new();
        let server = world.server();
        let tagging = Tagging::on(&server, true);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "/model" })).await.id;
        assert!(tagging.asked().is_empty());
        server.process(0).feed("simple-turn");
        server.send(&id, "la page de vente");
        server.manager.set_tags(&id, &words(&["vente"]), true).unwrap();
        tagging.answer("landing").await;
        assert_eq!(tags(&server, &id), Some(words(&["vente"])));
        server.manager.shutdown().await;

        let second = World::new();
        let server = second.server();
        let off = Tagging::on(&server, false);
        server.init().await;
        server.create(json!({ "cwd": second.a(), "text": "refais le paywall" })).await;
        assert!(off.asked().is_empty());
        server.manager.shutdown().await;
    })
    .await;
}

/// tags a session started by a slash command from what follows its name
#[tokio::test(start_paused = true)]
async fn tags_a_slash_command_from_what_follows() {
    local(async {
        let world = World::new();
        let server = world.server();
        let tagging = Tagging::on(&server, true);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "/ticket PROJ-1351 (travaille dans un worktree)" })).await.id;
        assert_eq!(tagging.asked(), ["PROJ-1351 (travaille dans un worktree)"]);
        tagging.answer("PROJ-1351").await;
        assert_eq!(tags(&server, &id), Some(words(&["PROJ-1351"])));
        server.manager.shutdown().await;
    })
    .await;
}

/// takes the tags off on /clear and tags the new conversation from its first plain message
#[tokio::test(start_paused = true)]
async fn tags_the_new_conversation_after_clear() {
    local(async {
        let world = World::new();
        let server = world.server();
        let tagging = Tagging::on(&server, true);
        server.init().await;
        let id = server.create(json!({ "cwd": world.a(), "text": "refais le paywall" })).await.id;
        tagging.answer("paywall").await;
        server.turn(0, &id);
        server.send(&id, "/clear");
        server.turn(0, "new-conversation");
        assert_eq!(tags(&server, &id), None);
        server.send(&id, "la page de vente");
        assert_eq!(tagging.asked(), ["refais le paywall", "la page de vente"]);
        tagging.answer("vente").await;
        assert_eq!(tags(&server, &id), Some(words(&["vente"])));
        server.manager.shutdown().await;
    })
    .await;
}

/// renames a tag on every session that has it, kept across a restart
#[tokio::test(start_paused = true)]
async fn renames_a_tag_everywhere() {
    local(async {
        let world = World::new();
        let first = world.server();
        first.init().await;
        let mut ids = Vec::new();
        for _ in 0..3 {
            ids.push(first.create(json!({ "cwd": world.a(), "text": "hi" })).await.id);
        }
        for (id, set) in ids.iter().zip([&["Pro", "PDF"][..], &["Work", "pro"], &["Perso"]]) {
            first.manager.set_tags(id, &words(set), false).unwrap();
        }
        first.manager.rename_tag("pro", "work").unwrap();
        first.manager.shutdown().await;
        let second = world.server();
        second.init().await;
        assert_eq!(tags(&second, &ids[0]), Some(words(&["work", "PDF"])));
        assert_eq!(tags(&second, &ids[1]), Some(words(&["Work"])));
        assert_eq!(tags(&second, &ids[2]), Some(words(&["Perso"])));
        second.manager.shutdown().await;
    })
    .await;
}

/// The user's marks by hand: a section chosen, a tag taken off.
#[tokio::test(start_paused = true)]
async fn remembers_what_was_done_by_hand() {
    local(async {
        let world = World::new();
        let server = world.server();
        server.init().await;
        let id = server.create(json!({ "cwd": world.a() })).await.id;
        server.manager.section_by_hand(&id);
        assert!(server.find(&id).manual.is_some_and(|manual| manual.section));
        server.manager.section_by_hand("gone");
        assert!(server.manager.set_tags("gone", &[], false).is_err());
        server.manager.shutdown().await;
    })
    .await;
}
