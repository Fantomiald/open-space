//! The made-up home every test of this file shares nothing of: each writes its own.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};
use shared::types::{CacheRebuildCause, Conversation, Num};

use super::conversations::*;
use crate::base::claude_folders::project_folder;
#[cfg(unix)]
use crate::base::claude_folders::project_key;
use crate::claude::transcripts::last_branch;

const CWD: &str = "/Users/me/code/my_app";
const A: &str = "0552561c-ed98-44d9-97f9-e8b3abc2bf14";
const B: &str = "c0e9b38f-6acd-4694-a6dd-7a19abdba4f6";

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> &Path {
        self.0.path()
    }

    fn project(&self, cwd: &str) -> PathBuf {
        let folder = project_folder(cwd, self.path());
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn write(&self, cwd: &str, id: &str, records: &[Value]) {
        let lines: Vec<String> = records.iter().map(Value::to_string).collect();
        fs::write(self.project(cwd).join(format!("{id}.jsonl")), lines.join("\n")).unwrap();
    }

    async fn list(&self, cwd: &str, exclude: &[&str]) -> Vec<Conversation> {
        list_conversations(Reach::folder(cwd), ids(exclude), self.path().to_owned()).await
    }

    async fn search_with(&self, cwd: &str, query: &str, exclude: &[&str], tags: &[(&str, &[&str])], limits: SearchLimits) -> Result<Vec<Conversation>, CalledOff> {
        let tags: HashMap<String, Vec<String>> = tags.iter().map(|(id, tags)| ((*id).to_owned(), tags.iter().map(|tag| (*tag).to_owned()).collect())).collect();
        search_conversations(Reach::folder(cwd), query.to_owned(), ids(exclude), self.path().to_owned(), tags, limits).await
    }

    async fn search(&self, cwd: &str, query: &str) -> Vec<Conversation> {
        self.search_with(cwd, query, &[], &[], SearchLimits::default()).await.unwrap()
    }
}

fn ids(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn said(content: &str) -> Value {
    json!({ "type": "user", "message": { "role": "user", "content": content } })
}

fn answered(text: &str) -> Value {
    json!({ "type": "assistant", "message": { "content": [{ "type": "text", "text": text }] } })
}

fn tool_result(content: &str) -> Value {
    json!({ "type": "user", "message": { "content": [{ "type": "tool_result", "content": content }] } })
}

fn custom(title: &str) -> Value {
    json!({ "type": "custom-title", "customTitle": title, "sessionId": A })
}

fn titles(found: &[Conversation]) -> Vec<&str> {
    found.iter().map(|conversation| conversation.title.as_str()).collect()
}

fn found_ids(found: &[Conversation]) -> Vec<&str> {
    found.iter().map(|conversation| conversation.id.as_str()).collect()
}

fn matched(found: &Conversation) -> &str {
    &found.r#match.as_ref().unwrap().text
}

/// The home of the first tests: a conversation, an empty one, and a file that is none.
fn first_home() -> Home {
    let home = Home::new();
    let records = [
        json!({ "type": "last-prompt", "sessionId": A }),
        json!({ "type": "user", "isMeta": true, "message": { "role": "user", "content": "<local-command-caveat>…" } }),
        said("<command-name>/model</command-name>"),
        said("Compare les deux flows Atlas"),
        json!({ "type": "ai-title", "aiTitle": "Atlas business flows comparison" }),
        json!({ "type": "assistant", "message": { "content": [{ "type": "thinking", "thinking": "…" }, { "type": "text", "text": "Le premier est plus simple." }] } }),
        tool_result("x"),
    ];
    let folder = home.project(CWD);
    let lines: Vec<String> = records.iter().map(Value::to_string).chain(["not json".to_owned()]).collect();
    fs::write(folder.join(format!("{A}.jsonl")), lines.join("\n")).unwrap();
    home.write(CWD, B, &[json!({ "type": "queue-operation" })]);
    fs::write(folder.join("notes.txt"), "x").unwrap();
    home
}

/// lists the conversations with their title and first message, without empty ones or those already open
#[tokio::test]
async fn lists_the_conversations() {
    let home = first_home();
    let found = home.list(CWD, &[]).await;
    let shown: Vec<_> = found.iter().map(|c| (c.id.as_str(), c.title.as_str(), c.preview.as_str())).collect();
    assert_eq!(shown, [(A, "Atlas business flows comparison", "Compare les deux flows Atlas")]);
    assert!(found[0].updated_at.0 > 0.0);
    assert!(home.list(CWD, &[A]).await.is_empty());
    assert!(home.list("/nowhere", &[]).await.is_empty());
}

/// finds the conversations whose messages hold every word, whatever their case and accents, with the latest such message
#[tokio::test]
async fn finds_the_conversations_that_hold_every_word() {
    let home = Home::new();
    let searched = "/Users/me/code/searched";
    home.write(
        searched,
        A,
        &[
            custom("PL"),
            said("Est-ce que PROJ-1539 est faisable ?"),
            said("et PROJ-1569 avis ?"),
            answered("Le Déploiement de PROJ-1569 attend la variable."),
            tool_result("déploiement proj-1539 dans un outil"),
        ],
    );
    let found = home.search(searched, "proj-1569 deploiement").await;
    assert_eq!(found[0].title, "PL · Est-ce que PROJ-1539 est faisable ?");
    let hit = found[0].r#match.as_ref().unwrap();
    let units: Vec<u16> = hit.text.encode_utf16().collect();
    let word = String::from_utf16_lossy(&units[hit.start.0 as usize..(hit.start.0 + hit.length.0) as usize]);
    assert_eq!(word, "PROJ-1569", "the first word, when the words are not side by side");
    assert_eq!(matched(&home.search(searched, "PROJ-1569").await[0]), "Le Déploiement de PROJ-1569 attend la variable.");
    assert_eq!(matched(&home.search(searched, "DÉPLOIEMENT proj-1569").await[0]), "Le Déploiement de PROJ-1569 attend la variable.");
    assert!(home.search(searched, "proj-1539 déploiement").await.is_empty(), "only a tool result holds both words");
    assert!(home.search_with(searched, "PROJ-1569", &[A], &[], SearchLimits::default()).await.unwrap().is_empty());
    assert!(home.search(searched, "  ").await.is_empty());
}

/// keeps the latest matching message of a file read in several pieces, where most lines match
#[tokio::test]
async fn keeps_the_latest_match_of_a_file_read_in_pieces() {
    let home = Home::new();
    let searched = "/Users/me/code/large";
    let filler = tool_result(&format!("le build {}", "x".repeat(1000)));
    let mut records = vec![said("Corrige le build du matin")];
    records.extend(std::iter::repeat_n(filler, 20_000));
    records.push(said("Relance le build du soir"));
    home.write(searched, A, &records);
    assert_eq!(matched(&home.search(searched, "le build").await[0]), "Relance le build du soir");
}

/// stops a search once its bytes are spent, and throws once it is called off
#[tokio::test]
async fn stops_a_search_once_its_bytes_are_spent() {
    let home = Home::new();
    let searched = "/Users/me/code/budget";
    home.write(searched, A, &[said("Relance le build")]);
    let spent = |bytes| SearchLimits { bytes, ..SearchLimits::default() };
    assert_eq!(home.search_with(searched, "build", &[], &[], spent(1)).await.unwrap().len(), 1, "the piece read is searched");
    assert!(home.search_with(searched, "build", &[], &[], spent(0)).await.unwrap().is_empty());
    let called_off = Arc::new(AtomicBool::new(false));
    called_off.store(true, Ordering::Relaxed);
    let limits = SearchLimits { called_off, ..SearchLimits::default() };
    assert_eq!(home.search_with(searched, "build", &[], &[], limits).await, Err(CalledOff));
}

/// finds first the conversations whose kept tags hold every word, even when no message does
#[tokio::test]
async fn finds_first_the_conversations_whose_tags_hold_every_word() {
    let home = Home::new();
    let searched = "/Users/me/code/tagged";
    home.write(searched, A, &[said("Corrige le build")]);
    home.write(searched, B, &[said("Le build de PROJ-1576 casse")]);
    let tags: &[(&str, &[&str])] = &[(A, &["PROJ-1576", "Acme"])];
    let found = home.search_with(searched, "proj-1576", &[], tags, SearchLimits::default()).await.unwrap();
    let shown: Vec<_> = found.iter().map(|c| (c.id.as_str(), c.r#match.is_some())).collect();
    assert_eq!(shown, [(A, false), (B, true)]);
    let none = home.search_with(searched, "acme build", &[], tags, SearchLimits::default()).await.unwrap();
    assert!(none.is_empty(), "every word in the tags, or every word in one message");
    assert!(home.search_with(searched, "proj-1576", &[A, B], tags, SearchLimits::default()).await.unwrap().is_empty());
}

/// puts the name of a Snowkite session (its custom title) before what it was asked
#[tokio::test]
async fn puts_the_name_of_a_session_before_what_it_was_asked() {
    let home = Home::new();
    let named = "/Users/me/code/named";
    home.write(named, A, &[custom("Margot"), said("Corrige le bug du login")]);
    assert_eq!(titles(&home.list(named, &[]).await), ["Margot · Corrige le bug du login"]);
    home.write(named, A, &[custom("Session 1"), said("Corrige le bug du login")]);
    let found = home.list(named, &[]).await;
    assert_eq!((titles(&found), found[0].name.as_deref()), (vec!["Corrige le bug du login"], None));
}

/// lists the conversations of the folder's worktrees (Claude Desktop's), and copies one to the folder to reopen it
#[tokio::test]
async fn lists_and_copies_the_conversations_of_the_worktrees() {
    let home = Home::new();
    let repo = "/Users/me/code/desktop";
    let c = "7d1c2e3f-0a1b-4c2d-8e3f-9a0b1c2d3e4f";
    let tree = "/Users/me/code/desktop/.claude/worktrees/fix-login-1a2b3c";
    home.write(tree, c, &[custom("Réparer le login"), said("Le login plante")]);
    let worktree = home.project(tree);
    fs::create_dir_all(worktree.join(c).join("subagents")).unwrap();
    fs::write(worktree.join(c).join("subagents/agent-1.jsonl"), "{}\n").unwrap();
    home.write(&format!("{repo}-other"), B, &[json!({ "type": "user", "message": { "content": "ailleurs" } })]);

    let found = home.list(repo, &[]).await;
    assert_eq!((found_ids(&found), titles(&found), found[0].name.as_deref()), (vec![c], vec!["Réparer le login"], None));
    assert_eq!(found_ids(&home.search(repo, "login").await), [c]);
    assert_eq!(worktree_transcript(repo, c, home.path()), Some(worktree.clone()));
    assert!(import_conversation(repo, c, home.path()).await.unwrap());
    let folder = project_folder(repo, home.path());
    assert!(folder.join(format!("{c}.jsonl")).exists());
    assert!(folder.join(c).join("subagents/agent-1.jsonl").exists());
    assert!(worktree.join(format!("{c}.jsonl")).exists(), "the Desktop session keeps its own");
    assert!(!import_conversation(repo, c, home.path()).await.unwrap());
    assert_eq!(found_ids(&home.list(repo, &[]).await), [c], "listed once");
}

/// reads the last exchanges, what the user said and what Claude answered
#[test]
fn reads_the_last_exchanges() {
    let home = first_home();
    let exchanges = last_exchanges(CWD, A, 8, home.path());
    assert_eq!(
        exchanges,
        [Exchange { who: Who::User, text: "Compare les deux flows Atlas".into() }, Exchange { who: Who::Assistant, text: "Le premier est plus simple.".into() },]
    );
    assert_eq!(last_exchanges(CWD, A, 1, home.path()), exchanges[1..]);
    assert!(last_exchanges(CWD, "../etc", 8, home.path()).is_empty());
}

/// reads how full the context was: the last answer of the main thread, or what a compaction left
#[test]
fn reads_how_full_the_context_was() {
    let home = first_home();
    let c = "2f0c8d3e-5b1a-4c7e-9d2f-6a8b0c1e3f57";
    let usage = |input: u32| json!({ "input_tokens": 2, "cache_creation_input_tokens": input, "cache_read_input_tokens": 1000, "output_tokens": 8 });
    let answer = json!({ "type": "assistant", "message": { "model": "claude-opus-5-5", "usage": usage(40_000) } });
    home.write(CWD, c, &[answer.clone(), json!({ "type": "assistant", "isSidechain": true, "message": { "model": "claude-haiku-5-5", "usage": usage(5) } })]);
    let context = |used: f64| Some(ContextUsed { used, model: "claude-opus-5-5".into() });
    assert_eq!(last_use(CWD, c, home.path()).context, context(41_010.0));
    home.write(CWD, c, &[answer, json!({ "type": "system", "subtype": "compact_boundary", "compactMetadata": { "trigger": "manual", "preTokens": 41_010, "postTokens": 5250 } })]);
    assert_eq!(last_use(CWD, c, home.path()).context, context(5250.0));
    assert_eq!(last_use(CWD, B, home.path()).context, None, "no answer yet");
    assert_eq!(last_use(CWD, "../etc", home.path()).context, None);
}

/// reads the prompt cache of the main thread: one request per answer, sent when the entry before it was written
#[test]
fn reads_the_prompt_cache_of_the_main_thread() {
    let home = Home::new();
    let c = "7d1e2f30-4a5b-4c6d-8e9f-0a1b2c3d4e5f";
    let usage = |read: u32, written: u32| json!({ "input_tokens": 2, "cache_read_input_tokens": read, "cache_creation_input_tokens": written, "cache_creation": { "ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": written }, "output_tokens": 10 });
    let answer =
        |id: &str, time: &str, read, written| json!({ "type": "assistant", "timestamp": time, "message": { "id": id, "model": "claude-opus-5-5", "usage": usage(read, written) } });
    home.write(CWD, c, &[
        json!({ "type": "user", "timestamp": "2026-11-20T10:00:00.000Z", "message": { "content": "go" } }),
        answer("m1", "2026-11-20T10:00:05.000Z", 0, 20_000),
        answer("m1", "2026-11-20T10:00:06.000Z", 0, 20_000),
        json!({ "type": "assistant", "isSidechain": true, "timestamp": "2026-11-20T10:00:07.000Z", "message": { "id": "s1", "model": "claude-haiku-5-5", "usage": usage(0, 9) } }),
        json!({ "type": "user", "timestamp": "2026-11-20T12:00:00.000Z", "message": { "content": [{ "type": "tool_result", "content": "x" }] } }),
        answer("m2", "2026-11-20T12:00:04.000Z", 0, 20_100),
    ]);
    let cache = last_use(CWD, c, home.path()).cache.unwrap();
    let requests: Vec<_> = cache.requests.iter().map(|r| (r.at, r.model.as_str(), r.read, r.write)).collect();
    let at = |time: &str| Num(time.parse::<jiff::Timestamp>().unwrap().as_millisecond() as f64);
    assert_eq!(
        requests,
        [(at("2026-11-20T10:00:00Z"), "claude-opus-5-5", Num(0.0), Num(20_000.0)), (at("2026-11-20T12:00:00Z"), "claude-opus-5-5", Num(0.0), Num(20_100.0)),],
        "the repeated block and the sub-agent left out"
    );
    assert_eq!(cache.requests[1].rebuild, Some(CacheRebuildCause::Idle), "sent two hours after a cache kept one hour");
}

#[test]
fn reads_the_branch_and_the_name_a_conversation_ended_on() {
    let home = Home::new();
    home.write(CWD, A, &[custom("First"), json!({ "type": "user", "gitBranch": "main" }), custom("Last"), json!({ "type": "user", "gitBranch": "feat/x" })]);
    let folder = project_folder(CWD, home.path());
    assert_eq!(last_branch(&folder, A), "feat/x");
    assert_eq!(last_name(CWD, A, home.path()).as_deref(), Some("Last"));
    assert_eq!((last_branch(&folder, B), last_name(CWD, B, home.path())), (String::new(), None));
    assert_eq!((last_branch(&folder, "../x"), last_name(CWD, "../x", home.path())), (String::new(), None));
}

/// A long file is read by its ends: the title from its start when its end holds none, and the line cut at either end is left.
#[test]
fn reads_the_two_ends_of_a_long_file() {
    let home = Home::new();
    let filler = tool_result(&"x".repeat(2000));
    let mut records = vec![custom("From the start")];
    records.extend(std::iter::repeat_n(filler, 600));
    records.push(answered("the end"));
    home.write(CWD, A, &records);
    assert_eq!(last_name(CWD, A, home.path()).as_deref(), Some("From the start"));
    assert_eq!(last_exchanges(CWD, A, 8, home.path()), [Exchange { who: Who::Assistant, text: "the end".into() }]);
}

/// the message a conversation is resumed at to go back before one of its thread's: the answer before it
#[tokio::test]
async fn finds_the_answer_before_a_message_of_the_thread() {
    let home = Home::new();
    let answer = |uuid: &str| json!({ "type": "assistant", "uuid": uuid, "message": { "role": "assistant", "content": [{ "type": "text", "text": "ok" }] } });
    let ask = |uuid: &str, text: &str| json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": text } });
    let tool = json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result", "content": "one" }] } });
    home.write(CWD, A, &[ask("u1", "(a note of Snowkite)\n\none"), answer("a1"), tool, ask("u2", "two"), answer("a2"), ask("u3", "three"), answer("a3")]);
    let asks = ["one".to_owned(), "two".to_owned(), "three".to_owned()];
    let before = |index: usize, until: Option<&str>| message_before(CWD.to_owned(), A.to_owned(), asks.to_vec(), index, until.map(str::to_owned), home.path().to_owned());
    assert_eq!(before(0, None).await, Some(None), "nothing came before the first");
    assert_eq!(before(1, None).await, Some(Some("a1".to_owned())));
    assert_eq!(before(2, None).await, Some(Some("a2".to_owned())), "matched from the last one");
    assert_eq!(before(2, Some("a2")).await, None, "read up to that message only");
    assert_eq!(message_before(CWD.to_owned(), B.to_owned(), asks.to_vec(), 0, None, home.path().to_owned()).await, None, "no transcript");
}

/// the memory an added account links to is given by its real path, a worktree's being that of its repository; nothing is
/// given for a config folder of its own, a memory that is not there, or a folder the user chose
#[cfg(unix)]
#[test]
fn finds_the_real_folder_of_a_linked_memory() {
    let home = Home::new();
    let root = home.path().canonicalize().unwrap();
    let (main, account, repo) = (root.join(".claude"), root.join("account"), root.join("app"));
    let (worktree, entry) = (root.join("app-fix"), repo.join(".git/worktrees/app-fix"));
    for folder in [&account, &worktree, &entry, &repo.join("src"), &root.join("loose")] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(worktree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
    fs::write(entry.join("commondir"), "../..\n").unwrap();
    fs::write(entry.join("gitdir"), format!("{}\n", worktree.join(".git").display())).unwrap();
    let memory = main.join("projects").join(project_key(repo.to_str().unwrap())).join("memory");
    fs::create_dir_all(&memory).unwrap();
    std::os::unix::fs::symlink(main.join("projects"), account.join("projects")).unwrap();

    for folder in [&repo, &repo.join("src"), &worktree] {
        assert_eq!(linked_memory(&account, folder), Some(memory.clone()), "{}", folder.display());
    }
    assert_eq!(linked_memory(&main, &repo), None, "not a link");
    assert_eq!(linked_memory(&account, &root.join("loose")), None, "no memory there");
    fs::write(account.join("settings.json"), r#"{ "autoMemoryDirectory": "~/notes" }"#).unwrap();
    assert_eq!(linked_memory(&account, &repo), None, "the user chose its folder");
}

const C: &str = "019a1b2c-3d4e-7f60-8a9b-0c1d2e3f4a5b";

fn rollout(home: &Home, id: &str, cwd: &str, originator: &str, source: &Value) {
    let day = home.path().join(".codex/sessions/2026/12/30");
    fs::create_dir_all(&day).unwrap();
    let records = [
        json!({ "type": "session_meta", "payload": { "id": id, "cwd": cwd, "originator": originator, "source": source } }),
        json!({ "type": "event_msg", "payload": { "type": "user_message", "message": "Port the cart" } }),
        json!({ "type": "event_msg", "payload": { "type": "agent_message", "message": "Ported." } }),
    ];
    fs::write(day.join(format!("rollout-2026-12-30T10-00-00-{id}.jsonl")), records.map(|record| record.to_string()).join("\n")).unwrap();
}

async fn reached(home: &Home, reach: Reach) -> Vec<Conversation> {
    list_conversations(reach, HashSet::new(), home.path().to_owned()).await
}

#[tokio::test]
async fn lists_the_conversations_of_every_folder_allowed() {
    let home = Home::new();
    let placed = |cwd: &str, text: &str| json!({ "type": "user", "cwd": cwd, "message": { "role": "user", "content": text } });
    let (site, outside) = ("/Users/me/code/site", "/Users/me/codex/other");
    home.write(CWD, A, &[placed(CWD, "Fix the cart")]);
    home.write(site, B, &[placed(site, "Write the page")]);
    home.write(outside, C, &[placed(outside, "Not to be seen")]);
    let everywhere = Reach { cwd: CWD.to_owned(), everywhere: Some(vec![PathBuf::from("/Users/me/code")]), codex: false };
    let mut found: Vec<_> = reached(&home, everywhere).await.into_iter().map(|c| (c.title, c.cwd)).collect();
    found.sort();
    assert_eq!(found, [("Fix the cart".to_owned(), Some(CWD.to_owned())), ("Write the page".to_owned(), Some(site.to_owned()))]);
}

#[tokio::test]
async fn lists_the_conversations_of_codex() {
    let home = Home::new();
    let (own, helper) = ("019a1b2c-3d4e-7f60-8a9b-0c1d2e3f4a5c", "019a1b2c-3d4e-7f60-8a9b-0c1d2e3f4a5d");
    rollout(&home, C, CWD, "codex_cli_rs", &json!("cli"));
    rollout(&home, own, CWD, "Snowkite", &json!("vscode"));
    rollout(&home, helper, CWD, "codex_cli_rs", &json!({ "subagent": "review" }));
    let found = reached(&home, Reach { codex: true, ..Reach::folder(CWD) }).await;
    assert_eq!(found.iter().map(|c| (c.id.as_str(), c.title.as_str(), c.provider.as_deref())).collect::<Vec<_>>(), [(C, "Port the cart", Some("codex"))]);
    assert!(reached(&home, Reach::folder(CWD)).await.is_empty());
    assert!(reached(&home, Reach { codex: true, ..Reach::folder("/elsewhere") }).await.is_empty());
    let (cwd, title, exchanges) = codex_conversation(C.to_owned(), home.path().to_owned(), 10).await.unwrap();
    assert_eq!((cwd.as_str(), title.as_str(), exchanges.len()), (CWD, "Port the cart", 2));
    assert!(codex_conversation(A.to_owned(), home.path().to_owned(), 10).await.is_none());
}
