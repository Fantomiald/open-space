//! The pipelines: a lead and agents started together on one task (`shared/teams.ts`). What the page saves is written
//! with only what is set.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Effort, GeneratedPicture, Language, Manual, PermissionMode, ResultInfo, Script, ScriptOutcome, SentFile, SpawnedPolicy, TriggerRestrict, UploadedFile, WorkerCli};

pub use shared::types::{Finish, KoPolicy, LateAction, MemberStep, PostKind, PullRequestEvent, Verdict};

/// What an agent waits for before it starts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TeamWait {
    You {
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Lead {
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    Delay {
        #[serde(default)]
        minutes: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    PullRequest {
        #[serde(default)]
        event: PullRequestEvent,
        #[serde(default)]
        from: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        all: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        repo: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamLimit {
    pub minutes: u64,
    pub action: LateAction,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamSpot {
    pub x: f64,
    pub y: f64,
}

/// What lets a member add agents to the crew of its run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamRecruit {
    pub max: u64,
    /// the models it chooses from; none: their agent's own
    pub models: Vec<String>,
    /// the library's agent each of them is
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamLead {
    pub name: String,
    pub prompt: String,
    pub model: String,
    pub effort: Effort,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restrict: Option<TriggerRestrict>,
    /// the agent it works on, or "claude"; absent: the user's default agent
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamMember {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    pub job: String,
    pub command: String,
    pub prompt: String,
    pub model: String,
    pub effort: Effort,
    pub after: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_any: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wait: Option<TeamWait>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after_ko: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_ko: Option<KoPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finish>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<TeamLimit>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_spot: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<Script>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restrict: Option<TriggerRestrict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<PermissionMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WorkerCli>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recruit: Option<TeamRecruit>,
    /// the member that added it, in a run's crew only
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recruited_by: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamInput {
    pub name: String,
    pub note: String,
    pub cwd: String,
    pub permission_mode: PermissionMode,
    pub lead: TeamLead,
    pub members: Vec<TeamMember>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upright_start: Option<TeamSpot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spawned: Option<SpawnedPolicy>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Team {
    #[serde(flatten)]
    pub input: TeamInput,
    pub id: String,
    pub created_at: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamRunMember {
    pub member_id: String,
    pub name: Option<String>,
    pub step: MemberStep,
    pub session_id: Option<String>,
    pub approved: Option<bool>,
    pub error: Option<String>,
    pub sent_back: Option<u64>,
    pub return_to: Option<String>,
    pub takes_back: Option<Vec<String>>,
    pub blocked: Option<Vec<String>>,
    /// the same lines as when its turn before ended: the user already saw them
    pub blocked_again: Option<bool>,
    pub verdict: Option<Verdict>,
    pub reason: Option<String>,
    pub ready_at: Option<f64>,
    pub started_at: Option<f64>,
    pub late: Option<bool>,
    pub nudged: Option<bool>,
    pub script: Option<ScriptOutcome>,
    /// the user goes on without it: its part is not done
    pub skipped: Option<bool>,
    /// the recruits its KO names
    pub redo: Option<Vec<String>>,
    /// how many times its KO sent recruits back
    pub kos: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamPost {
    pub id: u64,
    pub at: f64,
    pub kind: PostKind,
    pub from: Option<String>,
    pub text: Option<String>,
    pub members: Option<Vec<String>>,
    pub files: Option<Vec<SentFile>>,
    /// the result card a member showed, with `files`
    pub result: Option<ResultInfo>,
    pub generated: Option<GeneratedPicture>,
    pub page: Option<PostPage>,
    pub images: Option<Vec<String>>,
    pub uploads: Option<Vec<UploadedFile>>,
    pub cut: bool,
}

/// A page a member published.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PostPage {
    pub title: String,
    pub url: String,
    pub stored: Option<String>,
    pub bundle: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamRunAgent {
    pub name: Option<String>,
    pub role: String,
    pub prompt: String,
    pub skills: Vec<String>,
    pub model: String,
    pub effort: Effort,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamRunCrew {
    pub cwd: String,
    pub permission_mode: PermissionMode,
    pub language: Language,
    pub lead: TeamLead,
    pub members: Vec<TeamMember>,
    pub agents: BTreeMap<String, TeamRunAgent>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamRun {
    pub id: String,
    pub team_id: String,
    pub team_name: String,
    pub lead_name: Option<String>,
    pub at: f64,
    pub task: String,
    pub lead_session_id: Option<String>,
    pub account: Option<String>,
    pub spawned: Option<SpawnedPolicy>,
    pub members: Vec<TeamRunMember>,
    pub error: Option<String>,
    pub ended: Option<bool>,
    pub reopened: Option<bool>,
    pub auto: Option<bool>,
    pub halted: Option<bool>,
    pub cut: Option<Vec<String>>,
    pub crew: Option<TeamRunCrew>,
    pub feed: Option<Vec<TeamPost>>,
    pub reply_due: Option<Vec<String>>,
    pub spoke: Option<Vec<String>>,
    pub updated: Option<Vec<String>>,
    pub asked_by: Option<BTreeMap<String, String>>,
    pub chatter: Option<u64>,
    pub tags: Option<Vec<String>>,
    pub manual: Option<Manual>,
}

/// A session of a run: its lead or one of its agents.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamTag {
    pub run_id: String,
    pub team_id: String,
    pub name: String,
    pub member: String,
    pub agent: Option<String>,
    pub copy: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TeamsState {
    pub teams: Vec<Team>,
    pub runs: Vec<TeamRun>,
}
