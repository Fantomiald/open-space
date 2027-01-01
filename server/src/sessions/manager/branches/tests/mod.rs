//! The tests of the old `sessions-worktrees.test.ts`: sessions on a branch of their own, the whole path with a scripted
//! Claude Code and real throwaway repositories.

mod cases;
mod chosen;
mod desktop;
mod leftovers;
mod local_files;
mod queue;
mod safety;
mod session;
mod starts;

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use shared::types::{AttentionKind, GitRemote, OfficeEvent, OwnMessage, ServerMessage, SessionInfo, WorktreeInfo};
use tempfile::TempDir;

use crate::base::config::{Config, load_config};
use crate::base::environment::Environment;
use crate::claude::process::{ProcessFactory, ProcessHandle, ProcessHandlers};
use crate::git::worktrees::starts::PullStart;
use crate::scripts::shell::{Shell, ShellRunner};
use crate::sessions::manager::{ManagerDeps, SessionManager, Started, WorktreeChoices};
pub(super) use crate::sessions::session::core::tests::local;
use crate::sessions::session::core::tests::{Fake, FakeProcess, init, result};

/// What a session is asked to do.
pub(super) const TASK: &str = "Ajoute Apple Pay au checkout";

/// Told when a worktree is about to be removed.
type Removal = Box<dyn Fn(&str)>;

pub(super) struct Deps {
    config: Rc<Config>,
    home: PathBuf,
    processes: Rc<RefCell<Vec<Rc<FakeProcess>>>>,
    messages: RefCell<Vec<ServerMessage>>,
    pub before_removal: RefCell<Option<Removal>>,
    pub choices: RefCell<WorktreeChoices>,
    pub agents: RefCell<Option<PathBuf>>,
    /// the forge of the remotes is on
    pub fetches: Cell<bool>,
    pub pull: RefCell<Option<PullStart>>,
    pub linked: RefCell<Vec<String>>,
    pub attentions: RefCell<Vec<AttentionKind>>,
}

impl ManagerDeps for Deps {
    fn config(&self) -> Rc<Config> {
        self.config.clone()
    }
    fn spawn_process(&self) -> Option<ProcessFactory> {
        let processes = self.processes.clone();
        Some(Rc::new(move |launch, handlers: ProcessHandlers| {
            let process = FakeProcess::new(launch, handlers);
            processes.borrow_mut().push(process.clone());
            Rc::new(Fake(process)) as Rc<dyn ProcessHandle>
        }))
    }
    fn broadcast(&self, message: ServerMessage) {
        self.messages.borrow_mut().push(message);
    }
    fn home(&self) -> PathBuf {
        self.home.clone()
    }
    fn grace_ms(&self) -> u64 {
        20
    }
    fn worktree_choices(&self) -> WorktreeChoices {
        self.choices.borrow().clone()
    }
    fn agents_folder(&self) -> Option<PathBuf> {
        self.agents.borrow().clone()
    }
    fn may_fetch(&self, _remote: Option<&GitRemote>) -> bool {
        self.fetches.get()
    }
    fn pull_start(&self, _main_root: PathBuf, _number: f64) -> LocalBoxFuture<'static, Result<PullStart, String>> {
        let pull = self.pull.borrow().clone();
        Box::pin(async move { pull.ok_or_else(|| "no such pull request".to_owned()) })
    }
    fn link_pull(&self, _session_id: &str, url: &str) {
        self.linked.borrow_mut().push(url.to_owned());
    }
    fn on_attention(&self, kind: AttentionKind, _session: &SessionInfo) {
        self.attentions.borrow_mut().push(kind);
    }
    fn run_shell(&self) -> Option<Rc<dyn ShellRunner>> {
        let env = [("PATH", "/usr/bin:/bin"), ("SHELL", "/bin/sh")].map(|(name, value)| (name.to_owned(), value.to_owned()));
        Some(Rc::new(Shell::new(env.into_iter().collect())))
    }
    fn before_worktree_removal(&self, session_id: &str) {
        if let Some(seen) = self.before_removal.borrow().as_ref() {
            seen(session_id);
        }
    }
}

/// git as a user runs it, with an identity of its own; what it wrote, trimmed.
pub(super) fn git(cwd: impl AsRef<Path>, args: &[&str]) -> String {
    let done = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(cwd).output().expect("git runs");
    assert!(done.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&done.stderr));
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

pub(super) fn write(file: impl AsRef<Path>, text: &str) {
    std::fs::create_dir_all(file.as_ref().parent().expect("a folder")).expect("its folder");
    std::fs::write(file, text).expect("the file is written");
}

pub(super) fn read(file: impl AsRef<Path>) -> String {
    std::fs::read_to_string(file).expect("the file is read")
}

pub(super) fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

/// Writes it and commits all there is, under the message "change <file>".
pub(super) fn commit(cwd: impl AsRef<Path>, file: &str, text: &str) {
    write(cwd.as_ref().join(file), text);
    git(&cwd, &["add", "."]);
    git(&cwd, &["commit", "-q", "-m", &format!("change {file}")]);
}

pub(super) async fn until(what: &str, mut check: impl FnMut() -> bool) {
    for _ in 0..1000 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    panic!("timed out waiting for {what}");
}

/// A temporary folder under its real name: `root`, the sessions' allowed folder, and a home.
pub(super) struct World {
    /// removed with the world
    #[allow(dead_code)]
    dir: TempDir,
    pub base: PathBuf,
    pub root: PathBuf,
    pub home: PathBuf,
}

impl World {
    pub fn new() -> Self {
        let dir = TempDir::new().expect("a temporary folder");
        let base = crate::files::guard::paths::real_path(dir.path()).expect("the folder is there");
        let (root, home) = (base.join("root"), base.join("home"));
        for folder in [&root, &home] {
            std::fs::create_dir_all(folder).expect("a folder");
        }
        Self { dir, base, root, home }
    }

    /// A repository of the allowed folder, on main with one commit.
    pub fn repository(&self, name: &str) -> PathBuf {
        let repo = self.root.join(name);
        std::fs::create_dir_all(&repo).expect("a folder");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "core.autocrlf", "false"]);
        write(repo.join(".gitignore"), "node_modules/\n");
        write(repo.join("app.ts"), "export const a = 1;\n");
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        repo
    }

    /// A server started on this world's data folder, allowed in `roots`.
    pub async fn server_in(&self, roots: &Path) -> Server {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let env = Environment::from([("OFFICE_DIR".to_owned(), text(&self.base.join("data"))), ("OFFICE_ROOTS".to_owned(), text(roots))]);
        let mut config = load_config(&env, &text(&self.home), |folder| folder.exists());
        config.max_live = 8;
        config.idle_ms = 60_000;
        let deps = Rc::new(Deps {
            config: Rc::new(config),
            home: self.home.clone(),
            processes: Rc::default(),
            messages: RefCell::default(),
            before_removal: RefCell::default(),
            choices: RefCell::default(),
            agents: RefCell::default(),
            fetches: Cell::default(),
            pull: RefCell::default(),
            linked: RefCell::default(),
            attentions: RefCell::default(),
        });
        let manager = SessionManager::new(deps.clone());
        manager.init().await.expect("the list is read");
        Server { manager, deps }
    }

    pub async fn server(&self) -> Server {
        self.server_in(&self.root).await
    }
}

/// A repository "garden" with a session on a branch of its own in it, its first message sent.
pub(super) struct Garden {
    pub world: World,
    pub repo: PathBuf,
    pub server: Server,
    pub id: String,
}

pub(super) async fn garden() -> Garden {
    let world = World::new();
    let repo = world.repository("garden");
    let server = world.server().await;
    let id = server.isolated_in(&repo, TASK).await;
    Garden { world, repo, server, id }
}

pub(super) struct Server {
    pub manager: Rc<SessionManager>,
    pub deps: Rc<Deps>,
}

impl Server {
    pub async fn create(&self, options: Value) -> SessionInfo {
        self.manager.create(serde_json::from_value(options).expect("session options"), Started::default()).await.expect("the session is made")
    }

    /// A new session on a branch of its own in `folder`, its worktree ready and its first message sent.
    pub async fn isolated_in(&self, folder: &Path, text: &str) -> String {
        let id = self.create(json!({ "cwd": folder, "name": "Lina", "text": text, "isolate": {} })).await.id;
        self.ready(&id, 1).await;
        id
    }

    pub async fn ready(&self, id: &str, processes: usize) {
        until("the worktree", || self.status(id).is_some() && self.processes() == processes).await;
    }

    pub fn find(&self, id: &str) -> SessionInfo {
        self.manager.list().into_iter().find(|session| session.id == id).expect("the session is there")
    }

    pub fn worktree(&self, id: &str) -> WorktreeInfo {
        self.find(id).worktree.expect("on a branch of its own")
    }

    pub fn status(&self, id: &str) -> Option<shared::types::BranchStatus> {
        self.find(id).worktree.and_then(|worktree| worktree.status)
    }

    pub fn send(&self, id: &str, text: &str) {
        self.manager.send(id, text, Vec::new(), Vec::new(), false).expect("the message is taken");
    }

    pub fn process(&self, index: usize) -> Rc<FakeProcess> {
        self.deps.processes.borrow()[index].clone()
    }

    pub fn last_process(&self) -> Rc<FakeProcess> {
        self.deps.processes.borrow().last().expect("a process").clone()
    }

    pub fn processes(&self) -> usize {
        self.deps.processes.borrow().len()
    }

    /// One turn of Claude Code on this process, told as the conversation `id`.
    pub fn turn(&self, index: usize, id: &str) {
        let process = self.process(index);
        process.emit(init(id));
        process.emit(result("pong"));
    }

    /// The same, ended by Claude Code on an error.
    pub fn failed_turn(&self, index: usize, id: &str) {
        let process = self.process(index);
        process.emit(init(id));
        process.emit(json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "result": "", "duration_ms": 900 }));
    }

    /// A turn ended, and the branch looked at again after it.
    pub async fn turn_done(&self, index: usize, id: &str) {
        let before = self.find(id).turns;
        self.turn(index, id);
        until("the end of the turn", || self.find(id).turns.0 > before.0 && self.find(id).state.as_str() == "wait").await;
        tokio::time::sleep(Duration::from_millis(150)).await;
    }

    pub async fn ahead(&self, id: &str) {
        until("the branch status", || self.status(id).is_some_and(|status| status.ahead.0 == 1.0)).await;
    }

    /// Work committed on its branch, its turn over, then the merge asked for.
    pub async fn asked_to_merge(&self, id: &str, file: &str, text: &str) {
        commit(self.worktree(id).root, file, text);
        self.turn(0, id);
        self.ahead(id).await;
        self.manager.merge_branch(id, false).await.expect("asked");
    }

    pub async fn merged(&self, id: &str) {
        until("the merge", || self.find(id).worktree.is_none()).await;
    }

    pub async fn failed(&self, id: &str) -> Value {
        until("the failure", || self.merge_card(id).get("step") == Some(&json!("failed"))).await;
        self.merge_card(id)
    }

    /// The merge of its card as a page receives it; null when there is none.
    pub fn merge_card(&self, id: &str) -> Value {
        serde_json::to_value(self.find(id).worktree.and_then(|worktree| worktree.merge)).expect("a merge state")
    }

    pub fn events(&self, id: &str) -> Vec<Value> {
        let messages = self.deps.messages.borrow();
        let events = messages.iter().filter_map(|message| match &message.message {
            OwnMessage::Ev { session_id, ev, .. } if session_id == id => Some(ev),
            _ => None,
        });
        events.map(|ev: &OfficeEvent| serde_json::to_value(ev).expect("an event")).collect()
    }

    pub fn noted(&self, id: &str, words: &str) -> bool {
        self.events(id).iter().any(|ev| ev["k"] == "note" && ev["text"].as_str().is_some_and(|text| text.contains(words)))
    }

    pub fn branch_news(&self, id: &str, what: &str) -> bool {
        self.events(id).iter().any(|ev| ev["k"] == "branch" && ev["what"] == what)
    }

    pub async fn stop(&self) {
        self.manager.shutdown().await;
    }
}
