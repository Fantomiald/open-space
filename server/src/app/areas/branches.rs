//! Branches: what a folder has in git, the branch of a session merged, asked for review or dropped, the cleaning panel,
//! the Git panel with its autopilot, and the pull requests in detail with their pilots. The questions of the usage limits are answered by the sessions.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use shared::types::{
    AttentionKind, BranchAction, ClientMessage, Forge, GitAction, GitFile, GitOutcome, GitState, GitStyle, MergeMethod, OwnMessage, PilotMode, PrAction, PullRequestLink,
    SessionInfo, ToastKind,
};
use tokio::task::spawn_local;
use tokio::time::sleep;

use super::sessions::writer;
use super::{Area, Asker};
use crate::app::App;
use crate::app::hub::Hub;
use crate::base;
use crate::base::environment::build_claude_environment;
use crate::claude::asides::{ask_within, haiku_args, read_haiku_answer};
use crate::files::guard::paths::resolve_allowed_directory;
use crate::git::changes::detail::{GhRunner, GithubPullRequests};
use crate::git::changes::forges::{Forges, run_cli};
use crate::git::changes::pilot::{Github, PilotDeps, Pilots};
use crate::git::changes::pull_requests::{Asked, PULL_REQUEST_POLL};
use crate::git::changes::run::CliResult;
use crate::git::changes::shell_runs::ShellRun;
use crate::git::changes::{logged_files, shell_runs, written_files};
use crate::git::panel::autopilot::{Autopilot, AutopilotDeps, PullRequestPilots};
use crate::git::panel::{GitPanel, PanelDeps, Writing};
use crate::git::repo::{done, failed};
use crate::i18n::st;
use crate::sessions::session::{Author, TurnEnd};

/// What is known of a pull request is shown again without a read for this long.
const PR_FRESH_MS: f64 = 20_000.0;

pub struct Branches {
    hub: Rc<Hub>,
    /// made at their first use, once the server is put together
    git: OnceCell<(Rc<GitPanel>, Rc<Autopilot>, Rc<Pilots>)>,
    /// GitHub as the panel and the pilots reach it
    github: Rc<GithubPullRequests>,
}

impl Branches {
    pub fn new(hub: &Rc<Hub>) -> Self {
        Self { hub: hub.clone(), git: OnceCell::new(), github: Rc::new(GithubPullRequests::new(Rc::new(Server { hub: hub.clone() }))) }
    }

    /// The Git panel, its autopilot and the pull requests' pilots.
    pub fn git(&self) -> &(Rc<GitPanel>, Rc<Autopilot>, Rc<Pilots>) {
        self.git.get_or_init(|| {
            let server = || Server { hub: self.hub.clone() };
            let pilots = Pilots::new(Rc::new(Piloted { server: server(), github: self.github.clone() }));
            (Rc::new(GitPanel::new(Rc::new(server()))), Rc::new(Autopilot::new(Rc::new(server()))), Rc::new(pilots))
        })
    }

    /// Shows a pull request as the pilot knows it on every page.
    fn show_pilot(&self, session_id: &str, url: &str) {
        let pilots = &self.git().2;
        if let Some(detail) = pilots.known(session_id, url) {
            let (session_id, url, pilot) = (session_id.to_owned(), url.to_owned(), pilots.of(session_id, url));
            self.hub.broadcast(OwnMessage::Pr { session_id, url, detail: Some(detail), pilot, error: None });
        }
    }

    /// The pull request asked about, read again unless what is known is fresh enough and will do.
    async fn pr_message(&self, session_id: String, url: String, known: bool) -> OwnMessage {
        let pilots = self.git().2.clone();
        let fresh = pilots.known(&session_id, &url).filter(|detail| known && base::now_ms() as f64 - detail.read_at.0 < PR_FRESH_MS);
        let read = match fresh {
            Some(detail) => Ok(detail),
            None => pilots.read(&session_id, &url).await,
        };
        let pilot = pilots.of(&session_id, &url);
        let (detail, error) = match read {
            Ok(detail) => (Some(detail), None),
            Err(error) => (None, Some(error)),
        };
        OwnMessage::Pr { session_id, url, detail, pilot, error }
    }

    /// News of a session's branch or pull request, on this computer, the phones and the chat bots.
    fn tell_git_news(hub: &Rc<Hub>, session_id: &str, text: &str) {
        let Some(app) = hub.app() else { return };
        show_news(&app, session_id, text);
        app.mcp.bots().tell_followers(session_id, text);
    }

    /// A turn of this session ended: its review, its fix and its autopilot go on from there.
    pub fn turn_ended(&self, session_id: &str, how: TurnEnd) {
        let (panel, autopilot, pilots) = self.git().clone();
        let session_id = session_id.to_owned();
        spawn_local(async move {
            panel.turn_ended(&session_id, how).await;
            pilots.turn_ended(&session_id, how).await;
            autopilot.turn_ended(&session_id, how).await;
        });
    }

    /// The session is deleted: nothing of it goes on.
    pub fn forgotten(&self, session_id: &str) {
        let (panel, autopilot, pilots) = self.git();
        pilots.forget(session_id);
        autopilot.forget(session_id);
        panel.forget(session_id);
    }
}

/// What the Git panel and its autopilot need of the server.
struct Server {
    hub: Rc<Hub>,
}

impl Server {
    fn app(&self) -> Option<Rc<App>> {
        self.hub.app()
    }

    fn info(&self, session_id: &str) -> Option<SessionInfo> {
        self.app()?.sessions.manager.list().into_iter().find(|session| session.id == session_id)
    }

    fn home(&self) -> PathBuf {
        PathBuf::from(&self.hub.home)
    }

    /// The session's folder and the id its transcripts go by.
    fn conversation(&self, session_id: &str) -> Option<(SessionInfo, String)> {
        let info = self.info(session_id)?;
        let id = info.conversation_id.clone().unwrap_or_else(|| info.id.clone());
        Some((info, id))
    }

    /// Starts a turn on a prompt of Snowkite's own.
    fn ask_session(&self, session_id: &str, prompt: &str, shown: &str) -> Result<(), String> {
        let Some(app) = self.app() else { return Err(st().sessions.not_found.to_owned()) };
        let session = app.sessions.manager.session(session_id)?;
        let info = session.snapshot();
        if session.paused() {
            return Err((st().limit.paused)(&info.name));
        }
        let waiting = info.queued.is_some_and(|queued| !queued.is_empty());
        if session.busy() || session.is_preparing() || session.get().stop_request.is_some() || waiting {
            return Err((st().worktree.wait_turn)(&info.name));
        }
        session.deliver(prompt, Vec::new(), Vec::new(), Some(shown.to_owned()), None, Author::User)?;
        session.publish();
        Ok(())
    }
}

impl PanelDeps for Server {
    fn sessions(&self) -> Vec<SessionInfo> {
        self.app().map(|app| app.sessions.manager.list()).unwrap_or_default()
    }

    fn written<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, Vec<String>> {
        async move {
            let (Some(app), Some((info, id))) = (self.app(), self.conversation(session_id)) else { return Vec::new() };
            // a session that ran on an agent has its edits in Snowkite's log only
            let ran_on_agent = info.provider.is_some() || info.provider_conversations.is_some();
            let logged = if ran_on_agent { logged_files(&app.sessions.manager.read_log(session_id, 0.0).await.events, &info.cwd) } else { Vec::new() };
            written_files(&info.cwd, &id, &self.home(), &logged).await
        }
        .boxed_local()
    }

    fn shell_runs<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, Vec<ShellRun>> {
        async move {
            let Some((info, id)) = self.conversation(session_id) else { return Vec::new() };
            shell_runs(&info.cwd, &id, &self.home()).await
        }
        .boxed_local()
    }

    fn allows(&self, folder: &str) -> bool {
        resolve_allowed_directory(folder, &self.hub.config().roots, &self.hub.home).is_some()
    }

    fn instruct(&self, session_id: &str, prompt: &str, shown: &str) -> Result<(), String> {
        self.ask_session(session_id, prompt, shown)
    }

    fn reaches(&self, host: &str) -> bool {
        let Some(forges) = self.app().map(|app| app.accounts.forges()) else { return false };
        let known = || forges.status().iter().any(|status| status.forge == Forge::Github && status.accounts.iter().any(|account| account.host == host));
        forges.is_on(&Forge::Github) && (host == "github.com" || known())
    }

    fn gh<'a>(&'a self, args: Vec<String>) -> LocalBoxFuture<'a, Result<CliResult, String>> {
        async move {
            if !self.app().is_some_and(|app| app.accounts.forges().is_on(&Forge::Github)) {
                return Err((st().forges.off)("github"));
            }
            Ok(run_cli("gh", &args, None::<&Path>).await)
        }
        .boxed_local()
    }

    fn forges(&self) -> Option<Rc<Forges>> {
        self.app().map(|app| app.accounts.forges())
    }

    fn link<'a>(&'a self, session_id: &'a str, url: &'a str) -> LocalBoxFuture<'a, Result<(), String>> {
        async move {
            let Some(pull_requests) = self.app().and_then(|app| app.mcp.pull_requests()) else { return Err(st().sessions.not_found.to_owned()) };
            pull_requests.link(session_id, Asked::Url(url.to_owned()), false).await.map(drop)
        }
        .boxed_local()
    }

    fn write<'a>(&'a self, agent: &'a str, system: String, message: String) -> LocalBoxFuture<'a, Option<String>> {
        async move {
            if agent != "claude" {
                let app = self.app()?;
                return writer(&self.hub, &app, agent)?(&system, &message).await;
            }
            let claude = self.hub.claude()?;
            let environment = build_claude_environment(&self.hub.env, &self.hub.config().passthrough);
            let model = self.hub.settings.borrow().preferences.git_model.as_str().to_owned();
            let limit = Duration::from_secs(if model == "haiku" { 30 } else { 90 });
            read_haiku_answer(&ask_within(&claude.binary, &environment, haiku_args(&system, &message, &model), limit).await?)
        }
        .boxed_local()
    }

    fn writing(&self) -> Writing {
        let settings = self.hub.settings.borrow();
        let preferences = &settings.preferences;
        Writing {
            style: preferences.git_style.clone().unwrap_or(GitStyle::Repo),
            rule: preferences.git_rule.clone().unwrap_or_default(),
            pull_rule: preferences.git_pull_rule.clone().unwrap_or_default(),
        }
    }

    fn autopilot(&self) -> Option<Rc<Autopilot>> {
        self.app().map(|app| app.branches.git().1.clone())
    }

    fn stale(&self, session_id: &str) {
        self.hub.broadcast(OwnMessage::GitStale { session_id: session_id.to_owned() });
    }

    fn log(&self, message: &str) {
        self.hub.log(message, None);
    }
}

impl AutopilotDeps for Server {
    fn file(&self) -> PathBuf {
        self.hub.config().data_dir.join("autopilots.json")
    }

    fn state<'a>(&'a self, session_id: &'a str) -> LocalBoxFuture<'a, GitState> {
        async move {
            match self.app() {
                Some(app) => app.branches.git().0.state(session_id).await,
                None => GitState { repos: Vec::new(), outside: Vec::new(), points: Vec::new(), reviewing: false, fixing: false },
            }
        }
        .boxed_local()
    }

    fn act<'a>(&'a self, session_id: &'a str, action: GitAction) -> LocalBoxFuture<'a, GitOutcome> {
        async move {
            match self.app() {
                Some(app) => app.branches.git().0.act(session_id, action).await,
                None => failed(st().sessions.not_found),
            }
        }
        .boxed_local()
    }

    fn session(&self, session_id: &str) -> Option<SessionInfo> {
        self.info(session_id)
    }

    fn busy(&self, session_id: &str) -> bool {
        let session = self.app().and_then(|app| app.sessions.manager.session(session_id).ok());
        session.is_some_and(|session| session.busy() || session.is_preparing())
    }

    fn spent(&self, session_id: &str) -> f64 {
        self.app().map_or(0.0, |app| app.sessions.manager.spent(session_id))
    }

    fn reviewer(&self, session: &SessionInfo) -> Option<String> {
        let ready = self.app()?.accounts.agents_ready();
        ready.into_iter().find(|cli| Some(cli) != session.provider.as_ref()).map(|cli| cli.as_str().to_owned())
    }

    fn reviews(&self) -> bool {
        self.hub.settings.borrow().preferences.git_review.unwrap_or(true)
    }

    fn pilots(&self) -> Option<Rc<dyn PullRequestPilots>> {
        self.app().map(|app| app.branches.git().2.clone() as Rc<dyn PullRequestPilots>)
    }

    fn notify(&self, session_id: &str, text: &str) {
        Branches::tell_git_news(&self.hub, session_id, text);
    }

    fn stale(&self, session_id: &str) {
        PanelDeps::stale(self, session_id);
    }

    fn log(&self, message: &str) {
        self.hub.log(message, None);
    }
}

impl GhRunner for Server {
    fn gh<'a>(&'a self, args: Vec<String>) -> LocalBoxFuture<'a, Result<CliResult, String>> {
        PanelDeps::gh(self, args)
    }
}

/// A news of a session's pull request on the computer's screen and on its phones.
pub(crate) fn show_news(app: &App, session_id: &str, text: &str) {
    let Some(session) = app.sessions.manager.list().into_iter().find(|session| session.id == session_id) else { return };
    let title = session.title.filter(|title| !title.is_empty()).unwrap_or(session.name);
    app.hub.tell_screen(&title, text, session_id);
    app.devices.push_notice(&title, text, session_id, &AttentionKind::Question, None);
}

/// What the pull requests' pilots need of the server.
struct Piloted {
    server: Server,
    github: Rc<GithubPullRequests>,
}

impl PilotDeps for Piloted {
    fn file(&self) -> PathBuf {
        self.server.hub.config().data_dir.join("pilots.json")
    }

    fn github(&self) -> &dyn Github {
        &*self.github
    }

    fn link(&self, session_id: &str, url: &str) -> Option<PullRequestLink> {
        self.server.info(session_id)?.pull_requests?.into_iter().find(|link| link.url == url)
    }

    fn place<'a>(&'a self, session_id: &'a str, link: &'a PullRequestLink) -> LocalBoxFuture<'a, Option<String>> {
        async move { self.server.app()?.branches.git().0.place(session_id, link).await }.boxed_local()
    }

    fn ask(&self, session_id: &str, prompt: &str, shown: &str) -> Result<(), String> {
        self.server.ask_session(session_id, prompt, shown)
    }

    fn busy(&self, session_id: &str) -> bool {
        AutopilotDeps::busy(&self.server, session_id)
    }

    fn spent(&self, session_id: &str) -> f64 {
        AutopilotDeps::spent(&self.server, session_id)
    }

    fn hold(&self, session_id: &str, on: bool) {
        if let Some(app) = self.server.app() {
            app.sessions.manager.hold_pushes(session_id, on);
        }
    }

    fn changed(&self, session_id: &str, url: &str) {
        if let Some(app) = self.server.app() {
            app.branches.show_pilot(session_id, url);
        }
    }

    fn notify(&self, session_id: &str, text: &str) {
        Branches::tell_git_news(&self.server.hub, session_id, text);
    }

    fn refresh(&self, session_id: &str, url: &str) {
        PanelDeps::stale(&self.server, session_id);
        let (hub, session_id, url) = (self.server.hub.clone(), session_id.to_owned(), url.to_owned());
        spawn_local(async move {
            let Some(app) = hub.app() else { return };
            let read = async {
                if let Some(pull_requests) = app.mcp.pull_requests() {
                    pull_requests.refresh(&session_id, &url).await?;
                }
                app.branches.git().2.read(&session_id, &url).await.map(drop)
            };
            match read.await {
                Ok(()) => app.branches.show_pilot(&session_id, &url),
                Err(error) => hub.log(&format!("pull request {url}: cannot read it: {error}"), None),
            }
        });
    }

    fn log(&self, message: &str) {
        self.server.hub.log(message, None);
    }

    fn method(&self) -> Option<MergeMethod> {
        self.server.hub.settings.borrow().preferences.git_merge.clone().and_then(|method| method.0)
    }

    fn leftovers<'a>(&'a self, session_id: &'a str, root: &'a str) -> LocalBoxFuture<'a, Vec<GitFile>> {
        async move {
            match self.server.app() {
                Some(app) => app.branches.git().0.leftovers(session_id, root).await,
                None => Vec::new(),
            }
        }
        .boxed_local()
    }
}

impl Area for Branches {
    async fn loaded(&self) {
        let Some(app) = self.hub.app() else { return };
        let sessions = app.sessions.manager.list().into_iter().map(|session| session.id).collect();
        self.git().2.load(&sessions);
        self.git().1.load(&sessions);
    }

    fn listening(&self) {
        let hub = Rc::downgrade(&self.hub);
        spawn_local(async move {
            loop {
                sleep(PULL_REQUEST_POLL).await;
                let Some(app) = hub.upgrade().filter(|hub| !hub.stopping()).and_then(|hub| hub.app()) else { return };
                // not waited for: a slow repository would hold back the next rounds of the others (one already at
                // work is left alone)
                let autopilot = app.branches.git().1.clone();
                spawn_local(async move { autopilot.poll().await });
            }
        });
    }

    async fn handle(&self, message: ClientMessage, from: &Asker) -> Result<Option<ClientMessage>, String> {
        use ClientMessage as M;
        let Some(app) = self.hub.app() else { return Ok(Some(message)) };
        let manager = &app.sessions.manager;
        let reply = |message| self.hub.send(&from.page, message);
        match message {
            M::ShareProject { root } => {
                manager.share_project(&root)?;
                let text = (st().sessions.project_shared)(&Path::new(&root).file_name().map_or_else(|| root.clone(), |name| name.to_string_lossy().into_owned()));
                reply(OwnMessage::Toast { kind: ToastKind::Info, text, r#ref: None, back: None });
            }
            M::FolderInfo { cwd, .. } => {
                let repo = manager.folder_info(&cwd).await;
                reply(OwnMessage::FolderInfo { cwd, repo });
            }
            M::StartPoints { cwd, .. } => {
                let points = manager.start_points(&cwd).await;
                reply(OwnMessage::StartPoints { cwd, points });
            }
            M::Branch { session_id, action } => match action {
                BranchAction::Merge => manager.merge_branch(&session_id, false).await?,
                BranchAction::Pr => manager.pull_request(&session_id)?,
                BranchAction::Discard => manager.discard_branch(&session_id).await?,
                BranchAction::Refresh => manager.refresh_branch(&session_id).await,
                BranchAction::Dismiss => manager.dismiss_merge(&session_id)?,
                BranchAction::Queue => manager.queue_branch(&session_id).await?,
                BranchAction::LeaveQueue => manager.leave_queue(&session_id)?,
                BranchAction::Other(_) => {}
            },
            M::Branches { cwd, .. } => {
                let (root, branches) = manager.branches(&cwd).await?;
                reply(OwnMessage::Branches { cwd, root, branches, failed: None });
            }
            M::CleanBranches { cwd, branches: chosen, .. } => {
                // the panel waits for this answer: it comes even when the cleaning failed as a whole
                let failed = manager.clean_branches(&cwd, &chosen).await.unwrap_or_else(|text| {
                    reply(OwnMessage::Toast { kind: ToastKind::Error, text, r#ref: None, back: None });
                    let name = |branch: String, folder: Option<String>| if branch.is_empty() { folder.unwrap_or_default() } else { branch };
                    chosen.into_iter().map(|row| name(row.branch, row.folder)).collect()
                });
                let (root, branches) = manager.branches(&cwd).await?;
                reply(OwnMessage::Branches { cwd, root, branches, failed: Some(failed).filter(|failed| !failed.is_empty()) });
            }
            M::Git { session_id } => {
                let state = self.git().0.state(&session_id).await;
                reply(OwnMessage::Git { session_id, state });
            }
            M::GitFiles { session_id, root, range } => {
                let files = self.git().0.files(&session_id, &root, &range).await;
                reply(OwnMessage::GitFiles { session_id, root, range, files });
            }
            M::GitAct { session_id, id, action } => {
                let suggestion = matches!(action, GitAction::Suggest { .. });
                let outcome = self.git().0.act(&session_id, action).await;
                reply(OwnMessage::GitDone { id, outcome });
                if !suggestion {
                    PanelDeps::stale(&Server { hub: self.hub.clone() }, &session_id);
                }
            }
            M::Pr { session_id, url, known } => {
                let told = self.pr_message(session_id, url, known).await;
                reply(told);
            }
            M::PrFiles { session_id, url } => {
                let link = manager.list().into_iter().find(|session| session.id == session_id).and_then(|session| session.pull_requests?.into_iter().find(|link| link.url == url));
                let files = match link {
                    Some(link) => self.github.files(&link).await,
                    None => Ok(Vec::new()),
                };
                let (files, error) = match files {
                    Ok(files) => (files, None),
                    Err(error) => (Vec::new(), Some(error)),
                };
                reply(OwnMessage::PrFiles { session_id, url, files, error });
            }
            M::PrAct { session_id, url, id, action } => {
                let flies = matches!(action, PrAction::Mode { mode: PilotMode::Auto });
                match self.git().2.act(&session_id, &url, action).await {
                    Ok(()) => {
                        reply(OwnMessage::GitDone { id, outcome: done() });
                        if flies {
                            let autopilot = self.git().1.clone();
                            spawn_local(async move { autopilot.sweep(&session_id).await });
                        }
                    }
                    Err(why) => {
                        reply(OwnMessage::GitDone { id, outcome: failed(why) });
                        self.show_pilot(&session_id, &url);
                    }
                }
            }
            other => return Ok(Some(other)),
        }
        Ok(None)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::rc::Rc;

    use serde_json::{Value, json};

    use super::Area;
    use crate::app::App;
    use crate::app::areas::terminal::tests::{on_a_session, screen};
    use crate::app::hub::Page;
    use crate::claude::process::ClaudeBinary;
    use crate::git::words::words;
    use crate::git::worktrees::testing::sh;
    use crate::i18n::st;
    use crate::sessions::session::TurnEnd;

    fn git(folder: &Path, args: &[&str]) {
        let status = Command::new("git").args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).current_dir(folder).status().unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A repository on `main` with one commit and a branch already merged into it.
    fn repository(folder: &Path) {
        git(folder, &["init", "-q", "-b", "main"]);
        git(folder, &["commit", "-q", "--allow-empty", "-m", "start"]);
        git(folder, &["branch", "os/done"]);
        // the panel lists the branches Snowkite made only
        git(folder, &["config", "branch.os/done.openspace-base", "main"]);
    }

    fn say(app: &Rc<App>, page: &Rc<Page>, message: Value) {
        app.hear(page, message.to_string());
    }

    #[tokio::test]
    async fn a_page_is_told_whether_a_folder_is_in_git_and_what_branches_it_has() {
        on_a_session(|app, work| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "folderInfo", "cwd": work }));
            assert_eq!(screen.next().await, json!({ "t": "folderInfo", "cwd": work, "repo": null }));
            repository(&work);
            say(&app, &page, json!({ "t": "folderInfo", "cwd": work }));
            assert_eq!(screen.next().await["repo"]["branch"], "main");
            say(&app, &page, json!({ "t": "branches", "cwd": work }));
            let told = screen.next().await;
            assert_eq!((&told["t"], &told["root"]), (&json!("branches"), &json!(work)));
            assert!(told["branches"].as_array().unwrap().iter().any(|row| row["branch"] == "os/done"), "{told}");
        })
        .await;
    }

    #[tokio::test]
    async fn the_branches_checked_are_removed_and_the_list_told_again() {
        on_a_session(|app, work| async move {
            repository(&work);
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "branches", "cwd": work }));
            let row = screen.next().await["branches"].as_array().unwrap().iter().find(|row| row["branch"] == "os/done").unwrap().clone();
            say(&app, &page, json!({ "t": "cleanBranches", "cwd": work, "branches": [{ "branch": "os/done", "folder": row["folder"], "head": row["head"], "dirty": 0 }] }));
            let told = screen.next().await;
            assert!(!told["branches"].to_string().contains("os/done"), "{told}");
            assert!(told.get("failed").is_none(), "{told}");
        })
        .await;
    }

    #[tokio::test]
    async fn what_git_cannot_do_is_said_to_the_page_that_asked() {
        on_a_session(|app, _| async move {
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "branch", "sessionId": "nobody", "action": "merge" }));
            let toast = screen.next().await;
            assert_eq!((&toast["t"], &toast["kind"]), (&json!("toast"), &json!("error")));
            // outside the folders of the sessions: the panel hears why, never a list
            say(&app, &page, json!({ "t": "cleanBranches", "cwd": "/", "branches": [{ "branch": "os/x", "folder": null, "head": "a".repeat(40), "dirty": 0 }] }));
            for _ in 0..2 {
                assert_eq!(screen.next().await["text"], st().sessions.outside_roots);
            }
        })
        .await;
    }

    /// Claude Code as a script: its short answers, and a turn that goes on for a while.
    fn claude(app: &App, folder: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let script = folder.join("claude");
        std::fs::write(&script, "#!/bin/sh\ncase \"$*\" in *haiku*) echo '{\"result\":\"Say two\"}';; *) exec sleep 30;; esac\n").unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        app.hub.set_claude(ClaudeBinary { path: script.to_string_lossy().into_owned(), version: "1.0.0".to_owned() });
    }

    /// A repository with a file the session "kept" wrote, and its conversation saying so.
    fn work_to_commit(app: &App, work: &Path) -> String {
        git(work, &["init", "-q", "-b", "main"]);
        for pair in [["user.name", "Test"], ["user.email", "test@example.com"]] {
            git(work, &["config", pair[0], pair[1]]);
        }
        git(work, &["commit", "-q", "--allow-empty", "-m", "start"]);
        std::fs::write(work.join("a.txt"), "two\n").unwrap();
        let root = work.to_string_lossy().into_owned();
        let transcripts = crate::sessions::store::conversations::project_folder(&root, Path::new(&app.hub.home));
        std::fs::create_dir_all(&transcripts).unwrap();
        let line = json!({ "type": "assistant", "message": { "content": [{ "type": "tool_use", "id": "1", "name": "Write", "input": { "file_path": work.join("a.txt") } }] } });
        std::fs::write(transcripts.join("kept.jsonl"), format!("{line}\n")).unwrap();
        root
    }

    #[tokio::test]
    async fn the_git_panel_is_told_the_session_s_work_and_a_commit_from_it_has_every_page_read_again() {
        on_a_session(|app, work| async move {
            let root = work_to_commit(&app, &work);
            claude(&app, work.parent().unwrap());
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "git", "sessionId": "kept" }));
            let told = screen.until("git").await;
            let repo = &told["state"]["repos"][0];
            assert_eq!((&told["t"], &repo["root"], &repo["files"][0]["path"], &repo["files"][0]["mine"]), (&json!("git"), &json!(root), &json!("a.txt"), &json!(true)), "{told}");
            assert_eq!(repo["options"]["review"], true);
            say(&app, &page, json!({ "t": "gitAct", "sessionId": "kept", "id": "1", "action": { "kind": "suggest", "root": root, "files": ["a.txt"], "for": "commit" } }));
            assert_eq!(screen.until("gitDone").await, json!({ "t": "gitDone", "id": "1", "outcome": { "ok": true, "text": "Say two" } }));
            say(
                &app,
                &page,
                json!({ "t": "gitAct", "sessionId": "kept", "id": "2", "action": { "kind": "commit", "root": root, "message": "two", "files": ["a.txt"], "push": false } }),
            );
            assert_eq!(screen.until("gitDone").await, json!({ "t": "gitDone", "id": "2", "outcome": { "ok": true } }));
            assert_eq!(screen.until("gitStale").await["sessionId"], "kept");
            say(&app, &page, json!({ "t": "gitFiles", "sessionId": "kept", "root": root, "range": { "kind": "commit", "sha": sh(&work, &["rev-parse", "HEAD"]).trim() } }));
            assert_eq!(screen.until("gitFiles").await["files"][0]["path"], "a.txt");
        })
        .await;
    }

    #[tokio::test]
    async fn what_the_panel_hands_to_a_session_starts_a_turn_shown_in_a_few_words_never_during_one() {
        on_a_session(|app, work| async move {
            let root = work_to_commit(&app, &work);
            let (page, mut screen) = screen(&app).await;
            let repair = |id: &str| json!({ "t": "gitAct", "sessionId": "kept", "id": id, "action": { "kind": "repair", "root": root, "output": "lint: no" } });
            claude(&app, work.parent().unwrap());
            say(&app, &page, repair("1"));
            assert_eq!(screen.until("gitDone").await["outcome"], json!({ "ok": true }));
            let log = app.sessions.manager.read_log("kept", 0.0).await.events;
            let shown: Vec<Value> = log.iter().map(|event| serde_json::to_value(&event.ev).unwrap()).filter(|event| event["k"] == "start").collect();
            assert_eq!(shown.last().unwrap()["text"], words().refused_shown, "{shown:?}");
            say(&app, &page, repair("2"));
            assert_eq!(screen.until("gitDone").await["outcome"], json!({ "ok": false, "why": (st().worktree.wait_turn)("Alpha") }));
            app.sessions.manager.shutdown().await;
        })
        .await;
    }

    #[tokio::test]
    async fn the_autopilot_is_found_again_at_the_start_goes_on_at_the_end_of_a_turn_and_is_forgotten_with_its_session() {
        on_a_session(|app, work| async move {
            let root = work_to_commit(&app, &work);
            let remote = work.parent().unwrap().join("remote.git");
            std::fs::create_dir(&remote).unwrap();
            git(&remote, &["init", "-q", "--bare", "--initial-branch=main"]);
            git(&work, &["remote", "add", "origin", &remote.to_string_lossy()]);
            git(&work, &["push", "-q", "origin", "main"]);
            claude(&app, work.parent().unwrap());
            let file = app.hub.config().data_dir.join("autopilots.json");
            let flight = json!({ "options": { "review": true }, "attempts": 0, "costUsd": 0, "held": true });
            std::fs::write(&file, json!({ format!("kept {root}"): flight, format!("gone {root}"): flight }).to_string()).unwrap();
            app.branches.loaded().await;
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "git", "sessionId": "kept" }));
            assert!(screen.until("git").await["state"]["repos"][0]["flight"].is_object());
            // a turn that ends well lets it go on: the files leave on a branch of their own, then a review is asked
            app.branches.turn_ended("kept", TurnEnd::Done);
            let kept = || std::fs::read_to_string(&file).unwrap();
            for _ in 0..500 {
                if kept().contains("\"step\": \"review\"") {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert!(kept().contains("\"step\": \"review\""), "{}", kept());
            assert_eq!(sh(&work, &["branch", "--show-current"]), "say-two\n");
            assert_eq!(sh(&work, &["log", "--format=%s", "-1", "origin/say-two"]), "Say two\n");
            assert!(!kept().contains("gone "));
            app.branches.forgotten("kept");
            assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "{}");
            app.sessions.manager.shutdown().await;
        })
        .await;
    }

    #[tokio::test]
    async fn a_page_asks_about_a_pull_request_and_is_told_why_it_cannot_be_read_or_driven() {
        on_a_session(|app, _| async move {
            let file = app.hub.config().data_dir.join("pilots.json");
            let url = "https://github.com/acme/web/pull/7";
            std::fs::write(
                &file,
                json!({ format!("kept {url}"): { "mode": "manual", "options": { "merge": true }, "heads": [] }, format!("gone {url}"): { "mode": "auto" } }).to_string(),
            )
            .unwrap();
            app.branches.loaded().await;
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "pr", "sessionId": "kept", "url": url }));
            let told = screen.until("pr").await;
            assert_eq!((&told["error"], &told["pilot"]["options"]["merge"], told.get("detail")), (&json!(st().forges.not_linked), &json!(true), None), "{told}");
            say(&app, &page, json!({ "t": "prFiles", "sessionId": "kept", "url": url }));
            assert_eq!(screen.until("prFiles").await, json!({ "t": "prFiles", "sessionId": "kept", "url": url, "files": [] }));
            say(&app, &page, json!({ "t": "prAct", "sessionId": "kept", "url": url, "id": "1", "action": { "kind": "triage" } }));
            assert_eq!(screen.until("gitDone").await, json!({ "t": "gitDone", "id": "1", "outcome": { "ok": false, "why": st().forges.not_linked } }));
            say(&app, &page, json!({ "t": "forget", "sessionId": "kept" }));
            for _ in 0..500 {
                if std::fs::read_to_string(&file).unwrap().trim() == "{}" {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "{}", "nothing of a deleted session goes on");
        })
        .await;
    }

    #[tokio::test]
    async fn the_end_of_a_turn_and_the_deletion_of_a_session_reach_the_git_panel() {
        on_a_session(|app, work| async move {
            let root = work_to_commit(&app, &work);
            // a turn that ends well as soon as it is given something to do
            let script = work.parent().unwrap().join("claude");
            std::fs::write(&script, "#!/bin/sh\nread -r line\necho '{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"done\",\"num_turns\":1,\"duration_ms\":1,\"total_cost_usd\":0}'\nexec sleep 30\n").unwrap();
            std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            app.hub.set_claude(ClaudeBinary { path: script.to_string_lossy().into_owned(), version: "1.0.0".to_owned() });
            let file = app.hub.config().data_dir.join("autopilots.json");
            std::fs::write(&file, json!({ format!("kept {root}"): { "held": true } }).to_string()).unwrap();
            app.branches.loaded().await;
            let (page, mut screen) = screen(&app).await;
            say(&app, &page, json!({ "t": "git", "sessionId": "kept" }));
            screen.until("git").await;
            say(&app, &page, json!({ "t": "send", "sessionId": "kept", "text": "go" }));
            let stale = tokio::time::timeout(std::time::Duration::from_secs(10), screen.until("gitStale")).await.expect("the panel hears the turn end");
            assert_eq!(stale["sessionId"], "kept");
            say(&app, &page, json!({ "t": "forget", "sessionId": "kept" }));
            for _ in 0..500 {
                if std::fs::read_to_string(&file).unwrap().trim() == "{}" {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            assert_eq!(std::fs::read_to_string(&file).unwrap().trim(), "{}");
            app.sessions.manager.shutdown().await;
        })
        .await;
    }
}
