//! The shape of the texts, which fr.rs and en.rs both fill: a key one of them lacks does not compile.

#[derive(Clone, Copy, Debug)]
pub struct AsideExchange<'a> {
    pub question: &'a str,
    pub answer: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub branch: &'a str,
    pub base: &'a str,
    pub root: &'a str,
    pub main_root: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct Merge<'a> {
    pub branch: &'a str,
    pub base: &'a str,
    pub root: &'a str,
    pub main_root: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct PullRequest<'a> {
    pub branch: &'a str,
    pub base: &'a str,
    pub main_root: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct LeadPrompt<'a> {
    pub mate: &'a str,
    pub names: &'a [String],
    pub team: &'a str,
    pub lead: &'a str,
    pub user: &'a str,
    pub brief: &'a str,
    pub roster: &'a str,
    pub task: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct MemberPrompt<'a> {
    pub mate: &'a str,
    pub names: &'a [String],
    pub team: &'a str,
    pub name: &'a str,
    pub job: &'a str,
    pub lead: &'a str,
    pub user: &'a str,
    pub brief: &'a str,
    pub roster: &'a str,
    pub task: &'a str,
    pub before: &'a [String],
    pub ways: Option<MemberPromptWays<'a>>,
    pub news: bool,
    pub gate: &'a [String],
    pub verdict: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct MemberPromptWays<'a> {
    pub prompt: &'a str,
    pub skills: &'a [String],
}

#[derive(Clone, Copy, Debug)]
pub struct TriggerAuthor<'a> {
    pub kind: &'a str,
    pub name: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct AskLast<'a> {
    pub from: &'a str,
    pub text: &'a str,
}

pub struct ServerDictionary {
    /// what macOS shows when the user's password is asked for the lid's setting
    pub lid_password: &'static str,
    /// said when the server runs alone on a computer without Node, which hears what is dictated
    pub dictation_needs_node: &'static str,
    pub prompt: Prompt,
    pub limit: Limit,
    pub handoff: Handoff,
    pub process: Process,
    pub aside: Aside,
    pub sessions: Sessions,
    pub worktree: Worktree,
    pub normalizer: Normalizer,
    pub notifier: Notifier,
    pub push: Push,
    pub terminal: Terminal,
    pub editor: Editor,
    pub trust: Trust,
    pub files: Files,
    pub journal: Journal,
    pub mods: Mods,
    pub agents: Agents,
    pub teams: Teams,
    pub triggers: Triggers,
    pub scripts: Scripts,
    pub messengers: Messengers,
    pub devices: Devices,
    pub machines: Machines,
    pub tag_rules: TagRules,
    pub forges: Forges,
    pub computer: Computer,
    pub server: Server,
    pub console: Console,
    pub workers: Workers,
    pub rewind: Rewind,
    pub checkpoints: Checkpoints,
    pub tools: Tools,
    pub simulator: Simulator,
}

pub struct Prompt {
    pub pending: fn(&str) -> String,
    pub pull_requests: &'static str,
    pub run: &'static str,
    pub tester: PromptTester,
    pub shared_browser: fn(&str) -> String,
    pub chrome: fn(&str) -> String,
    pub formats: &'static str,
    pub secrets: fn(&str) -> String,
    pub workers: fn(&str, bool, &str) -> String,
    pub acp_browser: fn(&str, bool) -> String,
    pub acp_identity: fn(&str, &str, &str, &str) -> String,
    pub identity: fn(&str, &str, &str, bool, bool, bool) -> String,
    pub idle_compact: &'static str,
    pub mention_pipeline: fn(&str, &str, &str, &str) -> String,
    pub mention: fn(&str, &str, &str, &str, &str, bool) -> String,
    pub mention_asleep: fn(&str, &str) -> String,
    pub attached: fn(&[String]) -> String,
    pub rename: fn(&str) -> String,
    pub shared_browser_note: fn(&str) -> String,
    pub chrome_note: fn(&str) -> String,
    pub browser_switched: fn(&str) -> String,
    pub secrets_note: fn(&str) -> String,
    pub ways: fn(&str, &[String]) -> String,
    pub workers_note: fn(&str, bool, &str) -> String,
    pub aside: &'static str,
    pub aside_reply: fn(&[AsideExchange<'_>], &str) -> String,
    pub worktree: fn(Place<'_>) -> String,
    pub into_worktree: fn(Place<'_>) -> String,
    pub back_home: fn(&str) -> String,
    pub merge: fn(Merge<'_>) -> String,
    pub catch_up: fn(&str) -> String,
    pub pull_request: fn(PullRequest<'_>) -> String,
    pub run_name: fn(&str) -> String,
    pub webhook_data: fn(&str) -> String,
    pub script_output: fn(&str) -> String,
    pub show_result: &'static str,
    pub mention_tool: fn(&str, &str, bool) -> String,
    pub mention_github: fn(&str) -> String,
    pub mac_apps_on: &'static str,
    pub tool_connected: fn(&str) -> String,
    pub tool_not_connected: fn(&str) -> String,
    pub from_session: fn(&str, &str) -> String,
    pub files_moved_on: &'static str,
}

pub struct PromptTester {
    pub description: &'static str,
    pub prompt: &'static str,
    pub shared: &'static str,
}

impl PromptTester {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "prompt" => Some(self.prompt),
            "shared" => Some(self.shared),
            _ => None,
        }
    }
}

pub struct Limit {
    pub resume: fn(f64) -> String,
    pub paused: fn(&str) -> String,
    pub signed_in: &'static str,
}

pub struct Handoff {
    pub fresh: fn(&str) -> String,
    pub since: fn(&str) -> String,
    pub shown: fn(&str) -> String,
    pub go_on: &'static str,
    pub go_on_since: &'static str,
    pub user: &'static str,
    pub external: &'static str,
    pub ran: fn(&str) -> String,
    pub changed: fn(&str) -> String,
    pub read: fn(&str) -> String,
    pub cut: fn(f64) -> String,
    pub lost: &'static str,
}

pub struct Process {
    pub stopped: &'static str,
    pub refused: &'static str,
    pub timed_out: &'static str,
}

impl Process {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "stopped" => Some(self.stopped),
            "refused" => Some(self.refused),
            "timedOut" => Some(self.timed_out),
            _ => None,
        }
    }
}

pub struct Aside {
    pub too_long: &'static str,
    pub stopped_without_answer: &'static str,
    pub withdrawn: &'static str,
}

impl Aside {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "tooLong" => Some(self.too_long),
            "stoppedWithoutAnswer" => Some(self.stopped_without_answer),
            "withdrawn" => Some(self.withdrawn),
            _ => None,
        }
    }
}

pub struct Sessions {
    pub account_moved: fn(&str, &str, &str) -> String,
    pub over_budget: fn(&str) -> String,
    pub other_models: &'static str,
    pub capped: SessionsCapped,
    pub refused_unanswered: fn(f64) -> String,
    pub stopped: SessionsStopped,
    pub closing: &'static str,
    pub too_many: fn(f64) -> String,
    pub folder_gone: &'static str,
    pub uploads_gone: fn(f64) -> String,
    pub queued_attachments_lost: fn(f64) -> String,
    pub outside_roots: &'static str,
    pub remote_failed: fn(&str) -> String,
    pub request_gone: &'static str,
    pub no_browser: &'static str,
    pub no_secret: &'static str,
    pub secrets_outside_turn: &'static str,
    pub question_not_yes_no: &'static str,
    pub request_yes_no: &'static str,
    pub choose_answer: &'static str,
    pub not_anumber: fn(&str) -> String,
    pub killed: fn(&str) -> String,
    pub exited: fn(Option<f64>) -> String,
    pub resumed: fn(&str) -> String,
    pub resumed_with_history: fn(&str) -> String,
    pub next_message_continues: &'static str,
    pub untitled_conversation: &'static str,
    pub duplicate_of: fn(&str) -> String,
    pub nothing_to_duplicate: &'static str,
    pub log_failed: fn(&str, &str) -> String,
    pub stopping_no_start: &'static str,
    pub stopping_no_create: &'static str,
    pub claude_missing: &'static str,
    pub provider_missing: fn(&str) -> String,
    pub provider_needs_node: fn(&str) -> String,
    pub provider_off: fn(&str) -> String,
    pub provider_takes: fn(&str) -> String,
    pub agent_only: &'static str,
    pub claude_only: fn(&str) -> String,
    pub provider_mode: fn(&str) -> String,
    pub provider_signed_out: fn(&str, &str) -> String,
    pub agent_refused: &'static str,
    pub agent_model: fn(&str) -> String,
    pub agent_mode_at_start: &'static str,
    pub plan_no_write: &'static str,
    pub agent_no_images: fn(&str) -> String,
    pub agent_untrusted: fn(&str) -> String,
    pub agent_untrusted_start: fn(&str) -> String,
    pub agent_untrusted_moved: fn(&str) -> String,
    pub agent_busy: fn(&str, f64) -> String,
    pub agent_key_file: &'static str,
    pub key_file_refused: &'static str,
    pub agent_forbidden_mode: fn(&str) -> String,
    pub agent_unknown_modes: fn(&str) -> String,
    pub not_found: &'static str,
    pub already_open: &'static str,
    pub empty_name: &'static str,
    pub trust_needed: &'static str,
}

pub struct SessionsCapped {
    pub cost: fn(f64) -> String,
    pub time: fn(f64) -> String,
}

pub struct SessionsStopped {
    pub by_user: &'static str,
    pub server_stopped: &'static str,
    pub ended: &'static str,
    pub idle: &'static str,
    pub released: &'static str,
    pub updated: &'static str,
    pub agent_mode: &'static str,
    pub browser: &'static str,
    pub relaunched: &'static str,
    pub computer: &'static str,
    pub account: fn(&str) -> String,
    pub fallback: fn(&str) -> String,
    pub compacted: &'static str,
    pub moved: &'static str,
    pub for_room: &'static str,
    pub rewound: &'static str,
    pub signed_in: &'static str,
}

pub struct Worktree {
    pub preparing: &'static str,
    pub preparing_retry: &'static str,
    pub prepare_failed: fn(&str, &str) -> String,
    pub not_repo: &'static str,
    pub no_base: &'static str,
    pub no_commit: &'static str,
    pub unknown_base: fn(&str) -> String,
    pub not_copied: &'static str,
    pub setting_up: fn(&str) -> String,
    pub setup_failed: fn(&str) -> String,
    pub script_timed_out: &'static str,
    pub revived: fn(&str) -> String,
    pub borrowed: fn(&str) -> String,
    pub folder_gone: fn(&str, &str) -> String,
    pub wait_turn: fn(&str) -> String,
    pub nothing_to_merge: &'static str,
    pub not_isolated: &'static str,
    pub not_on_branch: fn(&str) -> String,
    pub mid_operation: &'static str,
    pub put_away_failed: fn(&str, &str) -> String,
    pub outside_roots: fn(&str) -> String,
    pub restricted: &'static str,
    pub merge_bubble: fn(&str) -> String,
    pub catch_up_bubble: fn(&str) -> String,
    pub pr_bubble: fn(&str) -> String,
}

pub struct Normalizer {
    pub yes: &'static str,
    pub no: &'static str,
    pub peer_unknown: &'static str,
    pub recipient_unknown: &'static str,
    pub sent_to: fn(&str, &str) -> String,
    pub search_in: &'static str,
    pub this_tool: &'static str,
    pub rule_whole_tool: fn(&str) -> String,
    pub rule_commands_starting_with: fn(&str) -> String,
    pub rule_command: fn(&str) -> String,
    pub rule_tool_on: fn(&str, &str) -> String,
    pub cause: NormalizerCause,
    pub refused_by_rule: fn(&str) -> String,
}

pub struct NormalizerCause {
    pub protected_file: fn(&str) -> String,
    pub given: fn(&str) -> String,
    pub ask_rule: &'static str,
    pub path: fn(&str) -> String,
    pub unknown: &'static str,
}

pub struct Notifier {
    pub test_title: &'static str,
    pub test_body: &'static str,
    pub finished: &'static str,
    pub permission: &'static str,
    pub question: &'static str,
    pub error: &'static str,
}

impl Notifier {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "testTitle" => Some(self.test_title),
            "testBody" => Some(self.test_body),
            "finished" => Some(self.finished),
            "permission" => Some(self.permission),
            "question" => Some(self.question),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct Push {
    pub discreet: &'static str,
    pub waiting: PushWaiting,
    pub tool: fn(&str, &str) -> String,
    pub allow: &'static str,
    pub deny: &'static str,
    pub denied: &'static str,
    pub permission: &'static str,
    pub only_device: &'static str,
    pub bad_subscription: &'static str,
}

pub struct PushWaiting {
    pub permission: fn(&str) -> String,
    pub question: fn(&str) -> String,
    pub finished: fn(&str) -> String,
    pub error: fn(&str) -> String,
}

pub struct Terminal {
    pub unsupported: &'static str,
    pub failed: &'static str,
    pub unavailable: &'static str,
    pub too_many: fn(f64) -> String,
    pub shell_failed: &'static str,
    pub no_folder: &'static str,
}

pub struct Editor {
    pub failed: fn(&str) -> String,
}

pub struct Trust {
    pub entry: fn(&str, &str) -> String,
    pub unreadable: &'static str,
}

pub struct Files {
    pub missing: fn(&str) -> String,
    pub bad_name: fn(&str) -> String,
    pub taken: fn(&str) -> String,
    pub too_big: &'static str,
    pub outside: &'static str,
}

pub struct Journal {
    pub missing: fn(&str) -> String,
    pub bad_name: fn(&str) -> String,
    pub too_big: &'static str,
    pub taken: fn(&str) -> String,
}

pub struct Mods {
    pub request: fn(&str) -> String,
    pub change: fn(&str) -> String,
    pub mcp: ModsMcp,
    pub services: ModsServices,
}

pub struct ModsMcp {
    pub no_request: &'static str,
    pub unknown: fn(&[String]) -> String,
    pub unknown_dashboard: fn(&[String]) -> String,
    pub too_many_dashboards: fn(f64) -> String,
    pub no_dashboard_name: &'static str,
    pub unknown_tiles: fn(&[String], &[String]) -> String,
    pub unreached: fn(bool) -> &'static str,
    pub no_action: fn(&str, &[String]) -> String,
    pub bad_name: &'static str,
    pub bad_save: fn(f64) -> String,
    pub to_fill: &'static str,
}

pub struct Agents {
    pub too_many: &'static str,
    pub presets: AgentsPresets,
}

pub struct AgentsPresets {
    pub developer: AgentsPresetsDeveloper,
    pub code_reviewer: AgentsPresetsCodeReviewer,
    pub qa_tester: AgentsPresetsQaTester,
    pub designer: AgentsPresetsDesigner,
    pub copywriter: AgentsPresetsCopywriter,
    pub seo: AgentsPresetsSeo,
    pub marketing: AgentsPresetsMarketing,
    pub research: AgentsPresetsResearch,
}

pub struct AgentsPresetsDeveloper {
    pub role: &'static str,
}

impl AgentsPresetsDeveloper {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsCodeReviewer {
    pub role: &'static str,
}

impl AgentsPresetsCodeReviewer {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsQaTester {
    pub role: &'static str,
}

impl AgentsPresetsQaTester {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsDesigner {
    pub role: &'static str,
}

impl AgentsPresetsDesigner {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsCopywriter {
    pub role: &'static str,
}

impl AgentsPresetsCopywriter {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsSeo {
    pub role: &'static str,
}

impl AgentsPresetsSeo {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsMarketing {
    pub role: &'static str,
}

impl AgentsPresetsMarketing {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct AgentsPresetsResearch {
    pub role: &'static str,
}

impl AgentsPresetsResearch {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "role" => Some(self.role),
            _ => None,
        }
    }
}

pub struct Teams {
    pub errors: TeamsErrors,
    pub unknown: &'static str,
    pub closed_while_waiting: &'static str,
    pub the_user: &'static str,
    pub starts_at_launch: &'static str,
    pub starts_after_one: fn(&[String], &[String]) -> String,
    pub starts_after: fn(&[String]) -> String,
    pub member_done: fn(&str, &str) -> String,
    pub member_failed: fn(&str, &str) -> String,
    pub member_done_said: fn(&str) -> String,
    pub member_ko: fn(&str, &str, &str) -> String,
    pub member_ko_goes_on: fn(&str, &str) -> String,
    pub wait_you: fn(&str) -> String,
    pub wait_lead: fn(&str) -> String,
    pub wait_delay: fn(f64) -> String,
    pub wait_pull_request: fn(&str, &str, &str, bool) -> String,
    pub pull_request_events_all: TeamsPullRequestEventsAll,
    pub pull_request_events: TeamsPullRequestEvents,
    pub waits_then: fn(&str) -> String,
    pub starts_on_ko: fn(&[String]) -> String,
    pub finishes_on_verdict: &'static str,
    pub limit_of: fn(f64, bool) -> String,
    pub ko_goes_to: fn(&[String]) -> String,
    pub waits_for: fn(&str, &str) -> String,
    pub member_no_verdict: fn(&str, &str) -> String,
    pub member_ko_routed: fn(&str, &str, &[String]) -> String,
    pub member_late: fn(&str, f64, &str) -> String,
    pub late_notice: fn(&str, f64, bool) -> String,
    pub on_ko: TeamsOnKo,
    pub ko_notice: fn(&str, &str, bool) -> String,
    pub script_reason: fn(Option<f64>, f64) -> String,
    pub script_timed_out: fn(f64) -> String,
    pub roster_script: &'static str,
    pub ko_output: fn(&str, &str) -> String,
    pub member_interrupted: fn(&str, &str) -> String,
    pub resume: &'static str,
    pub go_on: &'static str,
    pub continued: fn(&str) -> String,
    pub member_blocked: fn(&str, &[String], &str) -> String,
    pub too_big: fn(f64, f64) -> String,
    pub cannot_reopen: &'static str,
    pub waits_for_user: fn(&str, &str) -> String,
    pub all_done: fn(&str) -> String,
    pub paused: fn(f64, &str) -> String,
    pub ready_notice: fn(&str) -> String,
    pub message: fn(&str, &str) -> String,
    pub sent_back: fn(&str, &str, bool) -> String,
    pub returned: fn(&str, &str) -> String,
    pub go_with: fn(&str, &str) -> String,
    pub declined: fn(&str, &str, &str) -> String,
    pub lead_prompt: fn(LeadPrompt<'_>) -> String,
    pub member_prompt: fn(MemberPrompt<'_>) -> String,
    pub mcp: TeamsMcp,
}

pub struct TeamsErrors {
    pub invalid: &'static str,
    pub name: &'static str,
    pub folder: &'static str,
    pub lead: &'static str,
    pub member: &'static str,
    pub after: &'static str,
    pub cycle: &'static str,
    pub model: &'static str,
    pub effort: &'static str,
    pub mode: &'static str,
    pub command: &'static str,
    pub too_many: &'static str,
    pub unknown: &'static str,
    pub role: &'static str,
    pub rules: &'static str,
    pub restrict: &'static str,
    pub account: &'static str,
    pub script: &'static str,
}

impl TeamsErrors {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "invalid" => Some(self.invalid),
            "name" => Some(self.name),
            "folder" => Some(self.folder),
            "lead" => Some(self.lead),
            "member" => Some(self.member),
            "after" => Some(self.after),
            "cycle" => Some(self.cycle),
            "model" => Some(self.model),
            "effort" => Some(self.effort),
            "mode" => Some(self.mode),
            "command" => Some(self.command),
            "tooMany" => Some(self.too_many),
            "unknown" => Some(self.unknown),
            "role" => Some(self.role),
            "rules" => Some(self.rules),
            "restrict" => Some(self.restrict),
            "account" => Some(self.account),
            "script" => Some(self.script),
            _ => None,
        }
    }
}

pub struct TeamsPullRequestEventsAll {
    pub opened: &'static str,
    pub checks_passed: &'static str,
    pub approved: &'static str,
    pub merged: &'static str,
}

impl TeamsPullRequestEventsAll {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "opened" => Some(self.opened),
            "checksPassed" => Some(self.checks_passed),
            "approved" => Some(self.approved),
            "merged" => Some(self.merged),
            _ => None,
        }
    }
}

pub struct TeamsPullRequestEvents {
    pub opened: &'static str,
    pub checks_passed: &'static str,
    pub approved: &'static str,
    pub merged: &'static str,
}

impl TeamsPullRequestEvents {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "opened" => Some(self.opened),
            "checksPassed" => Some(self.checks_passed),
            "approved" => Some(self.approved),
            "merged" => Some(self.merged),
            _ => None,
        }
    }
}

pub struct TeamsOnKo {
    pub halt: &'static str,
    pub lead: &'static str,
    pub r#continue: &'static str,
}

impl TeamsOnKo {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "halt" => Some(self.halt),
            "lead" => Some(self.lead),
            "continue" => Some(self.r#continue),
            _ => None,
        }
    }
}

pub struct TeamsMcp {
    pub paused: &'static str,
    pub no_run: fn(&str) -> String,
    pub not_in_team: &'static str,
    pub no_such_tag: fn(&[String], &[String]) -> String,
    pub no_teammate: fn(&[String]) -> String,
    pub lead_only: &'static str,
    pub rename_lead_only: &'static str,
    pub no_run_name: &'static str,
    pub cannot_start: fn(&str) -> String,
    pub ended: &'static str,
    pub halted: &'static str,
    pub halted_start: &'static str,
    pub verdict_lead: &'static str,
    pub verdict_after_done: &'static str,
    pub not_from_team: &'static str,
    pub locked: &'static str,
    pub rules_from_page: &'static str,
    pub send_back: TeamsMcpSendBack,
    pub script_step: fn(&str) -> String,
    pub script_waited: fn(&str) -> String,
    pub script_start: fn(&str) -> String,
    pub script_send_back: fn(&str) -> String,
}

pub struct TeamsMcpSendBack {
    pub unknown: &'static str,
    pub ended: &'static str,
    pub self_: &'static str,
    pub not_done: &'static str,
    pub too_many: &'static str,
}

impl TeamsMcpSendBack {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "unknown" => Some(self.unknown),
            "ended" => Some(self.ended),
            "self" => Some(self.self_),
            "notDone" => Some(self.not_done),
            "tooMany" => Some(self.too_many),
            _ => None,
        }
    }
}

pub struct Triggers {
    pub hook_choices: TriggersHookChoices,
    pub unknown: &'static str,
    pub still_busy: &'static str,
    pub queue_full: &'static str,
    pub lost_in_queue: &'static str,
    pub changed_while_waiting: &'static str,
    pub no_seat: fn(f64, f64, f64, bool) -> String,
    pub paused: &'static str,
    pub disabled: &'static str,
    pub missed: fn(&str) -> String,
    pub ends: TriggersEnds,
    pub end_notice: fn(&str, &str, &str) -> String,
    pub script_notice: fn(&str, &str) -> String,
    pub missed_notice: fn(&str, &str, bool) -> String,
    pub held_notice: fn(&str) -> String,
    pub changed_notice: fn(&str, &str) -> String,
    pub deleted_notice: fn(&str, &str) -> String,
    pub created_notice: fn(&str, &str) -> String,
    pub author: fn(TriggerAuthor<'_>) -> String,
    pub no_test: &'static str,
    pub script_no_test: &'static str,
    pub script_failed: fn(Option<f64>, &str) -> String,
    pub script_timed_out: fn(f64) -> String,
    pub script_nothing: &'static str,
    pub script_stopped: &'static str,
    pub keys_elsewhere: &'static str,
    pub trust_needed: fn(&str) -> String,
    pub errors: TriggersErrors,
    pub mcp: TriggersMcp,
    pub linked_keys: fn(&[String]) -> String,
}

pub struct TriggersHookChoices {
    pub members: &'static str,
    pub choice: fn(f64) -> String,
}

pub struct TriggersEnds {
    pub succeeded: &'static str,
    pub errored: &'static str,
    pub limited: &'static str,
    pub capped: &'static str,
    pub unfinished: &'static str,
}

impl TriggersEnds {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "succeeded" => Some(self.succeeded),
            "errored" => Some(self.errored),
            "limited" => Some(self.limited),
            "capped" => Some(self.capped),
            "unfinished" => Some(self.unfinished),
            _ => None,
        }
    }
}

pub struct TriggersErrors {
    pub invalid: &'static str,
    pub name: &'static str,
    pub folder: &'static str,
    pub prompt: &'static str,
    pub cron: &'static str,
    pub role: &'static str,
    pub model: &'static str,
    pub effort: &'static str,
    pub mode: &'static str,
    pub rules: &'static str,
    pub unknown: &'static str,
    pub too_many: &'static str,
    pub restrict: &'static str,
    pub own_server: &'static str,
    pub may_start: &'static str,
    pub team: &'static str,
    pub script: &'static str,
}

impl TriggersErrors {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "invalid" => Some(self.invalid),
            "name" => Some(self.name),
            "folder" => Some(self.folder),
            "prompt" => Some(self.prompt),
            "cron" => Some(self.cron),
            "role" => Some(self.role),
            "model" => Some(self.model),
            "effort" => Some(self.effort),
            "mode" => Some(self.mode),
            "rules" => Some(self.rules),
            "unknown" => Some(self.unknown),
            "tooMany" => Some(self.too_many),
            "restrict" => Some(self.restrict),
            "ownServer" => Some(self.own_server),
            "mayStart" => Some(self.may_start),
            "team" => Some(self.team),
            "script" => Some(self.script),
            _ => None,
        }
    }
}

pub struct TriggersMcp {
    pub setting_refused: fn(&str) -> String,
    pub no_place_for_run: fn(f64) -> String,
    pub places_from_user: &'static str,
    pub max_live_bounds: fn(f64, f64) -> String,
    pub max_live_locked: &'static str,
    pub at_once_bounds: fn(f64) -> String,
    pub at_once_webhook_only: &'static str,
    pub no_member: &'static str,
    pub unknown_tool: fn(&str) -> String,
    pub no_tool_name: &'static str,
    pub tools_found: fn(&[String], &[String], &[String]) -> String,
    pub no_session: fn(&str) -> String,
    pub not_your_session: &'static str,
    pub rest_busy: &'static str,
    pub no_text: &'static str,
    pub no_enabled: &'static str,
    pub no_mode: &'static str,
    pub no_wait: &'static str,
    pub no_decision: &'static str,
    pub no_answers: &'static str,
    pub keys_in_page: &'static str,
    pub rules_from_page: &'static str,
    pub browser_from_page: &'static str,
    pub launch_choices_from_page: &'static str,
    pub provider_from_page: &'static str,
    pub session_provider_from_page: &'static str,
    pub unknown_agent: fn(&str, &[String]) -> String,
    pub agent_not_ready: fn(&str, &[String]) -> String,
    pub agent_no_resume: fn(&str) -> String,
    pub agent_model_fallback: fn(&str, &str, &str, &[String]) -> String,
    pub agent_model_unchecked: fn(&str, &str) -> String,
    pub claude_model_fallback: fn(&str, &[String]) -> String,
    pub mode_lowered: fn(&str, &str) -> String,
    pub agent_ignored: fn(&str, &[String]) -> String,
    pub agent_may_refuse: fn(&str) -> String,
    pub may_start_from_page: &'static str,
    pub spawned_from_page: &'static str,
    pub claude_md_from_page: &'static str,
    pub script_from_page: &'static str,
    pub script_folder: &'static str,
    pub no_bot: &'static str,
    pub which_bot: fn(&[String]) -> String,
    pub unknown_bot: fn(&str, &[String]) -> String,
    pub not_arun: &'static str,
    pub not_from_run: &'static str,
    pub widened_from_app: &'static str,
    pub mode_up_from_app: &'static str,
    pub no_name: &'static str,
    pub not_yours: &'static str,
    pub needs_approval: fn(&str) -> String,
    pub approval_in_app: fn(&str) -> String,
    pub approval_fields: &'static str,
    pub pipeline_from_plan_run: &'static str,
    pub no_tag_names: &'static str,
    pub bad_move: &'static str,
    pub no_section_change: &'static str,
    pub no_target: &'static str,
    pub bad_action: &'static str,
    pub pipeline_nothing: &'static str,
    pub no_tune: &'static str,
    pub bad_effort: &'static str,
    pub session_mode_up: &'static str,
    pub no_mod_change: &'static str,
    pub bad_icon: fn(&[String]) -> String,
    pub bad_refresh: fn(&[f64]) -> String,
    pub bad_refresh_trigger: &'static str,
    pub rail_unknown: fn(&[String], &[String]) -> String,
    pub paused_from_run: &'static str,
    pub no_tag: &'static str,
    pub too_many_tags: fn(f64) -> String,
    pub no_such_tag: fn(&[String]) -> String,
    pub no_such_section: fn(&str, &[String]) -> String,
    pub no_section: &'static str,
    pub too_many_sections: fn(f64) -> String,
    pub no_items: &'static str,
    pub finishing: &'static str,
    pub finishing_quietly: &'static str,
    pub unknown_browser: &'static str,
    pub unknown_model: &'static str,
    pub same_browser: &'static str,
    pub bad_site: &'static str,
    pub site_kept: fn(&str) -> String,
    pub site_already_kept: fn(&str) -> String,
    pub too_many_sites: fn(f64) -> String,
    pub switching_browser: &'static str,
    pub send_self: &'static str,
    pub send_from_run: &'static str,
    pub send_freer: fn(&str) -> String,
    pub send_to_lead: &'static str,
    pub only_own: &'static str,
    pub not_from_automation: &'static str,
    pub planning: &'static str,
    pub no_before: &'static str,
    pub no_catalog_mod: fn(&str, &[String]) -> String,
    pub no_machine: fn(&str, &[String]) -> String,
    pub no_start: &'static str,
    pub bad_shortcuts: &'static str,
    pub bad_rail_hidden: fn(&[String]) -> String,
    pub mac_not_confirmed: &'static str,
    pub mac_already_on: &'static str,
    pub mac_turning_on: fn(&[String]) -> String,
    pub tool_not_offered: fn(&str, &[String]) -> String,
    pub tool_already: fn(&str) -> String,
    pub tool_opened: fn(&str) -> String,
    pub result: TriggersMcpResult,
}

pub struct Scripts {
    pub missing_key: fn(&str) -> String,
    pub folder: &'static str,
}

pub struct Messengers {
    pub permission: fn(&str, &str, &str) -> String,
    pub switch_browser: &'static str,
    pub keep_signed_in: &'static str,
    pub with_approval: &'static str,
    pub question: fn(&str, &str) -> String,
    pub keys: fn(&str, &[String], &str) -> String,
    pub keys_in_page: fn(&str, &[String]) -> String,
    pub keys_given: fn(&[String], &[String]) -> String,
    pub key_count: fn(f64) -> String,
    pub key_refused: &'static str,
    pub key_gone: &'static str,
    pub key_as_text: &'static str,
    pub key_not_deleted: &'static str,
    pub allow: &'static str,
    pub send: &'static str,
    pub or_reply: &'static str,
    pub pick_one: &'static str,
    pub test: &'static str,
    pub deny: &'static str,
    pub always: &'static str,
    pub decided: MessengersDecided,
    pub answered: fn(&str) -> String,
    pub answered_elsewhere: &'static str,
    pub limit_title: fn(&str) -> String,
    pub limit_back_title: fn(&str) -> String,
    pub limit_away: fn(&[String], f64, Option<&str>) -> String,
    pub limit_back: fn(&str, &[String], f64, Option<&str>) -> String,
    pub limit_done: &'static str,
    pub limit_wait: &'static str,
    pub limit_back_yes: fn(&str) -> String,
    pub limit_stay: &'static str,
    pub expired: &'static str,
    pub go: MessengersGo,
    pub continued_in_file: &'static str,
    pub in_file_above: &'static str,
    pub not_whole: &'static str,
    pub change_not_given: &'static str,
    pub done: fn(&str, &str) -> String,
    pub mentioned: fn(&str, &str, &str) -> String,
    pub failed: fn(&str) -> String,
    pub linked: fn(&str) -> String,
    pub private_only: &'static str,
    pub relayed: &'static str,
    pub passed: fn(&str) -> String,
    pub session_gone: &'static str,
    pub files_sent: fn(&[String]) -> String,
    pub file_too_large: &'static str,
    pub agent_silent: &'static str,
    pub agent_failed: &'static str,
    pub not_linked: &'static str,
    pub file_refused: &'static str,
    pub no_sessions: &'static str,
    pub states: MessengersStates,
    pub which_trigger: fn(&[String]) -> String,
    pub which_folder: fn(&[String]) -> String,
    pub which_session: fn(&[String]) -> String,
    pub run_started: fn(&str) -> String,
    pub run_queued: fn(&str) -> String,
    pub run_failed: fn(&str, &str) -> String,
    pub session_started: fn(&str, &str) -> String,
    pub stopped: fn(&str) -> String,
    pub remote_on: fn(&str) -> String,
    pub following: fn(&str) -> String,
    pub unfollowed: fn(&str) -> String,
    pub muted: fn(&str) -> String,
    pub not_sent: &'static str,
    pub heard: fn(&str) -> String,
    pub voice_empty: &'static str,
    pub voice_failed: &'static str,
    pub voice_unavailable: fn(&[String]) -> String,
    pub context: MessengersContext,
    pub agent_prompt: &'static str,
    pub reset: &'static str,
    pub help: &'static str,
    pub commands: MessengersCommands,
    pub use_mac_apps: &'static str,
    pub connect_tool: &'static str,
}

pub struct MessengersDecided {
    pub allow: &'static str,
    pub deny: &'static str,
    pub always: &'static str,
}

impl MessengersDecided {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "allow" => Some(self.allow),
            "deny" => Some(self.deny),
            "always" => Some(self.always),
            _ => None,
        }
    }
}

pub struct MessengersGo {
    pub ask: fn(&str, &str, Option<AskLast<'_>>) -> String,
    pub or_reply: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub noted: &'static str,
    pub given: fn(&str) -> String,
    pub refused: fn(&str) -> String,
}

pub struct MessengersStates {
    pub starting: &'static str,
    pub work: &'static str,
    pub perm: &'static str,
    pub wait: &'static str,
    pub done: &'static str,
    pub closed: &'static str,
    pub error: &'static str,
}

impl MessengersStates {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "starting" => Some(self.starting),
            "work" => Some(self.work),
            "perm" => Some(self.perm),
            "wait" => Some(self.wait),
            "done" => Some(self.done),
            "closed" => Some(self.closed),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct MessengersContext {
    pub locale: &'static str,
    pub time: &'static str,
    pub sessions: &'static str,
    pub folders: &'static str,
    pub quote: &'static str,
    pub none: &'static str,
}

impl MessengersContext {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "locale" => Some(self.locale),
            "time" => Some(self.time),
            "sessions" => Some(self.sessions),
            "folders" => Some(self.folders),
            "quote" => Some(self.quote),
            "none" => Some(self.none),
            _ => None,
        }
    }
}

pub struct MessengersCommands {
    pub sessions: &'static str,
    pub run: &'static str,
    pub new: &'static str,
    pub stop: &'static str,
    pub remote: &'static str,
    pub follow: &'static str,
    pub mute: &'static str,
    pub unfollow: &'static str,
    pub reset: &'static str,
    pub help: &'static str,
}

impl MessengersCommands {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "sessions" => Some(self.sessions),
            "run" => Some(self.run),
            "new" => Some(self.new),
            "stop" => Some(self.stop),
            "remote" => Some(self.remote),
            "follow" => Some(self.follow),
            "mute" => Some(self.mute),
            "unfollow" => Some(self.unfollow),
            "reset" => Some(self.reset),
            "help" => Some(self.help),
            _ => None,
        }
    }
}

pub struct Devices {
    pub title: &'static str,
    pub asks: fn(&str) -> String,
    pub twice: &'static str,
    pub linked: fn(&str) -> String,
    pub refused: fn(&str) -> String,
    pub first_connection: fn(&str) -> String,
    pub revoked: fn(&str) -> String,
    pub revoked_all: fn(f64) -> String,
    pub forbidden: &'static str,
    pub access_lost: DevicesAccessLost,
    pub access_back: &'static str,
    pub no_access: &'static str,
    pub full: fn(f64) -> String,
}

pub struct DevicesAccessLost {
    pub starting: &'static str,
    pub no_tailscale: &'static str,
    pub signed_out: &'static str,
    pub https_off: &'static str,
    pub taken: &'static str,
    pub failed: &'static str,
}

impl DevicesAccessLost {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "starting" => Some(self.starting),
            "noTailscale" => Some(self.no_tailscale),
            "signedOut" => Some(self.signed_out),
            "httpsOff" => Some(self.https_off),
            "taken" => Some(self.taken),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct Machines {
    pub address: &'static str,
    pub full: &'static str,
    pub closed: &'static str,
    pub refused: &'static str,
    pub expired: &'static str,
    pub cancelled: &'static str,
    pub no_room: &'static str,
    pub unreachable: fn(&str) -> String,
    pub not_arrived: fn(&str) -> String,
    pub offline: fn(&str) -> String,
    pub not_there: fn(&str) -> String,
    pub gone: &'static str,
    pub start_unknown: fn(&str) -> String,
    pub trust_there: fn(&str) -> String,
}

pub struct TagRules {
    pub invalid: &'static str,
    pub unknown: fn(&str, &[String]) -> String,
    pub full: fn(f64) -> String,
    pub no_status: &'static str,
}

pub struct Forges {
    pub names: ForgesNames,
    pub off: fn(&str) -> String,
    pub missing: fn(&str) -> String,
    pub signed_out: fn(&str, &str) -> String,
    pub unknown_host: fn(&str) -> String,
    pub not_apull_request: &'static str,
    pub no_origin: &'static str,
    pub unknown_remote: fn(&str) -> String,
    pub failed: fn(&str, &str) -> String,
    pub unreadable: fn(&str) -> String,
    pub no_target: &'static str,
    pub not_linked: &'static str,
    pub unwatched: &'static str,
    pub ended: &'static str,
    pub news: ForgesNews,
    pub summary: fn(f64, &str, &[String], &str) -> String,
    pub wake: fn(&str) -> String,
    pub told: fn(&str, &str) -> String,
    pub shown: fn(f64, &str, &[String]) -> String,
}

pub struct ForgesNames {
    pub github: &'static str,
    pub gitea: &'static str,
}

impl ForgesNames {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "github" => Some(self.github),
            "gitea" => Some(self.gitea),
            _ => None,
        }
    }
}

pub struct ForgesNews {
    pub checks_passed: &'static str,
    pub checks_failed: &'static str,
    pub approved: &'static str,
    pub changes_requested: &'static str,
    pub commented: &'static str,
    pub merged: &'static str,
    pub closed: &'static str,
    pub conflicts: &'static str,
}

impl ForgesNews {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "checksPassed" => Some(self.checks_passed),
            "checksFailed" => Some(self.checks_failed),
            "approved" => Some(self.approved),
            "changesRequested" => Some(self.changes_requested),
            "commented" => Some(self.commented),
            "conflicts" => Some(self.conflicts),
            "merged" => Some(self.merged),
            "closed" => Some(self.closed),
            _ => None,
        }
    }
}

pub struct Computer {
    pub instructions: &'static str,
    pub data: &'static str,
    pub done: fn(&str, &str) -> String,
    pub picture: fn(f64, f64) -> String,
    pub unconfirmed: &'static str,
    pub hidden: &'static str,
    pub elements: &'static str,
    pub no_picture: &'static str,
    pub unread: &'static str,
    pub typed: fn(f64) -> String,
    pub waiting: ComputerWaiting,
    pub refused: fn(&str) -> String,
    pub blocked: ComputerBlocked,
    pub failed: ComputerFailed,
    pub unknown_app: fn(&[String]) -> String,
    pub missing: fn(&[String]) -> String,
    pub off: &'static str,
    pub stopped: &'static str,
    pub unknown_tool: fn(&str) -> String,
    pub bad_arguments: fn(&str) -> String,
    pub not_here: &'static str,
    pub unsupported: &'static str,
    pub terminal: &'static str,
    pub asks: fn(&str) -> String,
    pub driver: ComputerDriver,
}

pub struct ComputerWaiting {
    pub mouse: &'static str,
    pub user: &'static str,
    pub card: fn(&str) -> String,
}

pub struct ComputerBlocked {
    pub stale: &'static str,
    pub card_waiting: &'static str,
    pub no_app: &'static str,
    pub system_window: &'static str,
    pub plan_mode: &'static str,
    pub password: &'static str,
    pub shortcut: &'static str,
    pub sequence: &'static str,
    pub no_picture: &'static str,
    pub stale_picture: &'static str,
    pub no_window: &'static str,
    pub outside: &'static str,
    pub no_element: &'static str,
}

impl ComputerBlocked {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "stale" => Some(self.stale),
            "cardWaiting" => Some(self.card_waiting),
            "noApp" => Some(self.no_app),
            "systemWindow" => Some(self.system_window),
            "planMode" => Some(self.plan_mode),
            "password" => Some(self.password),
            "shortcut" => Some(self.shortcut),
            "sequence" => Some(self.sequence),
            "noPicture" => Some(self.no_picture),
            "stalePicture" => Some(self.stale_picture),
            "noWindow" => Some(self.no_window),
            "outside" => Some(self.outside),
            "noElement" => Some(self.no_element),
            _ => None,
        }
    }
}

pub struct ComputerFailed {
    pub turn_ended: &'static str,
    pub idle: &'static str,
    pub no_reading: &'static str,
    pub other: fn(&str) -> String,
}

pub struct ComputerDriver {
    pub network: &'static str,
    pub install: &'static str,
    pub checksum: &'static str,
    pub timeout: &'static str,
    pub stopped: &'static str,
}

impl ComputerDriver {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "network" => Some(self.network),
            "install" => Some(self.install),
            "checksum" => Some(self.checksum),
            "timeout" => Some(self.timeout),
            "stopped" => Some(self.stopped),
            _ => None,
        }
    }
}

pub struct Server {
    pub stopping_retry: &'static str,
    pub name_taken: fn(&str, &str) -> String,
}

pub struct Console {
    pub port_taken: fn(f64) -> String,
    pub cannot_start: &'static str,
    pub dev_bridge: &'static str,
    pub bookmark: &'static str,
    pub pair: fn(&str) -> String,
    pub folders: fn(&str) -> String,
    pub data: fn(&str) -> String,
    pub claude_missing: &'static str,
    pub claude_missing_agents: fn(&str) -> String,
    pub stop_hint: &'static str,
}

pub struct Workers {
    pub custom_agent: &'static str,
    pub review_prompt: fn(&str, &str, &str) -> String,
    pub scope: WorkersScope,
    pub diff_cut: fn(f64, f64) -> String,
    pub failed: &'static str,
    pub stopped: &'static str,
    pub key_file: &'static str,
    pub timeout: fn(f64) -> String,
    pub signed_out: fn(&str, &str) -> String,
    pub signed_out_own: fn(&str) -> String,
    pub no_read_only: fn(&str, &str) -> String,
    pub no_task_mode: fn(&str, &str) -> String,
    pub no_model_choice: fn(&str) -> String,
    pub stop_reason: fn(&str) -> String,
    pub image_prompt: fn(&str) -> String,
    pub no_image: &'static str,
    pub image_caption: fn(&str) -> String,
    pub image_relay: fn(&str, &str, &str) -> String,
    pub images: fn(&[String]) -> String,
    pub kind: WorkersKind,
    pub report_title: fn(&str, &str) -> String,
    pub report_failed: fn(&str) -> String,
    pub no_report: &'static str,
    pub report_cut: fn(f64) -> String,
    pub moved: &'static str,
    pub control_files: fn(&[String]) -> String,
    pub changed_files: fn(&[String], f64) -> String,
    pub denied: fn(f64) -> String,
    pub cost: fn(f64, &str) -> String,
    pub refuse: WorkersRefuse,
}

pub struct WorkersScope {
    pub uncommitted: &'static str,
    pub base: fn(&str) -> String,
    pub commit: fn(&str) -> String,
}

pub struct WorkersKind {
    pub review: &'static str,
    pub task: &'static str,
    pub image: &'static str,
}

impl WorkersKind {
    /// The text under the key the old server reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "review" => Some(self.review),
            "task" => Some(self.task),
            "image" => Some(self.image),
            _ => None,
        }
    }
}

pub struct WorkersRefuse {
    pub gone: &'static str,
    pub untrusted: &'static str,
    pub unavailable: fn(&str) -> String,
    pub too_many: fn(f64) -> String,
    pub one_task: &'static str,
    pub worker: &'static str,
    pub kind: &'static str,
    pub task: &'static str,
    pub model: &'static str,
    pub scope: &'static str,
    pub r#ref: fn(&str) -> String,
    pub no_worker: fn(&str) -> String,
    pub no_image_agent: &'static str,
    pub prompt: &'static str,
}

pub struct Rewind {
    pub gone: &'static str,
    pub compacted: &'static str,
    pub not_found: &'static str,
    pub team: &'static str,
    pub no_files: &'static str,
    pub files_stay: fn(&str) -> String,
}

pub struct Checkpoints {
    pub working: fn(&str) -> String,
    pub gone: &'static str,
    pub elsewhere: &'static str,
    pub interrupted: fn(&str) -> String,
    pub undone: fn(&str) -> String,
    pub too_big: fn(f64) -> String,
    pub too_big_to_keep: fn(f64) -> String,
    pub not_repo: &'static str,
    pub failed: fn(&str) -> String,
    pub off: &'static str,
    pub shared: fn(&[String]) -> String,
    pub not_kept: fn(&[String], f64) -> String,
}

pub struct Tools {
    pub unknown: &'static str,
    pub taken: fn(&str) -> String,
    pub failed: &'static str,
    pub too_many: &'static str,
    pub signed_out: fn(&str) -> String,
    pub unreachable: fn(&str) -> String,
    pub back: ToolsBack,
}

pub struct ModsServices {
    pub disconnected: &'static str,
    pub unknown: fn(&str) -> String,
    pub unreachable: &'static str,
    pub said: fn(&str, &str) -> String,
    pub sentry_reads: &'static str,
    pub jira_reads: &'static str,
    pub linear_reads: &'static str,
    pub jira_no_site: &'static str,
    pub missing: fn(&str) -> String,
    pub no_gh: &'static str,
    pub no_field: fn(&str, &[String]) -> String,
    pub bad_value: fn(&str, &[String]) -> String,
    pub no_move: fn(&str, &[String]) -> String,
}

pub struct TriggersMcpResult {
    pub same_image: &'static str,
    pub no_title: &'static str,
    pub no_items: &'static str,
    pub too_many: &'static str,
    pub not_visual: &'static str,
    pub no_proof: &'static str,
    pub one_card: &'static str,
    pub not_found: &'static str,
}

pub struct Simulator {
    pub failed: fn(&str) -> String,
    pub needs_node: &'static str,
    pub none: &'static str,
    pub no_device: &'static str,
    pub taken: fn(&str) -> String,
    pub not_started: fn(&str, &str) -> String,
    pub outside: fn(f64, f64) -> String,
    pub no_back: &'static str,
    pub no_fold: &'static str,
    pub no_app: &'static str,
    pub push_refused: &'static str,
    pub wrong_setting: fn(&str) -> String,
    pub launch_first: &'static str,
    pub half_set: fn(&[String], &str, &str) -> String,
    pub element_gone: &'static str,
    pub element_offscreen: &'static str,
    pub no_elements: &'static str,
    pub same_name: &'static str,
    pub no_place: &'static str,
    pub not_yours: &'static str,
    pub unknown_app_action: &'static str,
    pub unknown_state_action: &'static str,
    pub which_app: fn(&[String]) -> String,
    pub log_is_data: &'static str,
    pub screen_is_data: &'static str,
    pub unknown_image: &'static str,
    pub still_building: &'static str,
    pub only_launched_here: &'static str,
    pub no_log: &'static str,
    pub planning: &'static str,
    pub unknown_action: &'static str,
}

pub struct ToolsBack {
    pub done: ToolsBackPage,
    pub refused: ToolsBackPage,
    pub unknown: ToolsBackPage,
}

pub struct ToolsBackPage {
    pub title: &'static str,
    pub text: &'static str,
}
