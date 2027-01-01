//! Pipelines: server/flows/src/automation/teams/. A launch starts the lead's session, then each agent whose conditions are met; when an
//! agent's turn ends, it is done: the lead is told what it said, and the agents waiting for it start, given its last words.
//! An agent that waits for the user's go is ready once the others it waits for are done. `runs` holds the saved file, the
//! launch and the orders; `steps` what the end of a turn or of a script does.

pub mod runs;
pub mod steps;

pub use runs::{Lot, SendBackError, VerdictError};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use shared::types::{Effort, ImageUpload, PermissionMode, Provider, PullRequestLink, SessionState, Team, TeamRun, TeamRunAgent, TeamRunCrew, TriggerRestrict, UploadedFile};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::base::now_ms;
use crate::scripts::run::{ScriptRefused, ScriptRequest, ScriptResult};

/// Where a pipeline agent's words went; `paused`, `halted`: they wait.
#[derive(Debug, Clone, Default)]
pub struct TeamSaid {
    pub to: Vec<String>,
    pub paused: bool,
    pub halted: bool,
}

/// Why a session has no say in a pipeline.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TeamGone {
    NotInTeam,
    Ended,
}

/// A run, shared by all that works on it: what waits keeps hold of it even once it is forgotten.
pub type Run = Rc<RefCell<TeamRun>>;

/// Called with the number of places once a session waits for one of the live ones, before it starts or gives up.
pub type OnWait = Rc<dyn Fn(usize)>;

/// A run's own copy of its pipeline, as it was at launch.
#[derive(Debug, Clone, PartialEq)]
pub struct TeamPlan {
    pub id: String,
    pub name: String,
    pub crew: TeamRunCrew,
}

/// What a message carries beside its text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Attached {
    pub images: Vec<ImageUpload>,
    pub files: Vec<String>,
}

/// The session a pipeline asks for.
#[derive(Debug, Clone)]
pub struct StartAsked {
    pub team: TeamPlan,
    /// the run as it is when the session is asked for
    pub run: TeamRun,
    /// LEAD, or the member's id
    pub member: String,
    pub name: String,
    pub model: String,
    pub effort: Option<Effort>,
    pub prompt: String,
    /// what the user attached for it before it started
    pub attached: Option<Attached>,
    pub agent: Option<String>,
    pub copy: Option<usize>,
    /// the folder it runs in: the member's own, else the team's
    pub cwd: String,
    pub role: Option<String>,
    pub allowed_tools: Option<Vec<String>>,
    pub account: Option<String>,
    pub restrict: Option<TriggerRestrict>,
    pub permission_mode: Option<PermissionMode>,
    pub fast_mode: bool,
    pub ultracode: bool,
    /// the agent it works on, or "claude"; none: the default one (TeamMember.provider)
    pub provider: Option<Provider>,
}

/// What the rest of the server does for the pipelines. None of these is called while a run or the list of pipelines is
/// borrowed: each may call back.
pub trait TeamsHost {
    /// Starts a session and gives its id. `on_wait`: called when it waits for a place among the live ones.
    fn start(&self, asked: StartAsked, on_wait: OnWait) -> LocalBoxFuture<'static, Result<String, String>>;
    fn send(&self, session_id: &str, text: &str, attached: Option<&Attached>) -> Result<(), String>;
    /// keeps what the user attached to a message of the room: the names its pictures are kept under, and its files
    fn keep_attached(&self, _attached: &Attached) -> Result<(Vec<String>, Vec<UploadedFile>), String> {
        Ok((Vec::new(), Vec::new()))
    }
    fn kept_image(&self, _name: &str) -> Option<ImageUpload> {
        None
    }
    fn session_state(&self, session_id: &str) -> Option<SessionState>;
    fn last_words(&self, session_id: &str) -> String;
    /// the real path of a folder of the allowed roots
    fn allowed_folder(&self, cwd: &str) -> Option<String>;
    /// the user's first name, empty when there is none
    fn user(&self) -> String;
    fn on_change(&self);
    fn log(&self, message: &str, error: Option<&str>);

    fn now(&self) -> i64 {
        now_ms()
    }
    /// runs a script step (scripts/run.rs)
    fn run_script(&self, request: ScriptRequest) -> LocalBoxFuture<'static, Result<ScriptResult, ScriptRefused>> {
        ready(Err(ScriptRefused::Folder(request.cwd))).boxed_local()
    }
    fn pending(&self, _session_id: &str) -> Vec<String> {
        Vec::new()
    }
    fn pull_requests(&self, _session_id: &str) -> Vec<PullRequestLink> {
        Vec::new()
    }
    fn watch_pull_requests(&self, _session_id: &str, _repo: Option<&str>) {}
    fn interrupt(&self, _session_id: &str) {}
    /// the user stopped the run: what waits to wake this session leaves the line (seats and wakes)
    fn unline(&self, _session_id: &str) {}
    /// the run goes on: what left the line takes its turn again
    fn reline(&self, _session_id: &str) {}
    /// a message for this session waits for a place among the live ones
    fn in_line(&self, _session_id: &str) -> bool {
        false
    }
    fn news(&self) -> bool {
        true
    }
    /// a member waits for the user's go; `last`: who spoke last, and what they said
    fn on_ready(&self, _run: &TeamRun, _member_id: &str, _name: &str, _last: Option<(String, String)>) {}
    fn on_ko(&self, _run: &TeamRun, _name: &str, _reason: &str, _halted: bool) {}
    fn on_late(&self, _run: &TeamRun, _name: &str, _minutes: f64, _halted: bool) {}
    fn agent(&self, _id: &str) -> Option<TeamRunAgent> {
        None
    }
    fn release(&self, _session_id: &str) {}
    /// puts the sessions of a run that closed by itself to rest, as "Close" does
    fn rest(&self, _session_ids: &[String]) {}
    /// a session that started once its run was closed; `forgotten`: the run is gone too
    fn dropped(&self, _session_id: &str, _forgotten: bool) {}
    /// waiting for the end of a usage limit
    fn paused(&self, _session_id: &str) -> bool {
        false
    }
    /// how many sessions can be live at once
    fn capacity(&self) -> Option<usize> {
        None
    }
}

/// The pipelines and their runs, kept in `file` (teams.json). Made with `Rc::new`, inside a `LocalSet`.
pub struct Teams {
    host: Rc<dyn TeamsHost>,
    file: PathBuf,
    teams: RefCell<Vec<Team>>,
    /// the newest first
    runs: RefCell<Vec<Run>>,
    /// the members whose session is starting, by run and member
    starting: RefCell<HashSet<String>>,
    launched_in: RefCell<HashMap<String, String>>,
    /// the running scripts, by run and member: saying true stops what it started, and its result then counts for nothing
    running: RefCell<HashMap<String, watch::Sender<bool>>>,
    /// the sweep of the runs, started and stopped by `steps`
    timer: RefCell<Option<JoinHandle<()>>>,
}

impl Teams {
    pub fn new(file: PathBuf, host: Rc<dyn TeamsHost>) -> Rc<Self> {
        Rc::new(Self {
            host,
            file,
            teams: RefCell::default(),
            runs: RefCell::default(),
            starting: RefCell::default(),
            launched_in: RefCell::default(),
            running: RefCell::default(),
            timer: RefCell::default(),
        })
    }
}
