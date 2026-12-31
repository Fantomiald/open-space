use serde_json::{Value, json};

use super::*;
use crate::claude::process::{place_note, rename_note};

fn titles(context: &Context, title: &'static str) {
    context.deps.claude.reply("generate_session_title", json!({ "title": title }));
}

fn renames(process: &FakeProcess) -> Vec<Value> {
    asked(process, "rename_session").iter().map(|request| request["title"].clone()).collect()
}

/// asks Claude Code for a title on the first message, shows it, and drops it on a rename
#[tokio::test(start_paused = true)]
async fn asks_claude_code_for_a_title() {
    local(async {
        let context = Context::new();
        titles(&context, "Connexion Google");
        context.send("corrige la connexion google");
        wait(1).await;
        let request = json!({ "subtype": "generate_session_title", "description": "corrige la connexion google", "persist": false });
        assert_eq!(asked(&context.process(0), "generate_session_title"), [request]);
        assert_eq!(context.info().title.as_deref(), Some("Connexion Google"));
        context.process(0).feed("simple-turn");
        context.send("et la page de connexion ?");
        assert_eq!(asked(&context.process(0), "generate_session_title").len(), 1);
        context.session.rename("Zéphyrin");
        assert_eq!(context.info().title, None);
        context.process(0).feed("simple-turn");
        context.send("et le bouton ?");
        assert_eq!(asked(&context.process(0), "generate_session_title").len(), 1);
    })
    .await;
}

/// a session opened with a picture alone is titled by what its agent answers, not by the next words written to it
#[tokio::test(start_paused = true)]
async fn titles_a_session_opened_with_a_picture_by_its_answer() {
    local(async {
        let context = Context::new();
        titles(&context, "Lignes de l'encoche");
        let picture = serde_json::from_value(json!({ "mediaType": "image/png", "data": "aGVsbG8=" })).unwrap();
        context.session.send("", vec![picture], Vec::new(), false).unwrap();
        wait(1).await;
        assert!(asked(&context.process(0), "generate_session_title").is_empty());
        context.process(0).feed("simple-turn");
        wait(1).await;
        let request = json!({ "subtype": "generate_session_title", "description": "pong", "persist": false });
        assert_eq!(asked(&context.process(0), "generate_session_title"), [request]);
        context.send("go main");
        wait(1).await;
        assert_eq!(asked(&context.process(0), "generate_session_title").len(), 1);
        assert_eq!(context.info().title.as_deref(), Some("Lignes de l'encoche"));
    })
    .await;
}

/// tells the running Claude Code its new name, so other sessions see it at once
#[tokio::test(start_paused = true)]
async fn tells_the_running_claude_code_its_new_name() {
    local(async {
        let context = Context::new();
        titles(&context, "Connexion Google");
        context.send("corrige la connexion google");
        wait(1).await;
        assert_eq!(renames(&context.process(0)), ["Connexion Google"]);
        context.session.rename("Zéphyrin");
        wait(1).await;
        context.session.rename("Zéphyrin");
        assert_eq!(renames(&context.process(0)), ["Connexion Google", "Zéphyrin"]);
        context.deps.claude.refuse("rename_session");
        context.session.rename("Iris");
        wait(1).await;
        context.deps.claude.refused.borrow_mut().clear();
        context.session.rename("Iris");
        assert_eq!(renames(&context.process(0))[2..], ["Iris", "Iris"], "refused: tried again");
    })
    .await;
}

/// a session given a name keeps it: no title is asked for
#[tokio::test(start_paused = true)]
async fn a_session_given_a_name_keeps_it() {
    local(async {
        let context = Context::new();
        titles(&context, "Connexion Google");
        context.session.set().info.named = true;
        context.send("corrige la connexion google");
        wait(1).await;
        assert!(asked(&context.process(0), "generate_session_title").is_empty());
        assert_eq!(context.info().title, None);
    })
    .await;
}

/// a session renamed keeps its name after a restart: no title replaces it
#[tokio::test(start_paused = true)]
async fn a_session_renamed_keeps_its_name_after_a_restart() {
    local(async {
        let first = Context::new();
        titles(&first, "Connexion Google");
        first.send("/kit:status");
        first.process(0).feed("simple-turn");
        first.session.rename("Redesign");
        let second = restarted(first).await;
        second.send("corrige la connexion google");
        wait(1).await;
        assert!(asked(&second.process(1), "generate_session_title").is_empty());
        assert_eq!(second.info().title, None);
        assert!(second.info().named);
    })
    .await;
}

/// a new session learns its name from the system prompt; after a rename, the next plain message tells the new one
#[tokio::test(start_paused = true)]
async fn a_new_session_learns_its_name_and_its_new_one() {
    local(async {
        let context = Context::sent("bonjour");
        assert_eq!(context.process(0).sent(), ["bonjour"]);
        assert_eq!(context.info().introduced_as.as_deref(), Some("Ada"));
        let turn = || context.process(0).feed("simple-turn");
        turn();
        context.session.rename("Zéphyrin");
        context.send("/kit:status");
        assert_eq!(context.process(0).last_sent(), "/kit:status");
        turn();
        context.send("tu es qui ?");
        assert_eq!(context.process(0).last_sent(), format!("{}tu es qui ?", rename_note("Zéphyrin")));
        assert_eq!(context.info().introduced_as.as_deref(), Some("Zéphyrin"));
        turn();
        context.send("merci");
        assert_eq!(context.process(0).last_sent(), "merci");
    })
    .await;
}

/// never names a session after an external agent's quiet report
#[tokio::test(start_paused = true)]
async fn never_names_a_session_after_a_quiet_report() {
    local(async {
        let context = Context::sent("/logo");
        context.process(0).feed("simple-turn");
        context.session.send("Rapport de Codex (image): un phare rouge", Vec::new(), Vec::new(), true).unwrap();
        wait(1).await;
        assert_eq!(context.info().title, None);
    })
    .await;
}

/// titles a session on an agent through the titler, keeps its draft without an answer, and learns its repository from a command's folder
#[tokio::test(start_paused = true)]
async fn titles_a_session_on_an_agent_through_the_titler() {
    local(async {
        let context = Context::new();
        let asked: std::rc::Rc<std::cell::RefCell<Vec<String>>> = std::rc::Rc::default();
        let kept = asked.clone();
        *context.deps.titler.borrow_mut() = Some(std::rc::Rc::new(move |message: &str| {
            kept.borrow_mut().push(message.to_owned());
            let title = (message != "Salut").then(|| "Rendu Mermaid du fil".to_owned());
            Box::pin(std::future::ready(title))
        }));
        *context.deps.repo.borrow_mut() = Some(serde_json::from_value(json!({ "root": "/work/repo", "main": "/work/repo", "branch": "dev" })).unwrap());
        on_codex(&context);
        context.send("Lis /tmp/notes.md et ajoute Mermaid");
        wait(1).await;
        assert_eq!(*asked.borrow(), ["Lis /tmp/notes.md et ajoute Mermaid"]);
        assert_eq!(context.info().title.as_deref(), Some("Rendu Mermaid du fil"));
        assert!(!context.info().title_draft);
        context.process(0).emit(json!({ "type": "system", "subtype": "agent_touched", "paths": ["/work/repo"] }));
        let repo = context.info().repo.unwrap();
        assert_eq!((repo.root.as_str(), repo.branch.as_deref()), ("/work/repo", Some("dev")));
        let silent = Context::open(&context.deps);
        silent.set().info.provider = context.info().provider;
        silent.send("Salut", Vec::new(), Vec::new(), false).unwrap();
        wait(1).await;
        assert_eq!((silent.snapshot().title.as_deref(), silent.snapshot().title_draft), (Some("Salut"), true));
    })
    .await;
}

/// A title that comes after the user named the session, or once it has one of its own, changes nothing.
#[tokio::test(start_paused = true)]
async fn drops_a_title_that_comes_after_a_rename() {
    local(async {
        let context = Context::new();
        titles(&context, "Connexion Google");
        context.deps.claude.hold("generate_session_title");
        context.send("corrige la connexion google");
        context.session.rename("Zéphyrin");
        context.deps.claude.release();
        wait(1).await;
        assert_eq!((context.info().title, context.info().name.as_str()), (None, "Zéphyrin"));
    })
    .await;
}

/// The title is what the answer says, trimmed and cut as JavaScript counts it.
#[tokio::test(start_paused = true)]
async fn cuts_a_long_title() {
    local(async {
        let context = Context::new();
        context.deps.claude.reply("generate_session_title", json!({ "title": format!("  {}  ", "é".repeat(200)) }));
        context.send("un long titre");
        wait(1).await;
        assert_eq!(context.info().title.unwrap(), "é".repeat(120));
    })
    .await;
}

/// Moved to another folder only with its process stopped, it is told where it now is with its next message.
#[tokio::test(start_paused = true)]
async fn moves_to_another_folder_with_its_process_stopped() {
    local(async {
        let context = Context::sent("hi");
        context.process(0).feed("simple-turn");
        let worktree = context.deps.dir.path().join("worktree-a");
        std::fs::create_dir_all(&worktree).unwrap();
        let worktree = worktree.to_string_lossy().into_owned();
        assert!(context.session.relocate(&worktree, None).is_err(), "its process still runs");
        context.session.stop_for_move(crate::i18n::st().sessions.stopped.moved).await;
        assert_eq!(*context.process(0).stop_calls.borrow(), [2000]);
        assert_eq!(context.state(), "wait");
        let info: shared::types::WorktreeInfo =
            serde_json::from_value(json!({ "branch": "os/ada", "base": "main", "root": worktree, "mainRoot": "/work", "home": worktree })).unwrap();
        context.session.relocate(&worktree, Some(info.clone())).unwrap();
        assert_eq!((context.info().cwd, context.info().worktree), (worktree.clone(), Some(info.clone())));
        context.send("go on");
        assert_eq!(context.process(1).launch.cwd, worktree);
        assert_eq!(context.process(1).last_sent(), format!("{}go on", place_note(&worktree, Some(&info))));
        context.session.set_worktree(None);
        assert_eq!(context.info().worktree, None);
    })
    .await;
}
