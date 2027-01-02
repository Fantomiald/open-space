// Written by native/tools/convert-words.ts from src/i18n/: change the texts there and run it again.
//! The shape of the texts, which fr.rs and en.rs both fill: a key one of them lacks does not compile.

pub struct Dictionary {
    pub common: Common,
    pub session: Session,
    pub composer: Composer,
    pub settings: Settings,
    pub board: Board,
    pub mods: Mods,
    pub addons: Addons,
    pub automata: Automata,
    pub search: Search,
    pub usage: Usage,
    pub branches: Branches,
    pub showcase: Showcase,
    pub teams: Teams,
    pub focus: Focus,
    pub git: Git,
    pub onboarding: Onboarding,
    pub recap: Recap,
    pub tour: Tour,
    pub computer: Computer,
    pub swarm: Swarm,
    pub link: Link,
    pub offline: Offline,
}

pub struct Common {
    pub stack: CommonStack,
    pub duration: CommonDuration,
    pub sure: CommonSure,
    pub copied: &'static str,
    pub since: fn(&str) -> String,
    pub just_now: &'static str,
    pub ago: fn(&str) -> String,
    pub percent: fn(f64) -> String,
    pub reset: CommonReset,
    pub quota: CommonQuota,
    pub accounts: CommonAccounts,
    pub header: CommonHeader,
    pub notices: CommonNotices,
    pub app_card: CommonAppCard,
    pub signed_out_card: CommonSignedOutCard,
    pub phone_card: CommonPhoneCard,
    pub star: CommonStar,
    pub command_field: CommonCommandField,
    pub command_options: CommonCommandOptions,
    pub session_tag_prompt: &'static str,
    pub own_commands: CommonOwnCommands,
    pub error_boundary: CommonErrorBoundary,
    pub preview: CommonPreview,
    pub save: CommonSave,
    pub script: CommonScript,
    pub decisions: CommonDecisions,
    pub code: CommonCode,
    pub callouts: CommonCallouts,
    pub out: CommonOut,
    pub empty: CommonEmpty,
    pub notch: CommonNotch,
}

pub struct CommonStack {
    pub resize_columns: &'static str,
    pub resize_rows: &'static str,
    pub resize_title: &'static str,
}

impl CommonStack {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "resizeColumns" => Some(self.resize_columns),
            "resizeRows" => Some(self.resize_rows),
            "resizeTitle" => Some(self.resize_title),
            _ => None,
        }
    }
}

pub struct CommonDuration {
    pub seconds: fn(f64) -> String,
    pub minutes: fn(f64) -> String,
    pub hours: fn(f64, &str) -> String,
    pub days: fn(f64) -> String,
}

pub struct CommonSure {
    pub cancel: &'static str,
    pub delete: fn(&str) -> String,
    pub delete_yes: &'static str,
    pub remove: fn(&str) -> String,
    pub remove_yes: &'static str,
    pub uninstall: fn(&str) -> String,
    pub uninstall_yes: &'static str,
    pub uninstall_text: &'static str,
    pub unplug: &'static str,
    pub unplug_yes: &'static str,
    pub picture: &'static str,
    pub style: &'static str,
    pub making: &'static str,
    pub making_yes: &'static str,
    pub making_text: &'static str,
    pub automation: &'static str,
    pub role: &'static str,
    pub agent: &'static str,
    pub account: &'static str,
    pub keys: &'static str,
    pub keys_yes: &'static str,
    pub keys_text: &'static str,
    pub key: fn(&str) -> String,
    pub key_yes: &'static str,
    pub key_text: &'static str,
    pub film: &'static str,
    pub film_yes: &'static str,
    pub film_text: &'static str,
    pub logs: &'static str,
    pub logs_yes: &'static str,
    pub rule: &'static str,
    pub tag: &'static str,
    pub project: &'static str,
    pub group: &'static str,
    pub group_text: &'static str,
    pub restore: fn(&str) -> String,
    pub restore_yes: &'static str,
    pub restore_text: &'static str,
    pub fix: &'static str,
    pub fix_yes: &'static str,
    pub fix_text: &'static str,
}

pub struct CommonReset {
    pub today: &'static str,
    pub tomorrow: &'static str,
    pub on_date: fn(f64, &str) -> String,
    pub at: fn(&str, &str) -> String,
}

pub struct CommonQuota {
    pub heading: &'static str,
    pub windows: CommonQuotaWindows,
    pub hours: fn(f64) -> String,
    pub days: fn(f64) -> String,
    pub minutes: fn(f64) -> String,
    pub agent: fn(&str, Option<&str>) -> String,
    pub resets_at: fn(&str) -> String,
    pub reset_unknown: &'static str,
    pub note: &'static str,
}

pub struct CommonQuotaWindows {
    pub five_hour: &'static str,
    pub seven_day: &'static str,
    pub seven_day_opus: &'static str,
    pub seven_day_sonnet: &'static str,
    pub seven_day_fable: &'static str,
}

impl CommonQuotaWindows {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "five_hour" => Some(self.five_hour),
            "seven_day" => Some(self.seven_day),
            "seven_day_opus" => Some(self.seven_day_opus),
            "seven_day_sonnet" => Some(self.seven_day_sonnet),
            "seven_day_fable" => Some(self.seven_day_fable),
            _ => None,
        }
    }
}

pub struct CommonAccounts {
    pub main: &'static str,
    pub button: fn(&str) -> String,
    pub heading: &'static str,
    pub group: &'static str,
    pub group_button: fn(&str) -> String,
    pub chosen: fn(&str) -> String,
    pub manage: &'static str,
    pub add: &'static str,
    pub moved_short: &'static str,
    pub moved: fn(&str, &str) -> String,
    pub confirm_moved: &'static str,
    pub signed_out: &'static str,
    pub signing_in: &'static str,
    pub expired: &'static str,
    pub expired_hint: &'static str,
    pub sign_in_again: &'static str,
    pub reopen_sign_in: &'static str,
    pub usage: fn(Option<f64>, Option<f64>) -> String,
    pub no_usage: &'static str,
    pub no_usage_short: &'static str,
    pub silent_usage: &'static str,
    pub to_confirm: &'static str,
    pub sign_in_hint: &'static str,
    pub of_budget: fn(&str) -> String,
    pub session: &'static str,
    pub session_hint: &'static str,
    pub is_default: &'static str,
    pub make_default: &'static str,
    pub login: &'static str,
    pub remove: &'static str,
    pub rename: &'static str,
    pub color: &'static str,
    pub colors: CommonAccountsColors,
    pub name: &'static str,
    pub name_placeholder: &'static str,
    pub add_hint: &'static str,
    pub cancel: &'static str,
    pub sessions: fn(f64) -> String,
    pub fallback: &'static str,
    pub fallback_hint: &'static str,
    pub uses: &'static str,
    pub automata: &'static str,
    pub automata_hint: &'static str,
    pub automata_default: &'static str,
    pub subscriptions: &'static str,
    pub api_keys: &'static str,
    pub at_limit: &'static str,
    pub near_limit: &'static str,
    pub five_hour: &'static str,
    pub detailed_usage: &'static str,
    pub this_month: &'static str,
    pub seen: fn(&str) -> String,
    pub seen_hint: &'static str,
    pub week: &'static str,
    pub plan: fn(&str) -> String,
    pub pay_as_you_go: &'static str,
    pub on_this_computer: &'static str,
    pub more: fn(&str) -> String,
    pub kind: &'static str,
    pub kinds: CommonAccountsKinds,
    pub provider: &'static str,
    pub providers: CommonAccountsProviders,
    pub key: &'static str,
    pub key_kept: &'static str,
    pub url: &'static str,
    pub region: &'static str,
    pub models: &'static str,
    pub models_hint: &'static str,
    pub budget: &'static str,
    pub budget_hint: &'static str,
    pub api_hint: &'static str,
    pub spent: fn(&str, Option<&str>) -> String,
    pub some_uncounted: &'static str,
    pub uncounted: fn(&str) -> String,
    pub no_key: &'static str,
    pub edit: &'static str,
    pub save: &'static str,
    pub add_api: &'static str,
    pub add_title: &'static str,
    pub claude: &'static str,
    pub edit_title: fn(&str) -> String,
    pub back: &'static str,
    pub kinds_text: CommonAccountsKindsText,
    pub providers_text: CommonAccountsProvidersText,
    pub key_bedrock: &'static str,
    pub key_where: CommonAccountsKeyWhere,
    pub key_optional: &'static str,
    pub model_local: &'static str,
    pub local_hint: &'static str,
    pub budget_none: &'static str,
    pub models_optional: &'static str,
    pub model_default: &'static str,
    pub agents: CommonAccountsAgents,
}

pub struct CommonAccountsColors {
    pub orange: &'static str,
    pub green: &'static str,
    pub violet: &'static str,
    pub pink: &'static str,
    pub teal: &'static str,
    pub sand: &'static str,
}

impl CommonAccountsColors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "orange" => Some(self.orange),
            "green" => Some(self.green),
            "violet" => Some(self.violet),
            "pink" => Some(self.pink),
            "teal" => Some(self.teal),
            "sand" => Some(self.sand),
            _ => None,
        }
    }
}

pub struct CommonAccountsKinds {
    pub subscription: &'static str,
    pub api: &'static str,
}

impl CommonAccountsKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "subscription" => Some(self.subscription),
            "api" => Some(self.api),
            _ => None,
        }
    }
}

pub struct CommonAccountsProviders {
    pub anthropic: &'static str,
    pub deepseek: &'static str,
    pub openrouter: &'static str,
    pub bedrock: &'static str,
    pub ollama: &'static str,
    pub lmstudio: &'static str,
    pub custom: &'static str,
}

impl CommonAccountsProviders {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "anthropic" => Some(self.anthropic),
            "deepseek" => Some(self.deepseek),
            "openrouter" => Some(self.openrouter),
            "bedrock" => Some(self.bedrock),
            "ollama" => Some(self.ollama),
            "lmstudio" => Some(self.lmstudio),
            "custom" => Some(self.custom),
            _ => None,
        }
    }
}

pub struct CommonAccountsKindsText {
    pub subscription: &'static str,
    pub api: &'static str,
}

impl CommonAccountsKindsText {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "subscription" => Some(self.subscription),
            "api" => Some(self.api),
            _ => None,
        }
    }
}

pub struct CommonAccountsProvidersText {
    pub anthropic: &'static str,
    pub deepseek: &'static str,
    pub openrouter: &'static str,
    pub bedrock: &'static str,
    pub ollama: &'static str,
    pub lmstudio: &'static str,
    pub custom: &'static str,
}

impl CommonAccountsProvidersText {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "anthropic" => Some(self.anthropic),
            "deepseek" => Some(self.deepseek),
            "openrouter" => Some(self.openrouter),
            "bedrock" => Some(self.bedrock),
            "ollama" => Some(self.ollama),
            "lmstudio" => Some(self.lmstudio),
            "custom" => Some(self.custom),
            _ => None,
        }
    }
}

pub struct CommonAccountsKeyWhere {
    pub anthropic: &'static str,
    pub deepseek: &'static str,
    pub openrouter: &'static str,
    pub bedrock: &'static str,
    pub ollama: &'static str,
    pub lmstudio: &'static str,
    pub custom: &'static str,
}

impl CommonAccountsKeyWhere {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "anthropic" => Some(self.anthropic),
            "deepseek" => Some(self.deepseek),
            "openrouter" => Some(self.openrouter),
            "bedrock" => Some(self.bedrock),
            "ollama" => Some(self.ollama),
            "lmstudio" => Some(self.lmstudio),
            "custom" => Some(self.custom),
            _ => None,
        }
    }
}

pub struct CommonAccountsAgents {
    pub add_account: &'static str,
    pub account: CommonAccountsAgentsAccount,
    pub no_usage: fn(&str) -> String,
    pub others: &'static str,
    pub search: &'static str,
    pub here: &'static str,
    pub in_list: &'static str,
    pub own: &'static str,
    pub see_all: fn(f64) -> String,
    pub own_text: &'static str,
    pub site: &'static str,
    pub here_text: &'static str,
    pub missing_text: &'static str,
    pub ready_text: &'static str,
    pub install: &'static str,
    pub install_on_site: fn(&str) -> String,
    pub runs: &'static str,
    pub sign_in: &'static str,
    pub sign_in_own: fn(&str) -> String,
    pub recheck: &'static str,
    pub checking: &'static str,
    pub add: &'static str,
    pub add_named: fn(&str) -> String,
    pub name: &'static str,
    pub name_hint: &'static str,
    pub name_placeholder: &'static str,
    pub command: &'static str,
    pub command_hint: &'static str,
    pub command_placeholder: &'static str,
    pub model_placeholder: &'static str,
    pub off: &'static str,
    pub signed_out: &'static str,
    pub not_found: &'static str,
    pub needs_node: fn(&str) -> String,
    pub on_computer: &'static str,
    pub invalid: CommonAccountsAgentsInvalid,
    pub kind: &'static str,
    pub ready: fn(Option<&str>) -> String,
    pub settings: &'static str,
    pub move_up: &'static str,
    pub move_down: &'static str,
    pub model: &'static str,
    pub model_hint: &'static str,
    pub r#use: fn(&str) -> String,
    pub use_hint: &'static str,
    pub claude_only: &'static str,
    pub done: &'static str,
    pub custom: &'static str,
    pub remove_custom: &'static str,
    pub at_limit: &'static str,
    pub at_limit_hint: &'static str,
    pub relay: &'static str,
    pub relay_note: &'static str,
    pub relay_drag: &'static str,
    pub relay_use: fn(&str) -> String,
    pub images: CommonAccountsAgentsImages,
}

pub struct CommonAccountsAgentsAccount {
    pub title: fn(&str) -> String,
    pub sign_in: fn(&str) -> String,
    pub gemini: &'static str,
    pub copilot: &'static str,
    pub only_one: fn(&str) -> String,
    pub opencode: &'static str,
    pub name: &'static str,
    pub key: &'static str,
    pub key_hint: &'static str,
    pub key_kept: &'static str,
    pub key_missing: &'static str,
    pub missing: fn(&str) -> String,
    pub run: &'static str,
    pub remove: &'static str,
}

pub struct CommonAccountsAgentsInvalid {
    pub empty: &'static str,
    pub operator: &'static str,
    pub unclosed: &'static str,
    pub no_program: &'static str,
}

impl CommonAccountsAgentsInvalid {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "empty" => Some(self.empty),
            "operator" => Some(self.operator),
            "unclosed" => Some(self.unclosed),
            "noProgram" => Some(self.no_program),
            _ => None,
        }
    }
}

pub struct CommonAccountsAgentsImages {
    pub title: &'static str,
    pub who: &'static str,
    pub who_hint: &'static str,
    pub none: &'static str,
    pub none_hint: &'static str,
    pub auto: &'static str,
    pub auto_order: fn(&[String]) -> String,
    pub none_ready: &'static str,
    pub tool: CommonAccountsAgentsImagesTool,
    pub not_found: &'static str,
    pub off: &'static str,
    pub signed_out: &'static str,
    pub others: fn(&[String]) -> String,
    pub relay: &'static str,
    pub relay_hint: &'static str,
}

pub struct CommonAccountsAgentsImagesTool {
    pub codex: &'static str,
    pub gemini: &'static str,
    pub opencode: &'static str,
}

impl CommonAccountsAgentsImagesTool {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "codex" => Some(self.codex),
            "gemini" => Some(self.gemini),
            "opencode" => Some(self.opencode),
            _ => None,
        }
    }
}

pub struct CommonHeader {
    pub disconnected: &'static str,
    pub rooms: &'static str,
    pub dashboards: &'static str,
    pub tools: &'static str,
    pub mods: &'static str,
    pub dashboards_news: &'static str,
    pub recap: &'static str,
    pub automata_tab: &'static str,
    pub teams_tab: &'static str,
    pub sessions_tab: &'static str,
    pub projects: &'static str,
    pub all_projects: &'static str,
    pub project_title: fn(&str, bool) -> String,
    pub session: &'static str,
    pub sessions: &'static str,
    pub automaton: &'static str,
    pub automatons: &'static str,
    pub commands: &'static str,
    pub search: &'static str,
    pub search_title: fn(&str) -> String,
    pub settings: &'static str,
    pub settings_title: fn(&str) -> String,
    pub settings_update: &'static str,
    pub settings_app_update: &'static str,
    pub phone_down: fn(&str) -> String,
}

pub struct CommonNotices {
    pub connecting: &'static str,
    pub stopped: &'static str,
    pub unpaired: &'static str,
    pub unreachable_phone: &'static str,
    pub unpaired_phone: &'static str,
    pub claude_missing: &'static str,
    pub claude_missing_agents: fn(&str) -> String,
    pub not_connected: &'static str,
    pub message_back: &'static str,
    pub files_need_connection: &'static str,
    pub leaves_on_return: fn(f64) -> String,
    pub session_gone: &'static str,
    pub not_allowed_back: &'static str,
    pub not_confirmed: &'static str,
    pub not_from_phone: &'static str,
    pub not_on_machine: fn(&str) -> String,
    pub machine_offline: fn(&str) -> String,
    pub too_long: fn(f64) -> String,
    pub waiting_for_you: fn(&str) -> String,
    pub went_on: fn(&str) -> String,
}

pub struct CommonAppCard {
    pub title: &'static str,
    pub text: fn(&str) -> String,
    pub later: &'static str,
    pub close: &'static str,
}

pub struct CommonSignedOutCard {
    pub title: fn(&str) -> String,
    pub text: fn(f64) -> String,
    pub later: &'static str,
    pub close: &'static str,
}

pub struct CommonPhoneCard {
    pub title: &'static str,
    pub text: &'static str,
    pub link: &'static str,
    pub close: &'static str,
}

impl CommonPhoneCard {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "link" => Some(self.link),
            "close" => Some(self.close),
            _ => None,
        }
    }
}

pub struct CommonStar {
    pub title: &'static str,
    pub text: &'static str,
    pub star: &'static str,
    pub later: &'static str,
    pub close: &'static str,
}

impl CommonStar {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "star" => Some(self.star),
            "later" => Some(self.later),
            "close" => Some(self.close),
            _ => None,
        }
    }
}

pub struct CommonCommandField {
    pub commands: &'static str,
}

impl CommonCommandField {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "commands" => Some(self.commands),
            _ => None,
        }
    }
}

pub struct CommonCommandOptions {
    pub effort: CommonCommandOptionsEffort,
    pub model: CommonCommandOptionsModel,
    pub advisor: CommonCommandOptionsAdvisor,
    pub output_style: CommonCommandOptionsOutputStyle,
}

pub struct CommonCommandOptionsEffort {
    pub low: &'static str,
    pub medium: &'static str,
    pub high: &'static str,
    pub xhigh: &'static str,
    pub max: &'static str,
    pub auto: &'static str,
}

impl CommonCommandOptionsEffort {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "low" => Some(self.low),
            "medium" => Some(self.medium),
            "high" => Some(self.high),
            "xhigh" => Some(self.xhigh),
            "max" => Some(self.max),
            "auto" => Some(self.auto),
            _ => None,
        }
    }
}

pub struct CommonCommandOptionsModel {
    pub default: &'static str,
    pub opus: &'static str,
    pub sonnet: &'static str,
    pub haiku: &'static str,
    pub fable: &'static str,
    pub opusplan: &'static str,
    pub opus_1m: &'static str,
    pub sonnet_1m: &'static str,
    pub fable_1m: &'static str,
}

impl CommonCommandOptionsModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "default" => Some(self.default),
            "opus" => Some(self.opus),
            "sonnet" => Some(self.sonnet),
            "haiku" => Some(self.haiku),
            "fable" => Some(self.fable),
            "opusplan" => Some(self.opusplan),
            "opus[1m]" => Some(self.opus_1m),
            "sonnet[1m]" => Some(self.sonnet_1m),
            "fable[1m]" => Some(self.fable_1m),
            _ => None,
        }
    }
}

pub struct CommonCommandOptionsAdvisor {
    pub fable: &'static str,
    pub opus: &'static str,
    pub sonnet: &'static str,
    pub off: &'static str,
}

impl CommonCommandOptionsAdvisor {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "fable" => Some(self.fable),
            "opus" => Some(self.opus),
            "sonnet" => Some(self.sonnet),
            "off" => Some(self.off),
            _ => None,
        }
    }
}

pub struct CommonCommandOptionsOutputStyle {
    pub default: &'static str,
    pub proactive: &'static str,
    pub concise: &'static str,
    pub explanatory: &'static str,
    pub learning: &'static str,
}

impl CommonCommandOptionsOutputStyle {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "default" => Some(self.default),
            "Proactive" => Some(self.proactive),
            "Concise" => Some(self.concise),
            "Explanatory" => Some(self.explanatory),
            "Learning" => Some(self.learning),
            _ => None,
        }
    }
}

pub struct CommonOwnCommands {
    pub btw: CommonOwnCommandsBtw,
    pub tag: CommonOwnCommandsTag,
    pub session_tag: CommonOwnCommandsSessionTag,
    pub rename: CommonOwnCommandsRename,
    pub plan: CommonOwnCommandsPlan,
    pub review: CommonOwnCommandsReview,
    pub copy: CommonOwnCommandsCopy,
    pub export: CommonOwnCommandsExport,
    pub diff: CommonOwnCommandsDiff,
    pub cost: CommonOwnCommandsCost,
    pub fork: CommonOwnCommandsFork,
    pub remote_control: CommonOwnCommandsRemoteControl,
    pub secret: CommonOwnCommandsSecret,
    pub stop: CommonOwnCommandsStop,
    pub resume: CommonOwnCommandsResume,
    pub stats: CommonOwnCommandsStats,
    pub status: CommonOwnCommandsStatus,
    pub help: CommonOwnCommandsHelp,
    pub release_notes: CommonOwnCommandsReleaseNotes,
    pub login: CommonOwnCommandsLogin,
    pub logout: CommonOwnCommandsLogout,
}

pub struct CommonOwnCommandsBtw {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsBtw {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsTag {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsTag {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsSessionTag {
    pub description: &'static str,
}

impl CommonOwnCommandsSessionTag {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsRename {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsRename {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsPlan {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsPlan {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsReview {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsReview {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsCopy {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsCopy {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsExport {
    pub description: &'static str,
}

impl CommonOwnCommandsExport {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsDiff {
    pub description: &'static str,
}

impl CommonOwnCommandsDiff {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsCost {
    pub description: &'static str,
}

impl CommonOwnCommandsCost {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsFork {
    pub description: &'static str,
}

impl CommonOwnCommandsFork {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsRemoteControl {
    pub description: &'static str,
}

impl CommonOwnCommandsRemoteControl {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsSecret {
    pub description: &'static str,
    pub argument_hint: &'static str,
}

impl CommonOwnCommandsSecret {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "argumentHint" => Some(self.argument_hint),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsStop {
    pub description: &'static str,
}

impl CommonOwnCommandsStop {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsResume {
    pub description: &'static str,
}

impl CommonOwnCommandsResume {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsStats {
    pub description: &'static str,
}

impl CommonOwnCommandsStats {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsStatus {
    pub description: &'static str,
}

impl CommonOwnCommandsStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsHelp {
    pub description: fn(&str) -> String,
}

pub struct CommonOwnCommandsReleaseNotes {
    pub description: &'static str,
}

impl CommonOwnCommandsReleaseNotes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsLogin {
    pub description: &'static str,
}

impl CommonOwnCommandsLogin {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonOwnCommandsLogout {
    pub description: &'static str,
}

impl CommonOwnCommandsLogout {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            _ => None,
        }
    }
}

pub struct CommonErrorBoundary {
    pub title: &'static str,
    pub body: &'static str,
    pub reload: &'static str,
}

impl CommonErrorBoundary {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "body" => Some(self.body),
            "reload" => Some(self.reload),
            _ => None,
        }
    }
}

pub struct CommonPreview {
    pub today: fn(&str) -> String,
    pub today_none: &'static str,
    pub none: &'static str,
    pub now: fn(&str) -> String,
    pub hour_label: fn(f64, &str) -> String,
    pub reset: &'static str,
}

pub struct CommonSave {
    pub pending: &'static str,
    pub saved: &'static str,
}

impl CommonSave {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pending" => Some(self.pending),
            "saved" => Some(self.saved),
            _ => None,
        }
    }
}

pub struct CommonScript {
    pub command: &'static str,
    pub minutes: &'static str,
    pub keys: &'static str,
    pub bad_key: fn(&str) -> String,
    pub too_many_keys: fn(f64) -> String,
    pub note: &'static str,
    pub result: &'static str,
    pub exit_code: fn(f64) -> String,
    pub timed_out: &'static str,
    pub stopped: &'static str,
    pub no_code: &'static str,
    pub duration: &'static str,
    pub output: &'static str,
    pub no_output: &'static str,
}

pub struct CommonDecisions {
    pub allow: &'static str,
    pub deny: &'static str,
    pub always: &'static str,
}

impl CommonDecisions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "allow" => Some(self.allow),
            "deny" => Some(self.deny),
            "always" => Some(self.always),
            _ => None,
        }
    }
}

pub struct CommonCode {
    pub copy: &'static str,
    pub copy_title: &'static str,
    pub run: &'static str,
    pub run_title: &'static str,
}

impl CommonCode {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "copy" => Some(self.copy),
            "copyTitle" => Some(self.copy_title),
            "run" => Some(self.run),
            "runTitle" => Some(self.run_title),
            _ => None,
        }
    }
}

pub struct CommonCallouts {
    pub note: &'static str,
    pub tip: &'static str,
    pub important: &'static str,
    pub warning: &'static str,
    pub caution: &'static str,
}

impl CommonCallouts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "note" => Some(self.note),
            "tip" => Some(self.tip),
            "important" => Some(self.important),
            "warning" => Some(self.warning),
            "caution" => Some(self.caution),
            _ => None,
        }
    }
}

pub struct CommonOut {
    pub pop_out: &'static str,
    pub put_back: &'static str,
    pub pin: &'static str,
    pub unpin: &'static str,
    pub close: &'static str,
}

impl CommonOut {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "popOut" => Some(self.pop_out),
            "putBack" => Some(self.put_back),
            "pin" => Some(self.pin),
            "unpin" => Some(self.unpin),
            "close" => Some(self.close),
            _ => None,
        }
    }
}

pub struct CommonEmpty {
    pub changes: &'static str,
    pub settled: &'static str,
    pub automata: CommonEmptyAutomata,
    pub automata_filtered: CommonEmptyAutomataFiltered,
    pub trigger_runs: CommonEmptyTriggerRuns,
    pub external_runs: &'static str,
    pub branches: &'static str,
    pub not_repo: &'static str,
    pub logs: CommonEmptyLogs,
    pub settings: &'static str,
    pub subagents: CommonEmptySubagents,
    pub quiet_week: CommonEmptyQuietWeek,
    pub group_feed: CommonEmptyGroupFeed,
    pub sessions: &'static str,
}

pub struct CommonEmptyAutomata {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyAutomata {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptyAutomataFiltered {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyAutomataFiltered {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptyTriggerRuns {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyTriggerRuns {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptyLogs {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyLogs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptySubagents {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptySubagents {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptyQuietWeek {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyQuietWeek {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonEmptyGroupFeed {
    pub title: &'static str,
    pub text: &'static str,
}

impl CommonEmptyGroupFeed {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct CommonNotch {
    pub label: &'static str,
    pub waiting: fn(f64) -> String,
    pub failed: fn(f64) -> String,
    pub finished: fn(f64) -> String,
    pub working: fn(f64) -> String,
    pub idle: &'static str,
    pub away: &'static str,
    pub open: &'static str,
    pub back: &'static str,
    pub wants_keys: &'static str,
    pub wants_whole: &'static str,
    pub wants_several: &'static str,
    pub wants_limit: &'static str,
    pub wants_you: &'static str,
    pub reply: &'static str,
    pub task: &'static str,
    pub start: &'static str,
    pub five_hours: &'static str,
    pub longer: &'static str,
}

pub struct Session {
    pub files: fn(f64) -> String,
    pub machine: SessionMachine,
    pub detail: SessionDetail,
    pub remote: SessionRemote,
    pub servers: SessionServers,
    pub background: SessionBackground,
    pub message: SessionMessage,
    pub feed: SessionFeed,
    pub search: SessionSearch,
    pub mcp: SessionMcp,
    pub context: SessionContext,
    pub cache: SessionCache,
    pub usage: SessionUsage,
    pub terminal: SessionTerminal,
    pub panel: SessionPanel,
    pub pages: SessionPages,
    pub simulator: SessionSimulator,
    pub browser: SessionBrowser,
    pub explorer: SessionExplorer,
    pub changes: SessionChanges,
    pub aside: SessionAside,
    pub list: SessionList,
    pub status: SessionStatus,
    pub pending: SessionPending,
    pub pull_requests: SessionPullRequests,
    pub todo: SessionTodo,
    pub states: SessionStates,
    pub models: SessionModels,
    pub modes: SessionModes,
}

pub struct SessionMachine {
    pub on: fn(&str) -> String,
    pub offline: &'static str,
    pub offline_since: fn(&str) -> String,
    pub away: fn(&str) -> String,
}

pub struct SessionDetail {
    pub resize_split: &'static str,
    pub label: fn(&str) -> String,
    pub default_model: &'static str,
    pub new_name: &'static str,
    pub tag: &'static str,
    pub tag_placeholder: &'static str,
    pub rename: &'static str,
    pub rename_hint: &'static str,
    pub rename_label: fn(&str) -> String,
    pub search: &'static str,
    pub search_close: &'static str,
    pub more: &'static str,
    pub remote: &'static str,
    pub search_title: &'static str,
    pub interrupt: &'static str,
    pub interrupt_title: &'static str,
    pub duplicate: &'static str,
    pub keys: &'static str,
    pub keys_title: &'static str,
    pub keys_held: fn(f64) -> String,
    pub terminal_here: &'static str,
    pub open_in: &'static str,
    pub open_in_editor: fn(&str) -> String,
    pub file_in: &'static str,
    pub make_rule: &'static str,
    pub terminal: &'static str,
    pub explorer: &'static str,
    pub files: &'static str,
    pub duplicate_title: &'static str,
    pub rest: &'static str,
    pub rest_title: &'static str,
    pub wake: &'static str,
    pub wake_title: &'static str,
    pub mark_unread: &'static str,
    pub pin: &'static str,
    pub unpin: &'static str,
    pub switch_off: &'static str,
    pub switch_off_title: &'static str,
    pub zoom: &'static str,
    pub unzoom: &'static str,
    pub unzoom_title: &'static str,
    pub hide: &'static str,
    pub change_tag: &'static str,
    pub remove_tag: fn(&str) -> String,
    pub add_tag: &'static str,
    pub tag_short: &'static str,
    pub tag_list: &'static str,
    pub tag_search: &'static str,
    pub tag_suggested: &'static str,
    pub your_tags: &'static str,
    pub other_tags: &'static str,
    pub keep_in_tags: &'static str,
    pub tags_full: &'static str,
    pub create_tag: fn(&str) -> String,
    pub tag_picker_hint: &'static str,
    pub manage_tags: &'static str,
    pub keep_suggested: fn(&str) -> String,
    pub drop_suggested: fn(&str) -> String,
    pub suggested_title: &'static str,
    pub open_page: fn(&str) -> String,
    pub untrusted: &'static str,
    pub untrusted_title: &'static str,
    pub switch_off_question: fn(&str) -> String,
    pub rest_question: fn(&str) -> String,
    pub stops_with: fn(&str) -> String,
    pub switch_off_text: &'static str,
    pub switch_off_agent: fn(&str) -> String,
    pub switch_off_agent_only: fn(&str) -> String,
    pub cancel: &'static str,
    pub plan: fn(f64, f64) -> String,
}

pub struct SessionRemote {
    pub states: SessionRemoteStates,
    pub off: &'static str,
    pub on: fn(&str) -> String,
}

pub struct SessionRemoteStates {
    pub connecting: &'static str,
    pub connected: &'static str,
    pub failed: &'static str,
}

impl SessionRemoteStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "connecting" => Some(self.connecting),
            "connected" => Some(self.connected),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct SessionServers {
    pub title: &'static str,
    pub list_label: &'static str,
    pub label: fn(f64) -> String,
    pub open: &'static str,
    pub open_title: fn(f64) -> String,
    pub outside: fn(f64) -> String,
    pub stop: &'static str,
    pub stop_title: fn(&str, f64) -> String,
}

pub struct SessionBackground {
    pub shells: fn(f64) -> String,
    pub monitors: fn(f64) -> String,
    pub tasks: fn(f64) -> String,
    pub title: &'static str,
    pub list_label: &'static str,
    pub kinds: SessionBackgroundKinds,
    pub stop: &'static str,
    pub stop_title: fn(&str) -> String,
}

pub struct SessionBackgroundKinds {
    pub shell: &'static str,
    pub monitor: &'static str,
    pub other: &'static str,
}

impl SessionBackgroundKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "shell" => Some(self.shell),
            "monitor" => Some(self.monitor),
            "other" => Some(self.other),
            _ => None,
        }
    }
}

pub struct SessionMessage {
    pub element: &'static str,
    pub more: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub quote: &'static str,
    pub quoted: &'static str,
    pub unquote: &'static str,
    pub message_of: fn(&str) -> String,
    pub quoted_from: fn(&str) -> String,
    pub send_to: &'static str,
    pub send_to_short: &'static str,
    pub new_session: &'static str,
    pub fork: &'static str,
    pub forked_from: fn(&str) -> String,
    pub open: &'static str,
    pub retry: &'static str,
    pub retry_with: fn(&str) -> String,
    pub versions: &'static str,
    pub version: fn(f64, f64) -> String,
    pub previous: &'static str,
    pub next: &'static str,
    pub selection: &'static str,
    pub rewind: SessionMessageRewind,
}

pub struct SessionMessageRewind {
    pub before: &'static str,
    pub after: &'static str,
    pub title_own: &'static str,
    pub title: &'static str,
    pub retold: fn(&str) -> String,
    pub reading: &'static str,
    pub what: fn(f64, bool) -> String,
    pub both: &'static str,
    pub talk_only: &'static str,
    pub files_stay: &'static str,
    pub no_change: &'static str,
    pub files_back: fn(&[String], f64) -> String,
    pub done: fn(f64, Option<f64>) -> String,
    pub undo: &'static str,
}

pub struct SessionFeed {
    pub diff: SessionFeedDiff,
    pub action: SessionFeedAction,
    pub subagent: &'static str,
    pub permission_status: SessionFeedPermissionStatus,
    pub question_status: SessionFeedQuestionStatus,
    pub subagent_status: SessionFeedSubagentStatus,
    pub agents: &'static str,
    pub agents_title: fn(f64, f64) -> String,
    pub agents_list: &'static str,
    pub actions: fn(f64) -> String,
    pub failures: fn(f64) -> String,
    pub verbs: SessionFeedVerbs,
    pub lines: fn(f64) -> String,
    pub results: fn(f64) -> String,
    pub failed: &'static str,
    pub you: &'static str,
    pub image_title: &'static str,
    pub image_alt: &'static str,
    pub question: &'static str,
    pub turn_words: &'static [SessionFeedTurnWords],
    pub working: fn(&str, &str, &str) -> String,
    pub unread: fn(f64) -> String,
    pub earlier: &'static str,
    pub earlier_loading: &'static str,
    pub to_bottom: &'static str,
    pub shell: SessionFeedShell,
    pub image: SessionFeedImage,
    pub files: SessionFeedFiles,
    pub result: SessionFeedResult,
    pub viewer: SessionFeedViewer,
    pub artifact: SessionFeedArtifact,
    pub compacted: fn(bool, f64, f64, bool) -> String,
    pub compacting: SessionFeedCompacting,
    pub cleared: &'static str,
    pub phases: SessionFeedPhases,
    pub turn_done: fn(&str, &str, &str) -> String,
    pub turn_stopped: fn(&str, &str) -> String,
    pub turn_failed: fn(&str, &str) -> String,
    pub tabs: &'static str,
    pub conversation: &'static str,
    pub simulator_live: &'static str,
    pub browser_live: &'static str,
    pub region: &'static str,
    pub loading: &'static str,
    pub empty: &'static str,
    pub mission: &'static str,
    pub report: &'static str,
    pub subagent_message: fn(&str) -> String,
    pub thinking: fn(&str) -> String,
}

pub struct SessionFeedDiff {
    pub update: &'static str,
    pub write: &'static str,
    pub changed: fn(f64, f64) -> String,
    pub wrote: fn(f64) -> String,
    pub more: fn(f64) -> String,
    pub less: &'static str,
    pub cut: &'static str,
    pub failed: &'static str,
}

pub struct SessionFeedAction {
    pub running: &'static str,
    pub read: fn(f64) -> String,
    pub empty: &'static str,
    pub failed: &'static str,
    pub cut: fn(f64) -> String,
}

pub struct SessionFeedPermissionStatus {
    pub pending: &'static str,
    pub allowed: &'static str,
    pub denied: &'static str,
    pub cancelled: &'static str,
}

impl SessionFeedPermissionStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pending" => Some(self.pending),
            "allowed" => Some(self.allowed),
            "denied" => Some(self.denied),
            "cancelled" => Some(self.cancelled),
            _ => None,
        }
    }
}

pub struct SessionFeedQuestionStatus {
    pub pending: &'static str,
    pub allowed: &'static str,
    pub denied: &'static str,
    pub cancelled: &'static str,
}

impl SessionFeedQuestionStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pending" => Some(self.pending),
            "allowed" => Some(self.allowed),
            "denied" => Some(self.denied),
            "cancelled" => Some(self.cancelled),
            _ => None,
        }
    }
}

pub struct SessionFeedSubagentStatus {
    pub working: &'static str,
    pub done: &'static str,
    pub failed: &'static str,
}

impl SessionFeedSubagentStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "done" => Some(self.done),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct SessionFeedVerbs {
    pub read: &'static str,
    pub edit: &'static str,
    pub multi_edit: &'static str,
    pub notebook_edit: &'static str,
    pub write: &'static str,
    pub created: &'static str,
    pub bash: &'static str,
    pub grep: &'static str,
    pub glob: &'static str,
    pub web_fetch: &'static str,
    pub web_search: &'static str,
    pub todo_write: &'static str,
    pub task: &'static str,
    pub agent: &'static str,
    pub skill: &'static str,
}

impl SessionFeedVerbs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "Read" => Some(self.read),
            "Edit" => Some(self.edit),
            "MultiEdit" => Some(self.multi_edit),
            "NotebookEdit" => Some(self.notebook_edit),
            "Write" => Some(self.write),
            "created" => Some(self.created),
            "Bash" => Some(self.bash),
            "Grep" => Some(self.grep),
            "Glob" => Some(self.glob),
            "WebFetch" => Some(self.web_fetch),
            "WebSearch" => Some(self.web_search),
            "TodoWrite" => Some(self.todo_write),
            "Task" => Some(self.task),
            "Agent" => Some(self.agent),
            "Skill" => Some(self.skill),
            _ => None,
        }
    }
}

pub struct SessionFeedTurnWords {
    pub doing: &'static str,
    pub done: &'static str,
}

pub struct SessionFeedShell {
    pub running: &'static str,
    pub stopped: &'static str,
    pub stopped_by_user: &'static str,
    pub stop: &'static str,
    pub exit: fn(f64) -> String,
    pub empty: &'static str,
    pub note: &'static str,
}

pub struct SessionFeedImage {
    pub by: fn(&str) -> String,
    pub expand: &'static str,
    pub download: &'static str,
    pub again: &'static str,
    pub again_text: fn(&str) -> String,
    pub preparing: fn(&str) -> String,
    pub drawing: fn(&str) -> String,
    pub stop: &'static str,
    pub stop_title: &'static str,
    pub details: &'static str,
    pub lost: &'static str,
    pub relay: SessionFeedImageRelay,
    pub failed: SessionFeedImageFailed,
    pub nobody: &'static str,
    pub not_signed_in: &'static str,
    pub stopped: &'static str,
    pub advice: SessionFeedImageAdvice,
    pub retry: &'static str,
    pub retry_text: fn(&str) -> String,
    pub choose: &'static str,
}

pub struct SessionFeedImageRelay {
    pub limit: fn(&str) -> String,
    pub signed_out: fn(&str) -> String,
    pub no_image: fn(&str) -> String,
    pub error: fn(&str) -> String,
}

pub struct SessionFeedImageFailed {
    pub limit: fn(&str) -> String,
    pub signed_out: fn(&str) -> String,
    pub no_image: fn(&str) -> String,
    pub error: fn(&str) -> String,
}

pub struct SessionFeedImageAdvice {
    pub limit: &'static str,
    pub signed_out: fn(&str, &str) -> String,
    pub no_image: &'static str,
    pub error: &'static str,
    pub stopped: &'static str,
}

pub struct SessionFeedFiles {
    pub read: &'static str,
    pub open: &'static str,
    pub play: &'static str,
    pub listen: &'static str,
    pub pause: &'static str,
    pub seek: &'static str,
    pub unplayable: &'static str,
    pub download: &'static str,
    pub missing: &'static str,
}

impl SessionFeedFiles {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "read" => Some(self.read),
            "open" => Some(self.open),
            "play" => Some(self.play),
            "listen" => Some(self.listen),
            "pause" => Some(self.pause),
            "seek" => Some(self.seek),
            "unplayable" => Some(self.unplayable),
            "download" => Some(self.download),
            "missing" => Some(self.missing),
            _ => None,
        }
    }
}

pub struct SessionFeedResult {
    pub checks: &'static str,
    pub replaced: &'static str,
    pub status: SessionFeedResultStatus,
    pub tests: fn(f64, f64) -> String,
    pub fixed: &'static str,
    pub more: fn(f64) -> String,
}

pub struct SessionFeedResultStatus {
    pub passed: &'static str,
    pub failed: &'static str,
    pub stale: &'static str,
    pub unseen: &'static str,
}

impl SessionFeedResultStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "passed" => Some(self.passed),
            "failed" => Some(self.failed),
            "stale" => Some(self.stale),
            "unseen" => Some(self.unseen),
            _ => None,
        }
    }
}

pub struct SessionFeedViewer {
    pub overlay: &'static str,
    pub overlay_slide: fn(&str, &str) -> String,
    pub previous: &'static str,
    pub next: &'static str,
    pub loading: &'static str,
    pub unreadable: &'static str,
    pub no_video: &'static str,
    pub close: &'static str,
    pub original: &'static str,
    pub on_claude: &'static str,
}

pub struct SessionFeedArtifact {
    pub open: fn(&str) -> String,
    pub enlarge: &'static str,
    pub on_claude: &'static str,
}

pub struct SessionFeedCompacting {
    pub auto: &'static str,
    pub manual: &'static str,
}

impl SessionFeedCompacting {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "manual" => Some(self.manual),
            _ => None,
        }
    }
}

pub struct SessionFeedPhases {
    pub thinking: &'static str,
}

impl SessionFeedPhases {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "thinking" => Some(self.thinking),
            _ => None,
        }
    }
}

pub struct SessionSearch {
    pub label: &'static str,
    pub none: &'static str,
    pub position: fn(f64, f64) -> String,
    pub previous: &'static str,
    pub previous_title: &'static str,
    pub next: &'static str,
    pub next_title: &'static str,
    pub close: &'static str,
    pub close_title: &'static str,
}

pub struct SessionMcp {
    pub label: &'static str,
    pub asking: &'static str,
    pub none: &'static str,
    pub empty: &'static str,
    pub servers: fn(f64) -> String,
    pub connected: fn(f64) -> String,
    pub to_fix: fn(f64) -> String,
    pub groups: SessionMcpGroups,
    pub states: SessionMcpStates,
    pub sources: SessionMcpSources,
    pub from_plugin: fn(&str) -> String,
    pub transport: fn(&str) -> String,
    pub tools: fn(f64) -> String,
    pub reconnect: &'static str,
    pub sign_in: &'static str,
    pub check: &'static str,
    pub enable: &'static str,
    pub disable: &'static str,
    pub signing_in: &'static str,
    pub note: fn(&str) -> String,
}

pub struct SessionMcpGroups {
    pub failed: &'static str,
    pub pending: &'static str,
    pub connected: &'static str,
    pub disabled: &'static str,
}

impl SessionMcpGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "failed" => Some(self.failed),
            "pending" => Some(self.pending),
            "connected" => Some(self.connected),
            "disabled" => Some(self.disabled),
            _ => None,
        }
    }
}

pub struct SessionMcpStates {
    pub connected: &'static str,
    pub pending: &'static str,
    pub failed: &'static str,
    pub needs_auth: &'static str,
    pub disabled: &'static str,
}

impl SessionMcpStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "connected" => Some(self.connected),
            "pending" => Some(self.pending),
            "failed" => Some(self.failed),
            "needs-auth" => Some(self.needs_auth),
            "disabled" => Some(self.disabled),
            _ => None,
        }
    }
}

pub struct SessionMcpSources {
    pub user: &'static str,
    pub project: &'static str,
    pub local: &'static str,
    pub plugin: &'static str,
    pub claudeai: &'static str,
    pub other: &'static str,
}

impl SessionMcpSources {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "user" => Some(self.user),
            "project" => Some(self.project),
            "local" => Some(self.local),
            "plugin" => Some(self.plugin),
            "claudeai" => Some(self.claudeai),
            "other" => Some(self.other),
            _ => None,
        }
    }
}

pub struct SessionContext {
    pub label: &'static str,
    pub asking: &'static str,
    pub agent_limit: fn(&str, &str, &str) -> String,
    pub agent_spent: fn(&str) -> String,
    pub summary: fn(&str, &str, &str) -> String,
    pub window_label: fn(&str) -> String,
    pub categories: SessionContextCategories,
    pub auto_compact: fn(&str) -> String,
    pub advice: SessionContextAdvice,
    pub compact_command: &'static str,
    pub hide: &'static str,
    pub level: fn(&str) -> String,
    pub compact: &'static str,
    pub clear: &'static str,
    pub chip: fn(&str) -> String,
    pub deferred: &'static str,
    pub deferred_note: &'static str,
    pub memory: &'static str,
}

pub struct SessionContextCategories {
    pub system_prompt: &'static str,
    pub system_tools: &'static str,
    pub mcp_tools: &'static str,
    pub mcp_server_instructions: &'static str,
    pub mcp_tools_deferred: &'static str,
    pub system_tools_deferred: &'static str,
    pub custom_agents: &'static str,
    pub memory_files: &'static str,
    pub skills: &'static str,
    pub messages: &'static str,
    pub autocompact_buffer: &'static str,
    pub free_space: &'static str,
}

impl SessionContextCategories {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "System prompt" => Some(self.system_prompt),
            "System tools" => Some(self.system_tools),
            "MCP tools" => Some(self.mcp_tools),
            "MCP server instructions" => Some(self.mcp_server_instructions),
            "MCP tools (deferred)" => Some(self.mcp_tools_deferred),
            "System tools (deferred)" => Some(self.system_tools_deferred),
            "Custom agents" => Some(self.custom_agents),
            "Memory files" => Some(self.memory_files),
            "Skills" => Some(self.skills),
            "Messages" => Some(self.messages),
            "Autocompact buffer" => Some(self.autocompact_buffer),
            "Free space" => Some(self.free_space),
            _ => None,
        }
    }
}

pub struct SessionContextAdvice {
    pub calm: &'static str,
    pub rising: &'static str,
    pub high: &'static str,
}

impl SessionContextAdvice {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "calm" => Some(self.calm),
            "rising" => Some(self.rising),
            "high" => Some(self.high),
            _ => None,
        }
    }
}

pub struct SessionCache {
    pub left: fn(&str) -> String,
    pub expired: &'static str,
    pub next: &'static str,
    pub later: &'static str,
    pub assumed: &'static str,
    pub assumed_title: &'static str,
    pub details: &'static str,
    pub facts: SessionCacheFacts,
    pub tokens: fn(&str) -> String,
    pub causes: SessionCacheCauses,
    pub dot_live: fn(&str) -> String,
    pub dot_expired: fn(&str) -> String,
    pub expiring: fn(&str, &str, &str) -> String,
    pub expired_alert: fn(&str, &str) -> String,
    pub rebuilt: fn(&str, &str, &str) -> String,
}

pub struct SessionCacheFacts {
    pub hit: &'static str,
    pub size: &'static str,
    pub before: &'static str,
    pub after: &'static str,
}

impl SessionCacheFacts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "hit" => Some(self.hit),
            "size" => Some(self.size),
            "before" => Some(self.before),
            "after" => Some(self.after),
            _ => None,
        }
    }
}

pub struct SessionCacheCauses {
    pub idle: &'static str,
    pub compact: &'static str,
    pub model: &'static str,
    pub prefix: &'static str,
}

impl SessionCacheCauses {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "idle" => Some(self.idle),
            "compact" => Some(self.compact),
            "model" => Some(self.model),
            "prefix" => Some(self.prefix),
            _ => None,
        }
    }
}

pub struct SessionUsage {
    pub label: &'static str,
    pub asking: &'static str,
    pub plan: fn(&str) -> String,
    pub no_plan: &'static str,
    pub limits: SessionUsageLimits,
    pub session: &'static str,
    pub cost: &'static str,
    pub duration: &'static str,
    pub api_time: &'static str,
    pub lines: &'static str,
    pub cost_note: &'static str,
    pub week: &'static str,
    pub week_counts: fn(f64, f64) -> String,
    pub skills: &'static str,
    pub agents: &'static str,
    pub mcp_servers: &'static str,
    pub week_note: &'static str,
}

pub struct SessionUsageLimits {
    pub session: &'static str,
    pub weekly: &'static str,
    pub weekly_model: fn(&str) -> String,
    pub other: &'static str,
}

pub struct SessionTerminal {
    pub label: &'static str,
    pub tabs: &'static str,
    pub new_tab: &'static str,
    pub search: &'static str,
    pub search_title: fn(&str) -> String,
    pub close: fn(&str) -> String,
    pub hide: &'static str,
    pub resize: &'static str,
    pub ended: fn(f64) -> String,
    pub ended_title: &'static str,
    pub opening: &'static str,
}

pub struct SessionPanel {
    pub back: &'static str,
    pub refresh: &'static str,
    pub ask_again: &'static str,
}

impl SessionPanel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "back" => Some(self.back),
            "refresh" => Some(self.refresh),
            "askAgain" => Some(self.ask_again),
            _ => None,
        }
    }
}

pub struct SessionPages {
    pub label: &'static str,
    pub pick: &'static str,
    pub paste: &'static str,
    pub paste_placeholder: &'static str,
    pub forget: &'static str,
    pub reload: &'static str,
    pub on_claude: &'static str,
    pub account: &'static str,
    pub signed_out: fn(&str) -> String,
    pub other_account: fn(&str, &str) -> String,
    pub sign_out: &'static str,
    pub denied: &'static str,
    pub empty_title: &'static str,
    pub empty: &'static str,
    pub no_copy: &'static str,
    pub copy_only: &'static str,
}

pub struct SessionSimulator {
    pub label: &'static str,
    pub view: &'static str,
    pub watched: &'static str,
    pub pip_label: fn(&str) -> String,
    pub none_here: &'static str,
    pub none_title: &'static str,
    pub none_text: &'static str,
    pub start: fn(&str) -> String,
    pub choose: &'static str,
    pub choose_other: &'static str,
    pub back: &'static str,
    pub search: &'static str,
    pub looking: &'static str,
    pub no_devices: &'static str,
    pub no_devices_text: &'static str,
    pub no_emulators_text: &'static str,
    pub platforms: SessionSimulatorPlatforms,
    pub broken: &'static str,
    pub broken_hint: &'static str,
    pub go_back: &'static str,
    pub android: SessionSimulatorAndroid,
    pub no_match: &'static str,
    pub no_match_text: fn(&str) -> String,
    pub on: &'static str,
    pub outside: &'static str,
    pub taken_by: fn(&str) -> String,
    pub here: &'static str,
    pub last: &'static str,
    pub copy: &'static str,
    pub starts_title: fn(&str) -> String,
    pub starts_text: &'static str,
    pub steps: SessionSimulatorSteps,
    pub seconds: fn(f64) -> String,
    pub cancel: &'static str,
    pub failed_title: SessionSimulatorFailedTitle,
    pub failed_text: SessionSimulatorFailedText,
    pub retry: &'static str,
    pub no_xcode_title: &'static str,
    pub no_xcode_text: &'static str,
    pub app_store: &'static str,
    pub check: &'static str,
    pub not_mac_title: &'static str,
    pub not_mac_text: &'static str,
    pub intel_title: &'static str,
    pub intel_text: &'static str,
    pub open_browser: &'static str,
    pub home: &'static str,
    pub rotate: &'static str,
    pub quality: SessionSimulatorQuality,
    pub capture: &'static str,
    pub capture_name: &'static str,
    pub capture_failed: &'static str,
    pub pip: &'static str,
    pub keyboard: &'static str,
    pub off: &'static str,
    pub elsewhere_title: SessionSimulatorElsewhereTitle,
    pub elsewhere_text: SessionSimulatorElsewhereText,
    pub show_window: &'static str,
    pub put_back: &'static str,
    pub release: &'static str,
    pub app: SessionSimulatorApp,
    pub settings: SessionSimulatorSettings,
    pub pointed_nothing: &'static str,
    pub elements: SessionSimulatorElements,
    pub film: SessionSimulatorFilm,
    pub several: SessionSimulatorSeveral,
    pub acts: SessionSimulatorActs,
}

pub struct SessionSimulatorPlatforms {
    pub label: &'static str,
    pub all: &'static str,
    pub ios: &'static str,
    pub android: &'static str,
}

impl SessionSimulatorPlatforms {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "label" => Some(self.label),
            "all" => Some(self.all),
            "ios" => Some(self.ios),
            "android" => Some(self.android),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAndroid {
    pub starts_text: &'static str,
    pub boot: &'static str,
    pub no_sdk: SessionSimulatorAndroidNoSdk,
    pub no_emulator: SessionSimulatorAndroidNoEmulator,
    pub site: &'static str,
    pub failed_text: SessionSimulatorAndroidFailedText,
}

pub struct SessionSimulatorAndroidNoSdk {
    pub title: &'static str,
    pub text: &'static str,
}

impl SessionSimulatorAndroidNoSdk {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAndroidNoEmulator {
    pub title: &'static str,
    pub text: &'static str,
}

impl SessionSimulatorAndroidNoEmulator {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAndroidFailedText {
    pub timeout: &'static str,
    pub boot: &'static str,
    pub picture: &'static str,
    pub off: &'static str,
}

impl SessionSimulatorAndroidFailedText {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "timeout" => Some(self.timeout),
            "boot" => Some(self.boot),
            "picture" => Some(self.picture),
            "off" => Some(self.off),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSteps {
    pub boot: &'static str,
    pub picture: &'static str,
}

impl SessionSimulatorSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "boot" => Some(self.boot),
            "picture" => Some(self.picture),
            _ => None,
        }
    }
}

pub struct SessionSimulatorFailedTitle {
    pub timeout: fn(&str) -> String,
    pub boot: fn(&str) -> String,
    pub picture: fn(&str) -> String,
    pub off: fn(&str) -> String,
}

pub struct SessionSimulatorFailedText {
    pub timeout: &'static str,
    pub boot: &'static str,
    pub picture: &'static str,
    pub off: &'static str,
}

impl SessionSimulatorFailedText {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "timeout" => Some(self.timeout),
            "boot" => Some(self.boot),
            "picture" => Some(self.picture),
            "off" => Some(self.off),
            _ => None,
        }
    }
}

pub struct SessionSimulatorQuality {
    pub title: &'static str,
    pub names: SessionSimulatorQualityNames,
    pub hints: SessionSimulatorQualityHints,
    pub late: &'static str,
}

pub struct SessionSimulatorQualityNames {
    pub auto: &'static str,
    pub sharp: &'static str,
    pub light: &'static str,
}

impl SessionSimulatorQualityNames {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "sharp" => Some(self.sharp),
            "light" => Some(self.light),
            _ => None,
        }
    }
}

pub struct SessionSimulatorQualityHints {
    pub auto: &'static str,
    pub sharp: &'static str,
    pub light: &'static str,
}

impl SessionSimulatorQualityHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "sharp" => Some(self.sharp),
            "light" => Some(self.light),
            _ => None,
        }
    }
}

pub struct SessionSimulatorElsewhereTitle {
    pub floating: &'static str,
    pub out: &'static str,
}

impl SessionSimulatorElsewhereTitle {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "floating" => Some(self.floating),
            "out" => Some(self.out),
            _ => None,
        }
    }
}

pub struct SessionSimulatorElsewhereText {
    pub floating: &'static str,
    pub out: &'static str,
}

impl SessionSimulatorElsewhereText {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "floating" => Some(self.floating),
            "out" => Some(self.out),
            _ => None,
        }
    }
}

pub struct SessionSimulatorApp {
    pub hints: SessionSimulatorAppHints,
    pub ready: fn(&str) -> String,
    pub ready_text: fn(&str) -> String,
    pub untrusted: &'static str,
    pub launch: &'static str,
    pub launch_short: &'static str,
    pub again: &'static str,
    pub reload: &'static str,
    pub stop: &'static str,
    pub stop_app: &'static str,
    pub options: &'static str,
    pub phases: SessionSimulatorAppPhases,
    pub may_run: &'static str,
    pub only_from_here: &'static str,
    pub steps: SessionSimulatorAppSteps,
    pub compiling: fn(&str) -> String,
    pub short_steps: SessionSimulatorAppShortSteps,
    pub progress: &'static str,
    pub about: fn(f64) -> String,
    pub left: fn(&str) -> String,
    pub since: fn(&str) -> String,
    pub step_of: fn(&str, f64, f64) -> String,
    pub usually: fn(&str, &str, bool) -> String,
    pub no_estimate: fn(&str) -> String,
    pub built: fn(f64, bool) -> String,
    pub elapsed: fn(f64) -> String,
    pub after: fn(&str) -> String,
    pub errors: fn(f64) -> String,
    pub failed: &'static str,
    pub to_launch: &'static str,
    pub version: &'static str,
    pub kinds: SessionSimulatorAppKinds,
    pub debug: &'static str,
    pub debug_xcode: &'static str,
    pub release: &'static str,
    pub relaunch: &'static str,
    pub relaunch_hint: &'static str,
    pub their_metro: &'static str,
    pub failed_title: SessionSimulatorAppFailedTitle,
    pub modules_text: &'static str,
    pub crashed_title: &'static str,
    pub crashed_text: &'static str,
    pub output: &'static str,
    pub hide_output: &'static str,
    pub fix: &'static str,
    pub open_file: &'static str,
    pub unsaved_first: &'static str,
    pub show_errors: &'static str,
    pub hide_errors: &'static str,
    pub ask_failed: fn(&str, &str, &str) -> String,
    pub ask_crashed: fn(&str, &str) -> String,
    pub ask_log: fn(&str, &str) -> String,
    pub log: &'static str,
    pub open_log: &'static str,
    pub close_log: &'static str,
    pub log_filters: SessionSimulatorAppLogFilters,
    pub log_levels: SessionSimulatorAppLogLevels,
    pub search_log: &'static str,
    pub freeze: &'static str,
    pub follow: &'static str,
    pub clear_log: &'static str,
    pub empty_log: &'static str,
    pub empty_log_text: &'static str,
    pub no_log_match: &'static str,
    pub no_log_match_text: &'static str,
    pub since_launch: fn(f64) -> String,
    pub ask_session: &'static str,
    pub apps: &'static str,
    pub back_to_screen: &'static str,
    pub yours: &'static str,
    pub ios: &'static str,
    pub none_yours: &'static str,
    pub opened: &'static str,
    pub open: &'static str,
    pub open_named: fn(&str) -> String,
    pub close: &'static str,
    pub close_named: fn(&str) -> String,
    pub uninstall: fn(&str) -> String,
    pub install: &'static str,
    pub install_hint: &'static str,
    pub install_hint_android: &'static str,
    pub drop_title: fn(&str) -> String,
    pub drop_text: &'static str,
    pub drop_text_android: &'static str,
    pub installing: fn(&str) -> String,
    pub not_app: &'static str,
    pub not_apk: &'static str,
    pub drop_failed: &'static str,
}

pub struct SessionSimulatorAppHints {
    pub stop: &'static str,
    pub reload: &'static str,
    pub again: &'static str,
    pub launch: &'static str,
}

impl SessionSimulatorAppHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "stop" => Some(self.stop),
            "reload" => Some(self.reload),
            "again" => Some(self.again),
            "launch" => Some(self.launch),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppPhases {
    pub idle: &'static str,
    pub running: &'static str,
    pub stopped: &'static str,
    pub crashed: &'static str,
}

impl SessionSimulatorAppPhases {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "idle" => Some(self.idle),
            "running" => Some(self.running),
            "stopped" => Some(self.stopped),
            "crashed" => Some(self.crashed),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppSteps {
    pub device: &'static str,
    pub project: &'static str,
    pub pods: &'static str,
    pub metro: &'static str,
    pub compile: &'static str,
    pub install: &'static str,
    pub open: &'static str,
}

impl SessionSimulatorAppSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "device" => Some(self.device),
            "project" => Some(self.project),
            "pods" => Some(self.pods),
            "metro" => Some(self.metro),
            "compile" => Some(self.compile),
            "install" => Some(self.install),
            "open" => Some(self.open),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppShortSteps {
    pub device: &'static str,
    pub project: &'static str,
    pub pods: &'static str,
    pub metro: &'static str,
    pub compile: &'static str,
    pub install: &'static str,
    pub open: &'static str,
}

impl SessionSimulatorAppShortSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "device" => Some(self.device),
            "project" => Some(self.project),
            "pods" => Some(self.pods),
            "metro" => Some(self.metro),
            "compile" => Some(self.compile),
            "install" => Some(self.install),
            "open" => Some(self.open),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppKinds {
    pub expo: &'static str,
    pub react_native: &'static str,
    pub xcode: &'static str,
    pub gradle: &'static str,
}

impl SessionSimulatorAppKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "expo" => Some(self.expo),
            "react-native" => Some(self.react_native),
            "xcode" => Some(self.xcode),
            "gradle" => Some(self.gradle),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppFailedTitle {
    pub build: &'static str,
    pub modules: &'static str,
    pub packages: &'static str,
    pub tool: &'static str,
    pub device: &'static str,
    pub project: &'static str,
    pub pods: &'static str,
    pub metro: &'static str,
    pub compile: &'static str,
    pub install: &'static str,
    pub open: &'static str,
}

impl SessionSimulatorAppFailedTitle {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "build" => Some(self.build),
            "modules" => Some(self.modules),
            "packages" => Some(self.packages),
            "tool" => Some(self.tool),
            "device" => Some(self.device),
            "project" => Some(self.project),
            "pods" => Some(self.pods),
            "metro" => Some(self.metro),
            "compile" => Some(self.compile),
            "install" => Some(self.install),
            "open" => Some(self.open),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppLogFilters {
    pub all: &'static str,
    pub warn: &'static str,
    pub error: &'static str,
}

impl SessionSimulatorAppLogFilters {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "warn" => Some(self.warn),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct SessionSimulatorAppLogLevels {
    pub info: &'static str,
    pub warn: &'static str,
    pub error: &'static str,
}

impl SessionSimulatorAppLogLevels {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "info" => Some(self.info),
            "warn" => Some(self.warn),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettings {
    pub title: fn(&str) -> String,
    pub open: &'static str,
    pub back: &'static str,
    pub display: &'static str,
    pub simulate: &'static str,
    pub data: &'static str,
    pub appearance: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
    pub text_size: &'static str,
    pub sizes: &'static [&'static str],
    pub contrast: &'static str,
    pub place: &'static str,
    pub place_hint: &'static str,
    pub place_hint_plain: &'static str,
    pub no_place: &'static str,
    pub cities: SessionSimulatorSettingsCities,
    pub routes: SessionSimulatorSettingsRoutes,
    pub point: &'static str,
    pub point_hint: &'static str,
    pub point_wrong: &'static str,
    pub go: &'static str,
    pub notification: &'static str,
    pub sent_to: fn(&str) -> String,
    pub no_app: &'static str,
    pub compose: &'static str,
    pub notify_title: fn(&str) -> String,
    pub close: &'static str,
    pub subject: &'static str,
    pub body: &'static str,
    pub send: &'static str,
    pub json: &'static str,
    pub plain: &'static str,
    pub payload: &'static str,
    pub payload_wrong: &'static str,
    pub link: &'static str,
    pub link_hint: &'static str,
    pub open_link: &'static str,
    pub link_wrong: &'static str,
    pub media: &'static str,
    pub media_hint: &'static str,
    pub add: &'static str,
    pub adding: &'static str,
    pub media_failed: &'static str,
    pub permissions: fn(&str) -> String,
    pub permissions_summary: fn(f64, f64) -> String,
    pub set: &'static str,
    pub back_to_settings: &'static str,
    pub permissions_note: &'static str,
    pub permissions_note_android: &'static str,
    pub asks_none: &'static str,
    pub names: SessionSimulatorSettingsNames,
    pub answers: SessionSimulatorSettingsAnswers,
    pub ask_all: &'static str,
    pub erase: &'static str,
    pub erase_hint: &'static str,
    pub erase_elsewhere: &'static str,
    pub erase_button: &'static str,
    pub erase_question: &'static str,
    pub confirm_erase: &'static str,
    pub reading: &'static str,
    pub unavailable: &'static str,
    pub too_many: fn(f64, f64) -> String,
    pub erasing: fn(&str) -> String,
    pub erasing_text: &'static str,
    pub more: &'static str,
    pub fold: &'static str,
    pub folds: SessionSimulatorSettingsFolds,
    pub buttons: SessionSimulatorSettingsButtons,
    pub pinch: &'static str,
    pub drag: &'static str,
}

pub struct SessionSimulatorSettingsCities {
    pub paris: &'static str,
    pub london: &'static str,
    pub new_york: &'static str,
    pub san_francisco: &'static str,
    pub tokyo: &'static str,
}

impl SessionSimulatorSettingsCities {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "paris" => Some(self.paris),
            "london" => Some(self.london),
            "newYork" => Some(self.new_york),
            "sanFrancisco" => Some(self.san_francisco),
            "tokyo" => Some(self.tokyo),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettingsRoutes {
    pub city_run: &'static str,
    pub city_bicycle_ride: &'static str,
    pub freeway_drive: &'static str,
}

impl SessionSimulatorSettingsRoutes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "City Run" => Some(self.city_run),
            "City Bicycle Ride" => Some(self.city_bicycle_ride),
            "Freeway Drive" => Some(self.freeway_drive),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettingsNames {
    pub camera: &'static str,
    pub notifications: &'static str,
    pub photos: &'static str,
    pub location: &'static str,
    pub contacts: &'static str,
    pub calendar: &'static str,
    pub reminders: &'static str,
    pub microphone: &'static str,
    pub motion: &'static str,
    pub media_library: &'static str,
}

impl SessionSimulatorSettingsNames {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "camera" => Some(self.camera),
            "notifications" => Some(self.notifications),
            "photos" => Some(self.photos),
            "location" => Some(self.location),
            "contacts" => Some(self.contacts),
            "calendar" => Some(self.calendar),
            "reminders" => Some(self.reminders),
            "microphone" => Some(self.microphone),
            "motion" => Some(self.motion),
            "media-library" => Some(self.media_library),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettingsAnswers {
    pub ask: &'static str,
    pub granted: &'static str,
    pub denied: &'static str,
}

impl SessionSimulatorSettingsAnswers {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "ask" => Some(self.ask),
            "granted" => Some(self.granted),
            "denied" => Some(self.denied),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettingsFolds {
    pub closed: &'static str,
    pub book: &'static str,
    pub open: &'static str,
}

impl SessionSimulatorSettingsFolds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "closed" => Some(self.closed),
            "book" => Some(self.book),
            "open" => Some(self.open),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSettingsButtons {
    pub lock: &'static str,
    pub app_switcher: &'static str,
    pub volume_up: &'static str,
    pub volume_down: &'static str,
}

impl SessionSimulatorSettingsButtons {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "lock" => Some(self.lock),
            "appSwitcher" => Some(self.app_switcher),
            "volumeUp" => Some(self.volume_up),
            "volumeDown" => Some(self.volume_down),
            _ => None,
        }
    }
}

pub struct SessionSimulatorElements {
    pub hide: &'static str,
    pub title: &'static str,
    pub reading: &'static str,
    pub none: &'static str,
    pub none_text: &'static str,
    pub unnamed: &'static str,
    pub roles: SessionSimulatorElementsRoles,
    pub warning: fn(f64, &str) -> String,
    pub ask: fn(&str, &str, &str) -> String,
    pub place: fn(&str, f64, f64) -> String,
    pub ask_session: &'static str,
}

pub struct SessionSimulatorElementsRoles {
    pub button: &'static str,
    pub image: &'static str,
    pub link: &'static str,
    pub cell: &'static str,
    pub static_text: &'static str,
    pub heading: &'static str,
    pub text_field: &'static str,
    pub secure_text_field: &'static str,
    pub text_area: &'static str,
    pub search_field: &'static str,
    pub switch: &'static str,
    pub check_box: &'static str,
    pub slider: &'static str,
    pub tab: &'static str,
    pub pop_up_button: &'static str,
    pub radio_button: &'static str,
}

impl SessionSimulatorElementsRoles {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "Button" => Some(self.button),
            "Image" => Some(self.image),
            "Link" => Some(self.link),
            "Cell" => Some(self.cell),
            "StaticText" => Some(self.static_text),
            "Heading" => Some(self.heading),
            "TextField" => Some(self.text_field),
            "SecureTextField" => Some(self.secure_text_field),
            "TextArea" => Some(self.text_area),
            "SearchField" => Some(self.search_field),
            "Switch" => Some(self.switch),
            "CheckBox" => Some(self.check_box),
            "Slider" => Some(self.slider),
            "Tab" => Some(self.tab),
            "PopUpButton" => Some(self.pop_up_button),
            "RadioButton" => Some(self.radio_button),
            _ => None,
        }
    }
}

pub struct SessionSimulatorFilm {
    pub start: &'static str,
    pub stop: &'static str,
    pub stop_short: &'static str,
    pub phases: SessionSimulatorFilmPhases,
    pub filming: &'static str,
    pub title: &'static str,
    pub play: &'static str,
    pub close: &'static str,
    pub name: &'static str,
    pub attach: &'static str,
    pub save: &'static str,
    pub drop: &'static str,
    pub failed: &'static str,
}

pub struct SessionSimulatorFilmPhases {
    pub starting: &'static str,
    pub ending: &'static str,
}

impl SessionSimulatorFilmPhases {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "starting" => Some(self.starting),
            "ending" => Some(self.ending),
            _ => None,
        }
    }
}

pub struct SessionSimulatorSeveral {
    pub count: fn(f64) -> String,
    pub add: &'static str,
    pub add_short: &'static str,
    pub memory: fn(f64) -> String,
    pub gestures: &'static str,
    pub apart: &'static str,
    pub together: &'static str,
    pub remove: fn(&str) -> String,
    pub off: fn(f64) -> String,
    pub app: SessionSimulatorSeveralApp,
    pub none: &'static str,
}

pub struct SessionSimulatorSeveralApp {
    pub installing: &'static str,
    pub running: &'static str,
    pub stopped: &'static str,
    pub crashed: &'static str,
    pub failed: &'static str,
}

impl SessionSimulatorSeveralApp {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "installing" => Some(self.installing),
            "running" => Some(self.running),
            "stopped" => Some(self.stopped),
            "crashed" => Some(self.crashed),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct SessionSimulatorActs {
    pub touch: &'static str,
    pub swipe: &'static str,
    pub r#type: &'static str,
    pub home: &'static str,
    pub back: &'static str,
    pub rotate: &'static str,
    pub fold: &'static str,
    pub screenshot: &'static str,
    pub elements: &'static str,
    pub wait: &'static str,
}

impl SessionSimulatorActs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "touch" => Some(self.touch),
            "swipe" => Some(self.swipe),
            "type" => Some(self.r#type),
            "home" => Some(self.home),
            "back" => Some(self.back),
            "rotate" => Some(self.rotate),
            "fold" => Some(self.fold),
            "screenshot" => Some(self.screenshot),
            "elements" => Some(self.elements),
            "wait" => Some(self.wait),
            _ => None,
        }
    }
}

pub struct SessionBrowser {
    pub point: &'static str,
    pub pointed_nothing: &'static str,
    pub element_picture: &'static str,
    pub label: &'static str,
    pub address: &'static str,
    pub address_placeholder: &'static str,
    pub back: &'static str,
    pub forward: &'static str,
    pub reload: &'static str,
    pub close: &'static str,
    pub tabs: &'static str,
    pub close_tab: fn(&str) -> String,
    pub untitled: &'static str,
    pub view: &'static str,
    pub starting: &'static str,
    pub more: &'static str,
    pub blank_title: &'static str,
    pub blank_text: &'static str,
    pub closed: &'static str,
    pub reopen: &'static str,
    pub reset_zoom: &'static str,
    pub paste: &'static str,
    pub missing: &'static str,
    pub needs_node: &'static str,
    pub needs_node_on: fn(&str) -> String,
    pub actions: SessionBrowserActions,
    pub acting: &'static str,
    pub lanes: &'static str,
    pub pip_lanes: &'static str,
    pub tester: fn(f64) -> String,
    pub own: &'static str,
    pub own_title: &'static str,
    pub shared: &'static str,
    pub shared_title: &'static str,
    pub chrome: &'static str,
    pub chrome_title: &'static str,
    pub chrome_idle: &'static str,
    pub chrome_empty: &'static str,
    pub in_use: &'static str,
    pub uses_chrome: &'static str,
    pub uses_shared: &'static str,
    pub use_here: &'static str,
    pub chrome_no_picture: &'static str,
    pub chrome_caption: &'static str,
    pub chrome_older_picture: fn(&str, &str) -> String,
    pub format: &'static str,
    pub desktop: &'static str,
    pub desktop_title: &'static str,
    pub mobile: &'static str,
    pub mobile_title: &'static str,
    pub pip: &'static str,
    pub pip_label: fn(&str) -> String,
    pub fold: &'static str,
    pub unfold: &'static str,
    pub dock: &'static str,
    pub pip_close: &'static str,
}

pub struct SessionBrowserActions {
    pub click: &'static str,
    pub r#type: &'static str,
    pub fill_form: &'static str,
    pub press_key: &'static str,
    pub hover: &'static str,
    pub select_option: &'static str,
    pub drag: &'static str,
    pub drop: &'static str,
    pub file_upload: &'static str,
    pub navigate: &'static str,
    pub navigate_back: &'static str,
    pub snapshot: &'static str,
    pub find: &'static str,
    pub take_screenshot: &'static str,
    pub wait_for: &'static str,
    pub evaluate: &'static str,
    pub run_code_unsafe: &'static str,
    pub tabs: &'static str,
    pub resize: &'static str,
    pub handle_dialog: &'static str,
    pub console_messages: &'static str,
    pub network_requests: &'static str,
    pub network_request: &'static str,
}

impl SessionBrowserActions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "click" => Some(self.click),
            "type" => Some(self.r#type),
            "fill_form" => Some(self.fill_form),
            "press_key" => Some(self.press_key),
            "hover" => Some(self.hover),
            "select_option" => Some(self.select_option),
            "drag" => Some(self.drag),
            "drop" => Some(self.drop),
            "file_upload" => Some(self.file_upload),
            "navigate" => Some(self.navigate),
            "navigate_back" => Some(self.navigate_back),
            "snapshot" => Some(self.snapshot),
            "find" => Some(self.find),
            "take_screenshot" => Some(self.take_screenshot),
            "wait_for" => Some(self.wait_for),
            "evaluate" => Some(self.evaluate),
            "run_code_unsafe" => Some(self.run_code_unsafe),
            "tabs" => Some(self.tabs),
            "resize" => Some(self.resize),
            "handle_dialog" => Some(self.handle_dialog),
            "console_messages" => Some(self.console_messages),
            "network_requests" => Some(self.network_requests),
            "network_request" => Some(self.network_request),
            _ => None,
        }
    }
}

pub struct SessionExplorer {
    pub label: &'static str,
    pub tree: &'static str,
    pub new_file: &'static str,
    pub new_folder: &'static str,
    pub new_file_in: fn(&str) -> String,
    pub copy_path: &'static str,
    pub rename_it: &'static str,
    pub new_folder_in: fn(&str) -> String,
    pub rename: fn(&str) -> String,
    pub remove: fn(&str) -> String,
    pub remove_question: fn(&str) -> String,
    pub remove_folder_text: &'static str,
    pub remove_text: &'static str,
    pub remove_confirm: &'static str,
    pub cancel: &'static str,
    pub name_field: &'static str,
    pub loading: &'static str,
    pub empty: &'static str,
    pub pick: &'static str,
    pub back_to_tree: &'static str,
    pub show_folder: fn(&str) -> String,
    pub resize: &'static str,
    pub key_save: &'static str,
    pub key_find: &'static str,
    pub save: &'static str,
    pub save_title: fn(&str) -> String,
    pub saving: &'static str,
    pub unsaved: &'static str,
    pub editor: fn(&str) -> String,
    pub binary: &'static str,
    pub too_big: &'static str,
    pub reveal: &'static str,
    pub reveal_windows: &'static str,
    pub show_code: &'static str,
    pub show_preview: &'static str,
    pub missing: &'static str,
    pub not_utf8: &'static str,
    pub not_utf8_title: &'static str,
    pub conflict: &'static str,
    pub keep_mine: &'static str,
    pub take_disk: &'static str,
}

pub struct SessionChanges {
    pub label: &'static str,
    pub status: SessionChangesStatus,
    pub line_counts: fn(f64, f64) -> String,
    pub outside: &'static str,
    pub binary: &'static str,
    pub too_long: &'static str,
    pub cut: &'static str,
    pub computing: &'static str,
    pub nothing_written: &'static str,
    pub all_settled: &'static str,
    pub settled: fn(f64) -> String,
    pub tracked: &'static str,
    pub comments: SessionChangesComments,
}

pub struct SessionChangesStatus {
    pub modified: &'static str,
    pub added: &'static str,
    pub deleted: &'static str,
    pub outside: &'static str,
}

impl SessionChangesStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "modified" => Some(self.modified),
            "added" => Some(self.added),
            "deleted" => Some(self.deleted),
            "outside" => Some(self.outside),
            _ => None,
        }
    }
}

pub struct SessionChangesComments {
    pub intro: fn(f64) -> String,
    pub removed_line: &'static str,
    pub you: &'static str,
    pub line: fn(f64) -> String,
    pub old_line: fn(f64) -> String,
    pub pending: &'static str,
    pub gone: &'static str,
    pub elsewhere: &'static str,
    pub field: &'static str,
    pub placeholder: &'static str,
    pub save: &'static str,
    pub cancel: &'static str,
    pub edit: &'static str,
    pub remove: &'static str,
    pub comment_line: fn(f64) -> String,
    pub comment_old_line: fn(f64) -> String,
    pub count: fn(f64) -> String,
    pub count_in_files: fn(f64, f64) -> String,
    pub together: fn(f64) -> String,
    pub clear_all: &'static str,
    pub send: &'static str,
}

pub struct SessionAside {
    pub label: &'static str,
    pub title: &'static str,
    pub close: &'static str,
    pub withdraw: &'static str,
    pub close_title: &'static str,
    pub reply: &'static str,
    pub reply_label: &'static str,
}

impl SessionAside {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "label" => Some(self.label),
            "title" => Some(self.title),
            "close" => Some(self.close),
            "withdraw" => Some(self.withdraw),
            "closeTitle" => Some(self.close_title),
            "reply" => Some(self.reply),
            "replyLabel" => Some(self.reply_label),
            _ => None,
        }
    }
}

pub struct SessionList {
    pub loading: &'static str,
    pub subagents: fn(f64) -> String,
    pub agents_more: fn(f64) -> String,
    pub agents_less: &'static str,
    pub title: &'static str,
    pub new: &'static str,
    pub new_in: fn(&str) -> String,
    pub automata: &'static str,
    pub options: &'static str,
    pub shown: &'static str,
    pub shows: SessionListShows,
    pub sort_by: &'static str,
    pub sorted_by: fn(&str) -> String,
    pub sort_as_list: fn(&str) -> String,
    pub sorts: SessionListSorts,
    pub section_up: &'static str,
    pub section_down: &'static str,
    pub pinned: &'static str,
    pub answer: &'static str,
    pub read_and_answer: &'static str,
    pub wants_to_run: &'static str,
    pub wants_to_run_this: &'static str,
    pub wants_to_edit: &'static str,
    pub wants_keys: fn(&[String]) -> String,
    pub empty_section: &'static str,
    pub unsorted: &'static str,
    pub new_here: &'static str,
    pub rest_all: &'static str,
    pub rest_all_title: &'static str,
    pub remove_section_title: &'static str,
    pub waiting_below: fn(f64) -> String,
    pub finished_below: fn(f64) -> String,
    pub more_below: fn(f64) -> String,
    pub new_section: &'static str,
    pub section_name: &'static str,
    pub section_title: &'static str,
    pub rename_section: &'static str,
    pub remove_section: &'static str,
    pub held_by_tag: fn(&str) -> String,
    pub show_agents: &'static str,
    pub hide_list: &'static str,
    pub show_list: &'static str,
    pub resize: &'static str,
    pub waiting_count: fn(f64) -> String,
    pub collapse: fn(&str) -> String,
    pub empty: &'static str,
    pub empty_below: &'static str,
}

pub struct SessionListShows {
    pub tags: &'static str,
    pub pulls: &'static str,
    pub time: &'static str,
}

impl SessionListShows {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "tags" => Some(self.tags),
            "pulls" => Some(self.pulls),
            "time" => Some(self.time),
            _ => None,
        }
    }
}

pub struct SessionListSorts {
    pub state: &'static str,
    pub tag: &'static str,
    pub name: &'static str,
    pub created: &'static str,
}

impl SessionListSorts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "state" => Some(self.state),
            "tag" => Some(self.tag),
            "name" => Some(self.name),
            "created" => Some(self.created),
            _ => None,
        }
    }
}

pub struct SessionStatus {
    pub limit_title: fn(&str) -> String,
    pub limit_stopped_one: fn(&str) -> String,
    pub limit_stopped: fn(f64) -> String,
    pub limit_held: fn(f64, Option<&str>) -> String,
    pub limit_go_on: fn(&str) -> String,
    pub limit_wait: fn(&str) -> String,
    pub limit_wait_plain: &'static str,
    pub limit_back_title: fn(&str) -> String,
    pub limit_back_text: fn(&[String], f64, Option<&str>) -> String,
    pub limit_back_yes: fn(&str) -> String,
    pub limit_stay: &'static str,
    pub limit_stay_on: fn(&str) -> String,
    pub limit_key_title: &'static str,
    pub title: &'static str,
    pub resize: &'static str,
    pub waiting: &'static str,
    pub working: &'static str,
    pub finish: &'static str,
    pub ready: &'static str,
    pub automata: &'static str,
    pub starting: &'static str,
    pub compacting: SessionStatusCompacting,
    pub subagents: fn(f64) -> String,
    pub scheduled: fn(f64) -> String,
    pub paused_until: fn(&str) -> String,
    pub fold: &'static str,
    pub unfold: &'static str,
}

pub struct SessionStatusCompacting {
    pub auto: &'static str,
    pub manual: &'static str,
}

impl SessionStatusCompacting {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "manual" => Some(self.manual),
            _ => None,
        }
    }
}

pub struct SessionPending {
    pub dirty: fn(f64) -> String,
    pub unpushed: fn(f64) -> String,
    pub never_pushed: &'static str,
    pub dismiss: &'static str,
    pub title: &'static str,
    pub put_away: &'static str,
    pub later: &'static str,
    pub later_title: &'static str,
    pub put_off: fn(f64) -> String,
    pub more: fn(f64) -> String,
    pub less: &'static str,
}

pub struct SessionPullRequests {
    pub ticket: fn(&str, &str) -> String,
    pub states: SessionPullRequestsStates,
    pub checks: SessionPullRequestsChecks,
    pub mark: fn(f64, &str, &str, f64) -> String,
    pub pill: fn(f64) -> String,
    pub menu: &'static str,
    pub open: fn(f64, &str) -> String,
    pub unwatch: &'static str,
    pub unwatch_label: fn(f64) -> String,
    pub unlink: &'static str,
    pub unlink_label: fn(f64) -> String,
}

pub struct SessionPullRequestsStates {
    pub open: &'static str,
    pub draft: &'static str,
    pub merged: &'static str,
    pub closed: &'static str,
}

impl SessionPullRequestsStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "open" => Some(self.open),
            "draft" => Some(self.draft),
            "merged" => Some(self.merged),
            "closed" => Some(self.closed),
            _ => None,
        }
    }
}

pub struct SessionPullRequestsChecks {
    pub none: &'static str,
    pub pending: &'static str,
    pub success: &'static str,
    pub failure: &'static str,
}

impl SessionPullRequestsChecks {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "none" => Some(self.none),
            "pending" => Some(self.pending),
            "success" => Some(self.success),
            "failure" => Some(self.failure),
            _ => None,
        }
    }
}

pub struct SessionTodo {
    pub allow: fn(Option<&str>, &str) -> String,
    pub switch_browser: fn(&str) -> String,
    pub answer: fn(&str) -> String,
    pub read: fn(&str) -> String,
    pub error: fn(&str) -> String,
}

pub struct SessionStates {
    pub attention: SessionStatesAttention,
    pub starting: &'static str,
    pub compacting: SessionStatesCompacting,
    pub work: &'static str,
    pub paused: &'static str,
    pub wait: &'static str,
    pub failed: &'static str,
    pub closed: &'static str,
    pub done: &'static str,
    pub error: &'static str,
}

pub struct SessionStatesAttention {
    pub permission: &'static str,
    pub question: &'static str,
    pub finished: &'static str,
    pub error: &'static str,
}

impl SessionStatesAttention {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "permission" => Some(self.permission),
            "question" => Some(self.question),
            "finished" => Some(self.finished),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct SessionStatesCompacting {
    pub auto: &'static str,
    pub manual: &'static str,
}

impl SessionStatesCompacting {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "manual" => Some(self.manual),
            _ => None,
        }
    }
}

pub struct SessionModels {
    pub default: &'static str,
}

impl SessionModels {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "default" => Some(self.default),
            _ => None,
        }
    }
}

pub struct SessionModes {
    pub short: SessionModesShort,
    pub long: SessionModesLong,
}

pub struct SessionModesShort {
    pub auto: &'static str,
    pub accept_edits: &'static str,
    pub manual: &'static str,
    pub plan: &'static str,
}

impl SessionModesShort {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "acceptEdits" => Some(self.accept_edits),
            "manual" => Some(self.manual),
            "plan" => Some(self.plan),
            _ => None,
        }
    }
}

pub struct SessionModesLong {
    pub auto: &'static str,
    pub accept_edits: &'static str,
    pub manual: &'static str,
    pub plan: &'static str,
}

impl SessionModesLong {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "acceptEdits" => Some(self.accept_edits),
            "manual" => Some(self.manual),
            "plan" => Some(self.plan),
            _ => None,
        }
    }
}

pub struct Composer {
    pub composer: ComposerComposer,
    pub tune: ComposerTune,
    pub launcher: ComposerLauncher,
    pub folder_menu: ComposerFolderMenu,
    pub folder_picker: ComposerFolderPicker,
    pub person_picker: ComposerPersonPicker,
    pub attachments: ComposerAttachments,
    pub permission: ComposerPermission,
    pub secrets: ComposerSecrets,
    pub question: ComposerQuestion,
    pub trust: ComposerTrust,
}

pub struct ComposerComposer {
    pub dictate: &'static str,
    pub dictate_hint: fn(&str) -> String,
    pub dictate_stop: &'static str,
    pub dictate_send: &'static str,
    pub dictate_cancel: &'static str,
    pub dictating: fn(&str) -> String,
    pub transcribing: &'static str,
    pub transcribing_to_send: &'static str,
    pub dictate_release: &'static str,
    pub cancel_transcription: &'static str,
    pub dictation_empty: &'static str,
    pub dictation_empty_help: &'static str,
    pub dictation_denied: &'static str,
    pub dictation_denied_help: &'static str,
    pub dictation_absent: &'static str,
    pub dictation_absent_help: &'static str,
    pub dictation_failed: &'static str,
    pub dictation_kept: &'static str,
    pub dictation_retry: &'static str,
    pub dictation_cancelled: &'static str,
    pub dictation_recover: &'static str,
    pub model_missing: &'static str,
    pub model_help: fn(f64) -> String,
    pub model_elsewhere: &'static str,
    pub model_install: &'static str,
    pub model_installing: &'static str,
    pub model_progress: fn(f64, f64) -> String,
    pub model_cancel: &'static str,
    pub model_ready: &'static str,
    pub model_failed: &'static str,
    pub model_network: &'static str,
    pub model_disk: fn(f64) -> String,
    pub model_damaged: &'static str,
    pub dictation_hide: &'static str,
    pub placeholder_stopped: &'static str,
    pub placeholder_permission: &'static str,
    pub placeholder_busy: &'static str,
    pub placeholder_queue: fn(&str) -> String,
    pub placeholder: &'static str,
    pub placeholder_short: &'static str,
    pub group_placeholder: &'static str,
    pub group_ended: &'static str,
    pub queue_label: &'static str,
    pub unsent: &'static str,
    pub unconfirmed: &'static str,
    pub queued: fn(f64) -> String,
    pub leave_at_turn_end: fn(f64) -> String,
    pub read_next: fn(f64) -> String,
    pub on_hold: &'static str,
    pub leave_at_resume: fn(f64) -> String,
    pub try_again: &'static str,
    pub signed_out: fn(&str) -> String,
    pub signed_out_there: fn(&str) -> String,
    pub signed_out_elsewhere: &'static str,
    pub go_on_with: fn(&str) -> String,
    pub go_on_with_title: fn(&str) -> String,
    pub agent_skill: fn(&str) -> String,
    pub agent_command: fn(&str) -> String,
    pub at_limit: fn(&str, &str) -> String,
    pub meanwhile: fn(&str, &str, &str) -> String,
    pub is_back: fn(&str) -> String,
    pub back_to: fn(&str) -> String,
    pub back_to_title: fn(&str) -> String,
    pub stay_on: fn(&str) -> String,
    pub pending_switch: fn(&str) -> String,
    pub cancel_switch: &'static str,
    pub cancel_switch_title: &'static str,
    pub try_again_title: &'static str,
    pub send_now_title: &'static str,
    pub send_now: &'static str,
    pub send_along_title: &'static str,
    pub queue_title: fn(&str) -> String,
    pub send: &'static str,
    pub images: fn(f64) -> String,
    pub files: fn(f64) -> String,
    pub edit_label: &'static str,
    pub edit: &'static str,
    pub remove_label: &'static str,
    pub remove: &'static str,
    pub field_label: fn(&str) -> String,
    pub commands: &'static str,
    pub ask_aside: &'static str,
    pub resume_and_send: &'static str,
    pub queue: &'static str,
    pub placeholder_shell: &'static str,
    pub run: &'static str,
    pub copied: &'static str,
    pub claude_only: &'static str,
    pub nothing_to_copy: &'static str,
    pub you: &'static str,
    pub resting: &'static str,
    pub pipeline: fn(&str) -> String,
}

pub struct ComposerTune {
    pub runs_on: &'static str,
    pub title: &'static str,
    pub provider: &'static str,
    pub provider_untrusted: &'static str,
    pub provider_signed_out: fn(&str) -> String,
    pub provider_switch: &'static str,
    pub agent_default: &'static str,
    pub usual_agent: fn(&str) -> String,
    pub agent_model_next: &'static str,
    pub model: &'static str,
    pub effort: &'static str,
    pub permissions: &'static str,
    pub default_effort: &'static str,
    pub efforts: ComposerTuneEfforts,
    pub ultracode: &'static str,
    pub fast: &'static str,
    pub fast_blocked: ComposerTuneFastBlocked,
    pub sheet_new: &'static str,
    pub account: &'static str,
    pub find_account: &'static str,
    pub no_account: &'static str,
    pub back: &'static str,
    pub model_hints: ComposerTuneModelHints,
    pub effort_steps: ComposerTuneEffortSteps,
    pub modes: ComposerTuneModes,
}

pub struct ComposerTuneEfforts {
    pub low: &'static str,
    pub medium: &'static str,
    pub high: &'static str,
    pub xhigh: &'static str,
    pub max: &'static str,
}

impl ComposerTuneEfforts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "low" => Some(self.low),
            "medium" => Some(self.medium),
            "high" => Some(self.high),
            "xhigh" => Some(self.xhigh),
            "max" => Some(self.max),
            _ => None,
        }
    }
}

pub struct ComposerTuneFastBlocked {
    pub cooldown: &'static str,
    pub extra_usage_disabled: &'static str,
    pub free: &'static str,
    pub preference: &'static str,
    pub model_not_allowed: &'static str,
    pub not_first_party: &'static str,
    pub disabled_by_env: &'static str,
    pub network_error: &'static str,
    pub pending: &'static str,
    pub unknown: &'static str,
}

impl ComposerTuneFastBlocked {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "cooldown" => Some(self.cooldown),
            "extra_usage_disabled" => Some(self.extra_usage_disabled),
            "free" => Some(self.free),
            "preference" => Some(self.preference),
            "model_not_allowed" => Some(self.model_not_allowed),
            "not_first_party" => Some(self.not_first_party),
            "disabled_by_env" => Some(self.disabled_by_env),
            "network_error" => Some(self.network_error),
            "pending" => Some(self.pending),
            "unknown" => Some(self.unknown),
            _ => None,
        }
    }
}

pub struct ComposerTuneModelHints {
    pub fable: &'static str,
    pub opus: &'static str,
    pub sonnet: &'static str,
    pub haiku: &'static str,
}

impl ComposerTuneModelHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "fable" => Some(self.fable),
            "opus" => Some(self.opus),
            "sonnet" => Some(self.sonnet),
            "haiku" => Some(self.haiku),
            _ => None,
        }
    }
}

pub struct ComposerTuneEffortSteps {
    pub low: &'static str,
    pub medium: &'static str,
    pub high: &'static str,
    pub xhigh: &'static str,
    pub max: &'static str,
}

impl ComposerTuneEffortSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "low" => Some(self.low),
            "medium" => Some(self.medium),
            "high" => Some(self.high),
            "xhigh" => Some(self.xhigh),
            "max" => Some(self.max),
            _ => None,
        }
    }
}

pub struct ComposerTuneModes {
    pub auto: &'static str,
    pub accept_edits: &'static str,
    pub manual: &'static str,
    pub plan: &'static str,
}

impl ComposerTuneModes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "acceptEdits" => Some(self.accept_edits),
            "manual" => Some(self.manual),
            "plan" => Some(self.plan),
            _ => None,
        }
    }
}

pub struct ComposerLauncher {
    pub in_section: fn(&str) -> String,
    pub leave_section: &'static str,
    pub on_ticket: fn(&str) -> String,
    pub leave_ticket: &'static str,
    pub label: &'static str,
    pub close: &'static str,
    pub folder_on: fn(&str, &str) -> String,
    pub replaces: fn(&str) -> String,
    pub conversation: &'static str,
    pub new_conversation: &'static str,
    pub resume: &'static str,
    pub title: &'static str,
    pub new_request: &'static str,
    pub start_now: fn(&str) -> String,
    pub command_key: &'static str,
    pub searching: fn(&str) -> String,
    pub resume_on_agent: fn(&str) -> String,
    pub no_conversation: fn(&str) -> String,
    pub resume_where: &'static str,
    pub resume_folder: &'static str,
    pub resume_everywhere: &'static str,
    pub all_folders: &'static str,
    pub archived: &'static str,
    pub archived_title: &'static str,
    pub search_conversations: &'static str,
    pub searching_words: fn(&str) -> String,
    pub no_match: fn(&str, &str) -> String,
    pub conversations_of: fn(&str) -> String,
    pub field_label: &'static str,
    pub placeholder_resume: &'static str,
    pub placeholder_pick_first: &'static str,
    pub placeholder: &'static str,
    pub model: &'static str,
    pub permissions: &'static str,
    pub start: &'static str,
    pub claude_from_here: fn(&str) -> String,
    pub start_now_short: &'static str,
    pub mention_short: &'static str,
    pub see_others: fn(f64) -> String,
    pub search_messages: &'static str,
    pub start_pipeline: &'static str,
    pub pipeline_folder: &'static str,
    pub pipeline_task: &'static str,
    pub computer: &'static str,
    pub this_computer: &'static str,
    pub machine_option: ComposerLauncherMachineOption,
    pub offline: fn(&str, &str) -> String,
    pub connecting: fn(&str) -> String,
    pub older: fn(&str) -> String,
    pub newer: fn(&str) -> String,
    pub revoked: fn(&str) -> String,
    pub starting_on: fn(&str) -> String,
    pub starting_away: fn(&str) -> String,
    pub may_not_have_started: fn(&str) -> String,
}

pub struct ComposerLauncherMachineOption {
    pub offline: &'static str,
    pub connecting: &'static str,
    pub older: &'static str,
    pub newer: &'static str,
    pub revoked: &'static str,
}

impl ComposerLauncherMachineOption {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "offline" => Some(self.offline),
            "connecting" => Some(self.connecting),
            "older" => Some(self.older),
            "newer" => Some(self.newer),
            "revoked" => Some(self.revoked),
            _ => None,
        }
    }
}

pub struct ComposerFolderMenu {
    pub search: &'static str,
    pub recent: &'static str,
    pub by_default: &'static str,
    pub quick_hint: fn(&str) -> String,
    pub browse: &'static str,
    pub browse_failed: &'static str,
    pub none: &'static str,
    pub folders: &'static str,
}

pub struct ComposerFolderPicker {
    pub title: &'static str,
    pub label: &'static str,
    pub list: &'static str,
}

impl ComposerFolderPicker {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "list" => Some(self.list),
            _ => None,
        }
    }
}

pub struct ComposerPersonPicker {
    pub trigger_label: fn(&str) -> String,
    pub auto_lower: &'static str,
    pub auto_title: &'static str,
    pub label: &'static str,
    pub auto: &'static str,
    pub auto_hint: &'static str,
    pub search: &'static str,
    pub pipelines: &'static str,
    pub pipelines_hint: &'static str,
    pub agents: &'static str,
    pub agent_count: fn(f64) -> String,
    pub pipeline: fn(&str) -> String,
    pub none: &'static str,
}

pub struct ComposerAttachments {
    pub label: &'static str,
    pub remove_label: fn(&str) -> String,
    pub remove: &'static str,
    pub preparing: &'static str,
    pub attach: &'static str,
    pub add: &'static str,
    pub commands: &'static str,
    pub mention: &'static str,
    pub drop: &'static str,
    pub too_many: fn(f64) -> String,
    pub too_many_files: fn(f64) -> String,
    pub too_big: fn(&str) -> String,
    pub unreadable: fn(&str) -> String,
    pub screenshot_name: &'static str,
    pub not_sent: fn(&str, &str) -> String,
}

pub struct ComposerPermission {
    pub fold: &'static str,
    pub unfold: &'static str,
    pub label: fn(&str) -> String,
    pub switch_browser: &'static str,
    pub keep_signed_in: &'static str,
    pub with_approval: &'static str,
    pub use_mac_apps: &'static str,
    pub connect_tool: &'static str,
    pub more_pending: fn(f64) -> String,
    pub lines_below: fn(f64) -> String,
    pub yes: &'static str,
    pub no: &'static str,
    pub no_because: &'static str,
    pub why: &'static str,
    pub why_cancel: &'static str,
    pub allowed: &'static str,
    pub allowed_none: &'static str,
    pub allowed_note: &'static str,
    pub ask_again: fn(&str) -> String,
    pub always_title: &'static str,
    pub always: &'static str,
    pub always_scope: fn(&[String]) -> String,
}

pub struct ComposerSecrets {
    pub ask_label: &'static str,
    pub name: &'static str,
    pub name_placeholder: &'static str,
    pub value_placeholder: &'static str,
    pub kept_placeholder: &'static str,
    pub value_of: fn(&str) -> String,
    pub peek: &'static str,
    pub peek_at: fn(&str) -> String,
    pub add_row: &'static str,
    pub remove_row: &'static str,
    pub never: &'static str,
    pub asks_count: fn(f64) -> String,
    pub wants_stored: fn(f64) -> String,
    pub again: &'static str,
    pub stored_group: &'static str,
    pub to_paste: &'static str,
    pub replace_group: &'static str,
    pub scopes: ComposerSecretsScopes,
    pub from_account: fn(&str) -> String,
    pub keep_for: fn(&str) -> String,
    pub scopes_hint: fn(&str) -> String,
    pub dont_give: fn(&str) -> String,
    pub give_back: fn(&str) -> String,
    pub always: &'static str,
    pub once: &'static str,
    pub only_names: &'static str,
    pub from_computer: &'static str,
    pub paste_placeholder: &'static str,
    pub lines: fn(f64) -> String,
    pub clear_value: &'static str,
    pub given: &'static str,
    pub inherited: &'static str,
    pub manage: &'static str,
    pub how_to_use: &'static str,
    pub give: &'static str,
    pub refuse: &'static str,
    pub title: fn(&str) -> String,
    pub held: &'static str,
    pub forget: fn(&str) -> String,
    pub forget_all: &'static str,
    pub close: &'static str,
    pub add: &'static str,
}

pub struct ComposerSecretsScopes {
    pub session: &'static str,
    pub project: &'static str,
    pub all: &'static str,
}

impl ComposerSecretsScopes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "session" => Some(self.session),
            "project" => Some(self.project),
            "all" => Some(self.all),
            _ => None,
        }
    }
}

pub struct ComposerQuestion {
    pub form_label: &'static str,
    pub tabs: &'static str,
    pub numbered: fn(f64) -> String,
    pub question: &'static str,
    pub send: &'static str,
    pub summary: &'static str,
    pub unanswered: &'static str,
    pub previous: &'static str,
    pub next: &'static str,
    pub step_of: fn(f64, f64) -> String,
    pub ready: &'static str,
    pub still_missing: fn(f64) -> String,
    pub pick_one: &'static str,
    pub send_answers: &'static str,
    pub answer: &'static str,
    pub several: &'static str,
    pub other: &'static str,
    pub other_placeholder: &'static str,
    pub decline: &'static str,
    pub asks: fn(&str) -> String,
}

pub struct ComposerTrust {
    pub title: &'static str,
    pub on_machine: fn(&str) -> String,
    pub never_trusted: &'static str,
    pub hooks: &'static str,
    pub mcp_servers: &'static str,
    pub settings: &'static str,
    pub without_settings: &'static str,
    pub instructions_read: &'static str,
    pub cancel: &'static str,
    pub trust_folder: &'static str,
    pub start_restricted: &'static str,
    pub agent_untrusted: fn(&str) -> String,
    pub agent_untrusted_phone: fn(&str) -> String,
    pub start_on_claude: &'static str,
}

pub struct Settings {
    pub no_server: &'static str,
    pub close: &'static str,
    pub language: &'static str,
    pub dialog: SettingsDialog,
    pub logs: SettingsLogs,
    pub memory: SettingsMemory,
    pub keys: SettingsKeys,
    pub devices: SettingsDevices,
    pub machines: SettingsMachines,
    pub banner_studio: SettingsBannerStudio,
    pub prefs: SettingsPrefs,
    pub rules: SettingsRules,
    pub folders: SettingsFolders,
    pub habits: SettingsHabits,
}

pub struct SettingsDialog {
    pub title: &'static str,
    pub folders: &'static str,
    pub folders_intro: &'static str,
    pub habits: &'static str,
    pub no_folder: &'static str,
    pub journal_folder: &'static str,
    pub journal_folder_hint: &'static str,
    pub journal_folder_invalid: &'static str,
    pub automata_folder_placeholder: &'static str,
    pub hooks_address_invalid: &'static str,
    pub kept_site_invalid: fn(&str) -> String,
    pub automata_folder_invalid: &'static str,
}

pub struct SettingsLogs {
    pub refresh: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub clear: &'static str,
    pub empty: &'static str,
    pub sources: SettingsLogsSources,
    pub levels: SettingsLogsLevels,
    pub words: &'static str,
}

pub struct SettingsLogsSources {
    pub server: &'static str,
    pub toast: &'static str,
}

impl SettingsLogsSources {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "server" => Some(self.server),
            "toast" => Some(self.toast),
            _ => None,
        }
    }
}

pub struct SettingsLogsLevels {
    pub error: &'static str,
    pub info: &'static str,
}

impl SettingsLogsLevels {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "error" => Some(self.error),
            "info" => Some(self.info),
            _ => None,
        }
    }
}

pub struct SettingsMemory {
    pub title: &'static str,
    pub project: &'static str,
    pub search: &'static str,
    pub none: &'static str,
    pub more: fn(f64) -> String,
    pub by: fn(&str, &str) -> String,
    pub edit: &'static str,
    pub save: &'static str,
    pub remove: &'static str,
    pub remove_ask: &'static str,
    pub empty_title: &'static str,
    pub empty: &'static str,
}

pub struct SettingsKeys {
    pub everywhere: &'static str,
    pub add: &'static str,
    pub columns: SettingsKeysColumns,
    pub trigger: fn(&str) -> String,
    pub r#mod: fn(&str) -> String,
    pub gone: &'static str,
    pub mod_in_trash: &'static str,
    pub unreachable: &'static str,
    pub trigger_unreachable: fn(&[String]) -> String,
    pub mod_unreachable: fn(&[String]) -> String,
    pub projects: fn(f64) -> String,
    pub automata: fn(f64) -> String,
    pub never: &'static str,
    pub unused: &'static str,
    pub unsaved: &'static str,
    pub replace: &'static str,
    pub remove: &'static str,
    pub remove_linked: fn(f64) -> String,
    pub remove_ask: &'static str,
    pub cancel: &'static str,
    pub save: &'static str,
    pub name: &'static str,
    pub value: &'static str,
    pub scope: &'static str,
    pub replace_title: fn(&str) -> String,
    pub empty_title: &'static str,
    pub empty: &'static str,
    pub empty_session: &'static str,
    pub empty_memory: &'static str,
    pub storage: SettingsKeysStorage,
}

pub struct SettingsKeysColumns {
    pub name: &'static str,
    pub scope: &'static str,
    pub used_by: &'static str,
    pub last_used: &'static str,
    pub actions: &'static str,
}

impl SettingsKeysColumns {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "name" => Some(self.name),
            "scope" => Some(self.scope),
            "usedBy" => Some(self.used_by),
            "lastUsed" => Some(self.last_used),
            "actions" => Some(self.actions),
            _ => None,
        }
    }
}

pub struct SettingsKeysStorage {
    pub keychain: &'static str,
    pub windows: &'static str,
    pub linux: &'static str,
    pub memory: &'static str,
}

impl SettingsKeysStorage {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "keychain" => Some(self.keychain),
            "windows" => Some(self.windows),
            "linux" => Some(self.linux),
            "memory" => Some(self.memory),
            _ => None,
        }
    }
}

pub struct SettingsDevices {
    pub yours: &'static str,
    pub link: &'static str,
    pub access: &'static str,
    pub here: SettingsDevicesHere,
    pub ghosts: SettingsDevicesGhosts,
    pub goals: SettingsDevicesGoals,
    pub steps: SettingsDevicesSteps,
    pub tailscale: SettingsDevicesTailscale,
    pub turn_on: &'static str,
    pub turn_off: &'static str,
    pub retry: &'static str,
    pub off: &'static str,
    pub ready: &'static str,
    pub reasons: SettingsDevicesReasons,
    pub fixes: SettingsDevicesFixes,
    pub reason: fn(&str) -> String,
    pub paste: &'static str,
    pub may: &'static str,
    pub full: fn(f64) -> String,
    pub scan: &'static str,
    pub qr_label: &'static str,
    pub show_link: &'static str,
    pub expires_in: fn(&str) -> String,
    pub preparing: &'static str,
    pub ended: &'static str,
    pub new_code: &'static str,
    pub cancel: &'static str,
    pub back: &'static str,
    pub finish: &'static str,
    pub linked: fn(&str) -> String,
    pub asks: fn(&str) -> String,
    pub refuse: &'static str,
    pub allow: &'static str,
    pub connecting: &'static str,
    pub notifications_on: &'static str,
    pub notifications_off: &'static str,
    pub drives_this: &'static str,
    pub seen: fn(&str) -> String,
    pub never: &'static str,
    pub rename: &'static str,
    pub name_label: &'static str,
    pub save: &'static str,
    pub revoke: &'static str,
    pub revoke_ask: fn(&str) -> String,
    pub revoke_text: &'static str,
    pub revoke_all: &'static str,
    pub revoke_all_ask: fn(f64) -> String,
    pub expiry: &'static str,
    pub push_detail: SettingsDevicesPushDetail,
    pub permissions: SettingsDevicesPermissions,
}

pub struct SettingsDevicesHere {
    pub name: &'static str,
    pub states: SettingsDevicesHereStates,
}

pub struct SettingsDevicesHereStates {
    pub ready: &'static str,
    pub waiting: &'static str,
    pub off: &'static str,
}

impl SettingsDevicesHereStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "ready" => Some(self.ready),
            "waiting" => Some(self.waiting),
            "off" => Some(self.off),
            _ => None,
        }
    }
}

pub struct SettingsDevicesGhosts {
    pub phone: SettingsDevicesGhostsPhone,
    pub computer: SettingsDevicesGhostsComputer,
}

pub struct SettingsDevicesGhostsPhone {
    pub title: &'static str,
    pub text: &'static str,
    pub action: &'static str,
}

impl SettingsDevicesGhostsPhone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "action" => Some(self.action),
            _ => None,
        }
    }
}

pub struct SettingsDevicesGhostsComputer {
    pub title: &'static str,
    pub text: &'static str,
    pub action: &'static str,
}

impl SettingsDevicesGhostsComputer {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "action" => Some(self.action),
            _ => None,
        }
    }
}

pub struct SettingsDevicesGoals {
    pub phone: SettingsDevicesGoalsPhone,
    pub drive: SettingsDevicesGoalsDrive,
    pub share: SettingsDevicesGoalsShare,
}

pub struct SettingsDevicesGoalsPhone {
    pub title: &'static str,
    pub text: &'static str,
    pub done: &'static str,
}

impl SettingsDevicesGoalsPhone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "done" => Some(self.done),
            _ => None,
        }
    }
}

pub struct SettingsDevicesGoalsDrive {
    pub title: &'static str,
    pub text: &'static str,
    pub done: &'static str,
}

impl SettingsDevicesGoalsDrive {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "done" => Some(self.done),
            _ => None,
        }
    }
}

pub struct SettingsDevicesGoalsShare {
    pub title: &'static str,
    pub text: &'static str,
    pub done: &'static str,
}

impl SettingsDevicesGoalsShare {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "done" => Some(self.done),
            _ => None,
        }
    }
}

pub struct SettingsDevicesSteps {
    pub access: &'static str,
    pub scan: &'static str,
    pub paste: &'static str,
    pub compare: &'static str,
}

impl SettingsDevicesSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "access" => Some(self.access),
            "scan" => Some(self.scan),
            "paste" => Some(self.paste),
            "compare" => Some(self.compare),
            _ => None,
        }
    }
}

pub struct SettingsDevicesTailscale {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesTailscale {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesReasons {
    pub starting: &'static str,
    pub no_tailscale: &'static str,
    pub signed_out: &'static str,
    pub https_off: &'static str,
    pub taken: &'static str,
    pub failed: &'static str,
}

impl SettingsDevicesReasons {
    /// The text under the key the page reads it with.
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

pub struct SettingsDevicesFixes {
    pub no_tailscale: &'static [&'static str],
    pub signed_out: &'static [&'static str],
    pub https_off: &'static [&'static str],
    pub starting: &'static [&'static str],
    pub taken: &'static [&'static str],
    pub failed: &'static [&'static str],
}

pub struct SettingsDevicesPushDetail {
    pub title: &'static str,
    pub level: &'static str,
    pub hint: &'static str,
    pub options: SettingsDevicesPushDetailOptions,
    pub examples: SettingsDevicesPushDetailExamples,
}

pub struct SettingsDevicesPushDetailOptions {
    pub discreet: &'static str,
    pub name: &'static str,
    pub full: &'static str,
}

impl SettingsDevicesPushDetailOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "discreet" => Some(self.discreet),
            "name" => Some(self.name),
            "full" => Some(self.full),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPushDetailExamples {
    pub discreet: &'static str,
    pub name: &'static str,
    pub full: &'static str,
}

impl SettingsDevicesPushDetailExamples {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "discreet" => Some(self.discreet),
            "name" => Some(self.name),
            "full" => Some(self.full),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissions {
    pub title: &'static str,
    pub notes: SettingsDevicesPermissionsNotes,
    pub files: SettingsDevicesPermissionsFiles,
    pub branches: SettingsDevicesPermissionsBranches,
    pub triggers: SettingsDevicesPermissionsTriggers,
    pub preferences: SettingsDevicesPermissionsPreferences,
    pub full: SettingsDevicesPermissionsFull,
}

pub struct SettingsDevicesPermissionsNotes {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsNotes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissionsFiles {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsFiles {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissionsBranches {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsBranches {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissionsTriggers {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsTriggers {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissionsPreferences {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsPreferences {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsDevicesPermissionsFull {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsDevicesPermissionsFull {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsMachines {
    pub address: &'static str,
    pub steps: SettingsMachinesSteps,
    pub how: &'static str,
    pub no_screen: &'static str,
    pub next: &'static str,
    pub reaching: &'static str,
    pub compare: &'static str,
    pub allow_there: &'static str,
    pub start: &'static str,
    pub stopped: &'static str,
    pub sessions: fn(f64) -> String,
    pub one: fn(&str) -> String,
    pub states: SettingsMachinesStates,
    pub revoked: &'static str,
    pub offline_since: fn(&str) -> String,
    pub older: fn(Option<&str>, &str) -> String,
    pub newer: fn(Option<&str>, &str) -> String,
    pub retry: &'static str,
    pub rename: &'static str,
    pub name_label: &'static str,
    pub remove: &'static str,
    pub remove_ask: fn(&str) -> String,
    pub remove_text: &'static str,
    pub revoke_there: fn(&str) -> String,
}

pub struct SettingsMachinesSteps {
    pub open: &'static str,
    pub paste: &'static str,
    pub compare: &'static str,
}

impl SettingsMachinesSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "open" => Some(self.open),
            "paste" => Some(self.paste),
            "compare" => Some(self.compare),
            _ => None,
        }
    }
}

pub struct SettingsMachinesStates {
    pub connecting: &'static str,
    pub online: &'static str,
    pub offline: &'static str,
    pub older: &'static str,
    pub newer: &'static str,
    pub revoked: &'static str,
}

impl SettingsMachinesStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "connecting" => Some(self.connecting),
            "online" => Some(self.online),
            "offline" => Some(self.offline),
            "older" => Some(self.older),
            "newer" => Some(self.newer),
            "revoked" => Some(self.revoked),
            _ => None,
        }
    }
}

pub struct SettingsBannerStudio {
    pub create: &'static str,
    pub title: &'static str,
    pub hello: &'static str,
    pub intro: &'static str,
    pub ideas: &'static [&'static str],
    pub use_idea: &'static str,
    pub describe: &'static str,
    pub send: &'static str,
    pub making: &'static str,
    pub waiting: &'static str,
    pub doing: &'static [&'static str],
    pub background: &'static str,
    pub stop: &'static str,
    pub change: &'static str,
    pub changing: &'static str,
    pub edit: fn(&str) -> String,
    pub edit_short: &'static str,
    pub remove: &'static str,
    pub show: &'static str,
    pub done: &'static str,
    pub ready: &'static str,
}

pub struct SettingsPrefs {
    pub open: &'static str,
    pub search: &'static str,
    pub on_this_page: &'static str,
    pub no_match: fn(&str) -> String,
    pub menu: &'static str,
    pub nav_groups: SettingsPrefsNavGroups,
    pub back: &'static str,
    pub close: &'static str,
    pub search_keys: fn(&str) -> String,
    pub sections: SettingsPrefsSections,
    pub keywords: SettingsPrefsKeywords,
    pub intros: SettingsPrefsIntros,
    pub groups: SettingsPrefsGroups,
    pub inherit: fn(&str) -> String,
    pub on: &'static str,
    pub off: &'static str,
    pub update: SettingsPrefsUpdate,
    pub rows: SettingsPrefsRows,
    pub shortcuts: SettingsPrefsShortcuts,
}

pub struct SettingsPrefsNavGroups {
    pub agents: &'static str,
    pub code: &'static str,
    pub access: &'static str,
    pub follow: &'static str,
}

impl SettingsPrefsNavGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "agents" => Some(self.agents),
            "code" => Some(self.code),
            "access" => Some(self.access),
            "follow" => Some(self.follow),
            _ => None,
        }
    }
}

pub struct SettingsPrefsSections {
    pub general: &'static str,
    pub sessions: &'static str,
    pub memory: &'static str,
    pub claude: &'static str,
    pub accounts: &'static str,
    pub folders: &'static str,
    pub office: &'static str,
    pub connections: &'static str,
    pub devices: &'static str,
    pub keys: &'static str,
    pub usage: &'static str,
    pub shortcuts: &'static str,
    pub logs: &'static str,
    pub about: &'static str,
    pub git: &'static str,
    pub tags: &'static str,
    pub worktrees: &'static str,
    pub browser: &'static str,
}

impl SettingsPrefsSections {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "general" => Some(self.general),
            "sessions" => Some(self.sessions),
            "memory" => Some(self.memory),
            "claude" => Some(self.claude),
            "accounts" => Some(self.accounts),
            "folders" => Some(self.folders),
            "office" => Some(self.office),
            "connections" => Some(self.connections),
            "devices" => Some(self.devices),
            "keys" => Some(self.keys),
            "usage" => Some(self.usage),
            "shortcuts" => Some(self.shortcuts),
            "logs" => Some(self.logs),
            "about" => Some(self.about),
            "git" => Some(self.git),
            "tags" => Some(self.tags),
            "worktrees" => Some(self.worktrees),
            "browser" => Some(self.browser),
            _ => None,
        }
    }
}

pub struct SettingsPrefsKeywords {
    pub devices: &'static str,
}

impl SettingsPrefsKeywords {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "devices" => Some(self.devices),
            _ => None,
        }
    }
}

pub struct SettingsPrefsIntros {
    pub browser: &'static str,
    pub worktrees: &'static str,
    pub general: &'static str,
    pub git: &'static str,
    pub tags: &'static str,
    pub sessions: &'static str,
    pub memory: &'static str,
    pub claude: &'static str,
    pub accounts: &'static str,
    pub folders: &'static str,
    pub office: &'static str,
    pub connections: &'static str,
    pub devices: &'static str,
    pub keys: &'static str,
    pub usage: &'static str,
    pub shortcuts: &'static str,
    pub logs: &'static str,
    pub about: &'static str,
}

impl SettingsPrefsIntros {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "browser" => Some(self.browser),
            "worktrees" => Some(self.worktrees),
            "general" => Some(self.general),
            "git" => Some(self.git),
            "tags" => Some(self.tags),
            "sessions" => Some(self.sessions),
            "memory" => Some(self.memory),
            "claude" => Some(self.claude),
            "accounts" => Some(self.accounts),
            "folders" => Some(self.folders),
            "office" => Some(self.office),
            "connections" => Some(self.connections),
            "devices" => Some(self.devices),
            "keys" => Some(self.keys),
            "usage" => Some(self.usage),
            "shortcuts" => Some(self.shortcuts),
            "logs" => Some(self.logs),
            "about" => Some(self.about),
            _ => None,
        }
    }
}

pub struct SettingsPrefsGroups {
    pub more: &'static str,
    pub app: &'static str,
    pub checkup: &'static str,
    pub cleanup: &'static str,
    pub scripts: &'static str,
    pub creation: &'static str,
    pub running: &'static str,
    pub banner: &'static str,
    pub theme: &'static str,
    pub wallpaper: &'static str,
    pub news: &'static str,
    pub input: &'static str,
    pub locale: &'static str,
    pub open_sessions: &'static str,
    pub appearance: &'static str,
    pub alerts: &'static str,
    pub text: &'static str,
    pub reasoning: &'static str,
    pub autonomy: &'static str,
    pub workflows: &'static str,
    pub together: &'static str,
    pub defaults: &'static str,
    pub sharing: &'static str,
    pub agents: &'static str,
    pub tags: &'static str,
    pub rules: &'static str,
    pub your_tags: &'static str,
    pub auto_tag: &'static str,
    pub accounts: &'static str,
    pub branches: &'static str,
    pub checkpoints: &'static str,
    pub commits: &'static str,
    pub pull_requests: &'static str,
    pub browser: &'static str,
    pub computer: &'static str,
    pub places: &'static str,
    pub system: &'static str,
    pub automata: &'static str,
    pub phone: &'static str,
    pub files: &'static str,
    pub cache: &'static str,
    pub workers: &'static str,
    pub custom: &'static str,
    pub start_on: &'static str,
    pub limit: &'static str,
}

impl SettingsPrefsGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "more" => Some(self.more),
            "app" => Some(self.app),
            "checkup" => Some(self.checkup),
            "cleanup" => Some(self.cleanup),
            "scripts" => Some(self.scripts),
            "creation" => Some(self.creation),
            "running" => Some(self.running),
            "banner" => Some(self.banner),
            "theme" => Some(self.theme),
            "wallpaper" => Some(self.wallpaper),
            "news" => Some(self.news),
            "input" => Some(self.input),
            "locale" => Some(self.locale),
            "openSessions" => Some(self.open_sessions),
            "appearance" => Some(self.appearance),
            "alerts" => Some(self.alerts),
            "text" => Some(self.text),
            "reasoning" => Some(self.reasoning),
            "autonomy" => Some(self.autonomy),
            "workflows" => Some(self.workflows),
            "together" => Some(self.together),
            "defaults" => Some(self.defaults),
            "sharing" => Some(self.sharing),
            "agents" => Some(self.agents),
            "tags" => Some(self.tags),
            "rules" => Some(self.rules),
            "yourTags" => Some(self.your_tags),
            "autoTag" => Some(self.auto_tag),
            "accounts" => Some(self.accounts),
            "branches" => Some(self.branches),
            "checkpoints" => Some(self.checkpoints),
            "commits" => Some(self.commits),
            "pullRequests" => Some(self.pull_requests),
            "browser" => Some(self.browser),
            "computer" => Some(self.computer),
            "places" => Some(self.places),
            "system" => Some(self.system),
            "automata" => Some(self.automata),
            "phone" => Some(self.phone),
            "files" => Some(self.files),
            "cache" => Some(self.cache),
            "workers" => Some(self.workers),
            "custom" => Some(self.custom),
            "startOn" => Some(self.start_on),
            "limit" => Some(self.limit),
            _ => None,
        }
    }
}

pub struct SettingsPrefsUpdate {
    pub app_ready: fn(&str) -> String,
    pub app_ready_hint: &'static str,
    pub app_downloading: fn(&str) -> String,
    pub app_downloading_hint: &'static str,
    pub app_restart: &'static str,
    pub restart_question: &'static str,
    pub restart_busy: fn(f64, &str) -> String,
    pub restart_anyway: &'static str,
    pub cancel: &'static str,
    pub installed: fn(&str) -> String,
    pub outdated: fn(f64, &str) -> String,
    pub restart: &'static str,
    pub check: &'static str,
    pub looking: &'static str,
    pub checked: fn(&str) -> String,
    pub ready_line: fn(&str) -> String,
    pub unchecked: &'static str,
    pub up_to_date: &'static str,
    pub updated: &'static str,
    pub retry: &'static str,
    pub failed: fn(&str) -> String,
}

pub struct SettingsPrefsRows {
    pub send_key: SettingsPrefsRowsSendKey,
    pub notify_asks: SettingsPrefsRowsNotifyAsks,
    pub notify_done: SettingsPrefsRowsNotifyDone,
    pub notify_errors: SettingsPrefsRowsNotifyErrors,
    pub keep_awake: SettingsPrefsRowsKeepAwake,
    pub lid_awake: SettingsPrefsRowsLidAwake,
    pub confirm_quit: SettingsPrefsRowsConfirmQuit,
    pub notch: SettingsPrefsRowsNotch,
    pub notch_opens: SettingsPrefsRowsNotchOpens,
    pub notch_size: SettingsPrefsRowsNotchSize,
    pub thread_size: SettingsPrefsRowsThreadSize,
    pub thread_width: SettingsPrefsRowsThreadWidth,
    pub git_model: SettingsPrefsRowsGitModel,
    pub git_draft: SettingsPrefsRowsGitDraft,
    pub branch_prefix: SettingsPrefsRowsBranchPrefix,
    pub worktrees_folder: SettingsPrefsRowsWorktreesFolder,
    pub clean_worktrees_days: SettingsPrefsRowsCleanWorktreesDays,
    pub clean_caches: SettingsPrefsRowsCleanCaches,
    pub project_scripts: SettingsPrefsRowsProjectScripts,
    pub auto_update: SettingsPrefsRowsAutoUpdate,
    pub checkup: SettingsPrefsRowsCheckup,
    pub terminal_mode: SettingsPrefsRowsTerminalMode,
    pub terminal: SettingsPrefsRowsTerminal,
    pub language: SettingsPrefsRowsLanguage,
    pub sound: SettingsPrefsRowsSound,
    pub notifications: SettingsPrefsRowsNotifications,
    pub push_phone: SettingsPrefsRowsPushPhone,
    pub copy_on_select: SettingsPrefsRowsCopyOnSelect,
    pub time_format: SettingsPrefsRowsTimeFormat,
    pub reduce_motion: SettingsPrefsRowsReduceMotion,
    pub thread_font: SettingsPrefsRowsThreadFont,
    pub window_style: SettingsPrefsRowsWindowStyle,
    pub wallpaper: SettingsPrefsRowsWallpaper,
    pub wallpaper_version: SettingsPrefsRowsWallpaperVersion,
    pub panel_opacity: SettingsPrefsRowsPanelOpacity,
    pub terminal_thread: SettingsPrefsRowsTerminalThread,
    pub aquarium: SettingsPrefsRowsAquarium,
    pub app_icon: SettingsPrefsRowsAppIcon,
    pub banner_place: SettingsPrefsRowsBannerPlace,
    pub timestamps: SettingsPrefsRowsTimestamps,
    pub turn_duration: SettingsPrefsRowsTurnDuration,
    pub detailed_actions: SettingsPrefsRowsDetailedActions,
    pub effort: SettingsPrefsRowsEffort,
    pub thinking: SettingsPrefsRowsThinking,
    pub output_style: SettingsPrefsRowsOutputStyle,
    pub response_language: SettingsPrefsRowsResponseLanguage,
    pub prompt_suggestions: SettingsPrefsRowsPromptSuggestions,
    pub auto_compact: SettingsPrefsRowsAutoCompact,
    pub idle_compact: SettingsPrefsRowsIdleCompact,
    pub cache_timer: SettingsPrefsRowsCacheTimer,
    pub cache_ttl: SettingsPrefsRowsCacheTtl,
    pub cache_lead: SettingsPrefsRowsCacheLead,
    pub cache_cost_limit: SettingsPrefsRowsCacheCostLimit,
    pub cache_cost_style: SettingsPrefsRowsCacheCostStyle,
    pub auto_continue: SettingsPrefsRowsAutoContinue,
    pub auto_mode_in_plan: SettingsPrefsRowsAutoModeInPlan,
    pub workflows: SettingsPrefsRowsWorkflows,
    pub ultracode_keyword: SettingsPrefsRowsUltracodeKeyword,
    pub workflow_size: SettingsPrefsRowsWorkflowSize,
    pub inbound: SettingsPrefsRowsInbound,
    pub artifacts: SettingsPrefsRowsArtifacts,
    pub model: SettingsPrefsRowsModel,
    pub max_live: SettingsPrefsRowsMaxLive,
    pub permissions: SettingsPrefsRowsPermissions,
    pub agent_note: SettingsPrefsRowsAgentNote,
    pub remote_by_default: SettingsPrefsRowsRemoteByDefault,
    pub tag_colors: SettingsPrefsRowsTagColors,
    pub saved_tags: SettingsPrefsRowsSavedTags,
    pub tag_rules: SettingsPrefsRowsTagRules,
    pub auto_tag: SettingsPrefsRowsAutoTag,
    pub auto_tag_fallback: SettingsPrefsRowsAutoTagFallback,
    pub session_layout: SettingsPrefsRowsSessionLayout,
    pub tabs_by_section: SettingsPrefsRowsTabsBySection,
    pub quiet_tabs: SettingsPrefsRowsQuietTabs,
    pub restore_tabs: SettingsPrefsRowsRestoreTabs,
    pub next_after_answer: SettingsPrefsRowsNextAfterAnswer,
    pub absence_recap: SettingsPrefsRowsAbsenceRecap,
    pub pipeline_news: SettingsPrefsRowsPipelineNews,
    pub sections_by_tag: SettingsPrefsRowsSectionsByTag,
    pub auto_tag_rule: SettingsPrefsRowsAutoTagRule,
    pub git_suggest: SettingsPrefsRowsGitSuggest,
    pub git_style: SettingsPrefsRowsGitStyle,
    pub git_rule: SettingsPrefsRowsGitRule,
    pub git_review: SettingsPrefsRowsGitReview,
    pub git_pull_rule: SettingsPrefsRowsGitPullRule,
    pub git_merge: SettingsPrefsRowsGitMerge,
    pub codex_worker: SettingsPrefsRowsCodexWorker,
    pub codex_model: SettingsPrefsRowsCodexModel,
    pub gemini_worker: SettingsPrefsRowsGeminiWorker,
    pub gemini_model: SettingsPrefsRowsGeminiModel,
    pub kimi_worker: SettingsPrefsRowsKimiWorker,
    pub kimi_model: SettingsPrefsRowsKimiModel,
    pub opencode_worker: SettingsPrefsRowsOpencodeWorker,
    pub opencode_model: SettingsPrefsRowsOpencodeModel,
    pub agents: SettingsPrefsRowsAgents,
    pub default_provider: SettingsPrefsRowsDefaultProvider,
    pub provider_fallback: SettingsPrefsRowsProviderFallback,
    pub provider_fallback_order: SettingsPrefsRowsProviderFallbackOrder,
    pub image_agent: SettingsPrefsRowsImageAgent,
    pub image_relay: SettingsPrefsRowsImageRelay,
    pub isolate: SettingsPrefsRowsIsolate,
    pub accounts_browser: SettingsPrefsRowsAccountsBrowser,
    pub computer_apps: SettingsPrefsRowsComputerApps,
    pub kept_sites: SettingsPrefsRowsKeptSites,
    pub auto_pip: SettingsPrefsRowsAutoPip,
    pub share_memory: SettingsPrefsRowsShareMemory,
    pub resume_work: SettingsPrefsRowsResumeWork,
    pub keep_checkpoints: SettingsPrefsRowsKeepCheckpoints,
    pub agent_cursor: SettingsPrefsRowsAgentCursor,
    pub roots: SettingsPrefsRowsRoots,
    pub default_folder: SettingsPrefsRowsDefaultFolder,
    pub automata: SettingsPrefsRowsAutomata,
    pub automata_paused: SettingsPrefsRowsAutomataPaused,
    pub run_permission_minutes: SettingsPrefsRowsRunPermissionMinutes,
    pub hooks_address: SettingsPrefsRowsHooksAddress,
    pub tailscale_trust: SettingsPrefsRowsTailscaleTrust,
    pub journal_folder: SettingsPrefsRowsJournalFolder,
    pub automata_folder: SettingsPrefsRowsAutomataFolder,
    pub version: SettingsPrefsRowsVersion,
    pub claude: SettingsPrefsRowsClaude,
    pub account: SettingsPrefsRowsAccount,
    pub links: SettingsPrefsRowsLinks,
    pub star: SettingsPrefsRowsStar,
}

pub struct SettingsPrefsRowsSendKey {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsSendKeyOptions,
}

pub struct SettingsPrefsRowsSendKeyOptions {
    pub enter: &'static str,
    pub r#mod: &'static str,
}

impl SettingsPrefsRowsSendKeyOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "enter" => Some(self.enter),
            "mod" => Some(self.r#mod),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotifyAsks {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNotifyAsks {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotifyDone {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNotifyDone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotifyErrors {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNotifyErrors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsKeepAwake {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsKeepAwake {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsLidAwake {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsLidAwake {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsConfirmQuit {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsConfirmQuit {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotch {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNotch {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotchOpens {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsNotchOpensOptions,
}

pub struct SettingsPrefsRowsNotchOpensOptions {
    pub never: &'static str,
    pub asks: &'static str,
    pub all: &'static str,
}

impl SettingsPrefsRowsNotchOpensOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "never" => Some(self.never),
            "asks" => Some(self.asks),
            "all" => Some(self.all),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotchSize {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsNotchSizeOptions,
}

pub struct SettingsPrefsRowsNotchSizeOptions {
    pub small: &'static str,
    pub medium: &'static str,
    pub large: &'static str,
}

impl SettingsPrefsRowsNotchSizeOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "small" => Some(self.small),
            "medium" => Some(self.medium),
            "large" => Some(self.large),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsThreadSize {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsThreadSizeOptions,
}

pub struct SettingsPrefsRowsThreadSizeOptions {
    pub small: &'static str,
    pub medium: &'static str,
    pub large: &'static str,
    pub larger: &'static str,
}

impl SettingsPrefsRowsThreadSizeOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "small" => Some(self.small),
            "medium" => Some(self.medium),
            "large" => Some(self.large),
            "larger" => Some(self.larger),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsThreadWidth {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsThreadWidthOptions,
}

pub struct SettingsPrefsRowsThreadWidthOptions {
    pub narrow: &'static str,
    pub medium: &'static str,
    pub full: &'static str,
}

impl SettingsPrefsRowsThreadWidthOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "narrow" => Some(self.narrow),
            "medium" => Some(self.medium),
            "full" => Some(self.full),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitModel {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsGitModelOptions,
}

pub struct SettingsPrefsRowsGitModelOptions {
    pub haiku: &'static str,
    pub sonnet: &'static str,
    pub opus: &'static str,
}

impl SettingsPrefsRowsGitModelOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "haiku" => Some(self.haiku),
            "sonnet" => Some(self.sonnet),
            "opus" => Some(self.opus),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitDraft {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsGitDraft {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsBranchPrefix {
    pub title: &'static str,
    pub hint: &'static str,
    pub invalid: &'static str,
}

impl SettingsPrefsRowsBranchPrefix {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "invalid" => Some(self.invalid),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWorktreesFolder {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
    pub invalid: &'static str,
}

impl SettingsPrefsRowsWorktreesFolder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            "invalid" => Some(self.invalid),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCleanWorktreesDays {
    pub title: &'static str,
    pub hint: &'static str,
    pub never: &'static str,
    pub after: fn(f64) -> String,
}

pub struct SettingsPrefsRowsCleanCaches {
    pub title: &'static str,
    pub hint: &'static str,
    pub freed: fn(f64) -> String,
}

pub struct SettingsPrefsRowsProjectScripts {
    pub title: &'static str,
    pub hint: &'static str,
    pub agent: &'static str,
    pub model: &'static str,
    pub permissions: &'static str,
    pub isolate: &'static str,
    pub usual: &'static str,
    pub isolate_on: &'static str,
    pub isolate_off: &'static str,
    pub share: &'static str,
    pub share_hint: &'static str,
    pub shared: &'static str,
    pub add: &'static str,
    pub pick: &'static str,
    pub other: &'static str,
    pub elsewhere: &'static str,
    pub none: &'static str,
    pub none_text: &'static str,
    pub setup: &'static str,
    pub archive: &'static str,
    pub check: &'static str,
    pub check_hint: &'static str,
    pub check_minutes: &'static str,
    pub commands: &'static str,
    pub placeholders: SettingsPrefsRowsProjectScriptsPlaceholders,
    pub remove: fn(&str) -> String,
    pub invalid: &'static str,
}

pub struct SettingsPrefsRowsProjectScriptsPlaceholders {
    pub setup: &'static str,
    pub archive: &'static str,
    pub check: &'static str,
    pub commands: &'static str,
}

impl SettingsPrefsRowsProjectScriptsPlaceholders {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "setup" => Some(self.setup),
            "archive" => Some(self.archive),
            "check" => Some(self.check),
            "commands" => Some(self.commands),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoUpdate {
    pub title: &'static str,
    pub hint: &'static str,
    pub by_hand: &'static str,
    pub releases: &'static str,
}

impl SettingsPrefsRowsAutoUpdate {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "byHand" => Some(self.by_hand),
            "releases" => Some(self.releases),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCheckup {
    pub update: &'static str,
    pub updating: &'static str,
    pub update_all: &'static str,
    pub title: &'static str,
    pub hint: &'static str,
    pub again: &'static str,
    pub checking: &'static str,
    pub ready: &'static str,
    pub missing: &'static str,
    pub signed_out: &'static str,
    pub off: &'static str,
    pub git: &'static str,
    pub gh: &'static str,
    pub turn_on: &'static str,
}

impl SettingsPrefsRowsCheckup {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "update" => Some(self.update),
            "updating" => Some(self.updating),
            "updateAll" => Some(self.update_all),
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "again" => Some(self.again),
            "checking" => Some(self.checking),
            "ready" => Some(self.ready),
            "missing" => Some(self.missing),
            "signedOut" => Some(self.signed_out),
            "off" => Some(self.off),
            "git" => Some(self.git),
            "gh" => Some(self.gh),
            "turnOn" => Some(self.turn_on),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTerminalMode {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsTerminalModeOptions,
    pub unavailable: &'static str,
}

pub struct SettingsPrefsRowsTerminalModeOptions {
    pub external: &'static str,
    pub internal: &'static str,
}

impl SettingsPrefsRowsTerminalModeOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "external" => Some(self.external),
            "internal" => Some(self.internal),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTerminal {
    pub title: &'static str,
    pub hint: &'static str,
    pub unavailable: &'static str,
}

impl SettingsPrefsRowsTerminal {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "unavailable" => Some(self.unavailable),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsLanguage {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsLanguage {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsSound {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsSound {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNotifications {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNotifications {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsPushPhone {
    pub title: &'static str,
    pub hint: &'static str,
    pub states: SettingsPrefsRowsPushPhoneStates,
}

pub struct SettingsPrefsRowsPushPhoneStates {
    pub on: &'static str,
    pub off: &'static str,
    pub blocked: &'static str,
    pub unsupported: &'static str,
    pub failed: &'static str,
}

impl SettingsPrefsRowsPushPhoneStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "on" => Some(self.on),
            "off" => Some(self.off),
            "blocked" => Some(self.blocked),
            "unsupported" => Some(self.unsupported),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCopyOnSelect {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsCopyOnSelect {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTimeFormat {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsTimeFormatOptions,
}

pub struct SettingsPrefsRowsTimeFormatOptions {
    pub auto: &'static str,
    pub _24h: &'static str,
    pub _12h: &'static str,
}

impl SettingsPrefsRowsTimeFormatOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "24h" => Some(self._24h),
            "12h" => Some(self._12h),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsReduceMotion {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsReduceMotion {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsThreadFont {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsThreadFontOptions,
}

pub struct SettingsPrefsRowsThreadFontOptions {
    pub ui: &'static str,
    pub system: &'static str,
    pub inter: &'static str,
    pub jakarta: &'static str,
    pub mono: &'static str,
}

impl SettingsPrefsRowsThreadFontOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "ui" => Some(self.ui),
            "system" => Some(self.system),
            "inter" => Some(self.inter),
            "jakarta" => Some(self.jakarta),
            "mono" => Some(self.mono),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWindowStyle {
    pub title: &'static str,
    pub shades: SettingsPrefsRowsWindowStyleShades,
    pub change: &'static str,
    pub done: &'static str,
    pub preview: SettingsPrefsRowsWindowStylePreview,
    pub import: &'static str,
    pub import_hint: &'static str,
    pub unreadable: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsWindowStyleOptions,
    pub colors: SettingsPrefsRowsWindowStyleColors,
    pub more: &'static str,
    pub less: &'static str,
    pub colors_of: fn(&str) -> String,
    pub groups: SettingsPrefsRowsWindowStyleGroups,
    pub more_colors: SettingsPrefsRowsWindowStyleMoreColors,
    pub new: &'static str,
    pub new_name: &'static str,
    pub new_hint: &'static str,
    pub full: &'static str,
    pub name: &'static str,
    pub duplicate: &'static str,
    pub remove: &'static str,
    pub edited: &'static str,
    pub reset: &'static str,
    pub copy_of: fn(&str) -> String,
}

pub struct SettingsPrefsRowsWindowStyleShades {
    pub dark: &'static str,
    pub light: &'static str,
}

impl SettingsPrefsRowsWindowStyleShades {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "dark" => Some(self.dark),
            "light" => Some(self.light),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWindowStylePreview {
    pub label: &'static str,
    pub sessions: &'static [&'static str],
    pub mine: &'static str,
    pub answer: &'static str,
    pub took: &'static str,
}

pub struct SettingsPrefsRowsWindowStyleOptions {
    pub classic: &'static str,
    pub light: &'static str,
    pub githublight: &'static str,
    pub latte: &'static str,
    pub dawn: &'static str,
    pub gruvboxlight: &'static str,
    pub terminal: &'static str,
    pub catppuccin: &'static str,
    pub dracula: &'static str,
    pub tokyonight: &'static str,
    pub nord: &'static str,
    pub gruvbox: &'static str,
    pub rosepine: &'static str,
    pub nightowl: &'static str,
    pub onedark: &'static str,
    pub github: &'static str,
    pub monokai: &'static str,
    pub hacker: &'static str,
    pub custom: &'static str,
}

impl SettingsPrefsRowsWindowStyleOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "classic" => Some(self.classic),
            "light" => Some(self.light),
            "githublight" => Some(self.githublight),
            "latte" => Some(self.latte),
            "dawn" => Some(self.dawn),
            "gruvboxlight" => Some(self.gruvboxlight),
            "terminal" => Some(self.terminal),
            "catppuccin" => Some(self.catppuccin),
            "dracula" => Some(self.dracula),
            "tokyonight" => Some(self.tokyonight),
            "nord" => Some(self.nord),
            "gruvbox" => Some(self.gruvbox),
            "rosepine" => Some(self.rosepine),
            "nightowl" => Some(self.nightowl),
            "onedark" => Some(self.onedark),
            "github" => Some(self.github),
            "monokai" => Some(self.monokai),
            "hacker" => Some(self.hacker),
            "custom" => Some(self.custom),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWindowStyleColors {
    pub bg: &'static str,
    pub surface: &'static str,
    pub border: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
}

impl SettingsPrefsRowsWindowStyleColors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "bg" => Some(self.bg),
            "surface" => Some(self.surface),
            "border" => Some(self.border),
            "text" => Some(self.text),
            "muted" => Some(self.muted),
            "accent" => Some(self.accent),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWindowStyleGroups {
    pub surfaces: &'static str,
    pub text: &'static str,
    pub states: &'static str,
}

impl SettingsPrefsRowsWindowStyleGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "surfaces" => Some(self.surfaces),
            "text" => Some(self.text),
            "states" => Some(self.states),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWindowStyleMoreColors {
    pub floor: &'static str,
    pub nav: &'static str,
    pub work: &'static str,
    pub head: &'static str,
    pub field: &'static str,
    pub canvas: &'static str,
    pub node: &'static str,
    pub secondary: &'static str,
    pub accent_text: &'static str,
    pub focus: &'static str,
    pub permission: &'static str,
    pub reply: &'static str,
    pub working: &'static str,
    pub error: &'static str,
    pub idle: &'static str,
    pub peer: &'static str,
    pub compact: &'static str,
}

impl SettingsPrefsRowsWindowStyleMoreColors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "floor" => Some(self.floor),
            "nav" => Some(self.nav),
            "work" => Some(self.work),
            "head" => Some(self.head),
            "field" => Some(self.field),
            "canvas" => Some(self.canvas),
            "node" => Some(self.node),
            "secondary" => Some(self.secondary),
            "accentText" => Some(self.accent_text),
            "focus" => Some(self.focus),
            "permission" => Some(self.permission),
            "reply" => Some(self.reply),
            "working" => Some(self.working),
            "error" => Some(self.error),
            "idle" => Some(self.idle),
            "peer" => Some(self.peer),
            "compact" => Some(self.compact),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWallpaper {
    pub title: &'static str,
    pub hint: &'static str,
    pub none: &'static str,
    pub yours: &'static str,
    pub add: &'static str,
    pub add_hint: &'static str,
    pub sending: &'static str,
    pub remove: fn(&str) -> String,
    pub unreadable: &'static str,
    pub names: SettingsPrefsRowsWallpaperNames,
}

pub struct SettingsPrefsRowsWallpaperNames {
    pub eclipse: &'static str,
    pub ember: &'static str,
    pub dots: &'static str,
    pub halo: &'static str,
    pub haze: &'static str,
}

impl SettingsPrefsRowsWallpaperNames {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "eclipse" => Some(self.eclipse),
            "ember" => Some(self.ember),
            "dots" => Some(self.dots),
            "halo" => Some(self.halo),
            "haze" => Some(self.haze),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWallpaperVersion {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsWallpaperVersionOptions,
}

pub struct SettingsPrefsRowsWallpaperVersionOptions {
    pub auto: &'static str,
    pub light: &'static str,
    pub dark: &'static str,
}

impl SettingsPrefsRowsWallpaperVersionOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "light" => Some(self.light),
            "dark" => Some(self.dark),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsPanelOpacity {
    pub title: &'static str,
    pub hint: &'static str,
    pub hint_over: &'static str,
    pub percent: fn(f64) -> String,
}

pub struct SettingsPrefsRowsTerminalThread {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTerminalThread {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAquarium {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsAquariumOptions,
}

pub struct SettingsPrefsRowsAquariumOptions {
    pub aquarium: &'static str,
    pub train: &'static str,
    pub kite: &'static str,
}

impl SettingsPrefsRowsAquariumOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "aquarium" => Some(self.aquarium),
            "train" => Some(self.train),
            "kite" => Some(self.kite),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAppIcon {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsAppIconOptions,
}

pub struct SettingsPrefsRowsAppIconOptions {
    pub dark: &'static str,
    pub light: &'static str,
    pub graphite: &'static str,
    pub midnight: &'static str,
    pub ember: &'static str,
}

impl SettingsPrefsRowsAppIconOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "dark" => Some(self.dark),
            "light" => Some(self.light),
            "graphite" => Some(self.graphite),
            "midnight" => Some(self.midnight),
            "ember" => Some(self.ember),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsBannerPlace {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsBannerPlaceOptions,
}

pub struct SettingsPrefsRowsBannerPlaceOptions {
    pub bottom: &'static str,
    pub top: &'static str,
}

impl SettingsPrefsRowsBannerPlaceOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "bottom" => Some(self.bottom),
            "top" => Some(self.top),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTimestamps {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTimestamps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTurnDuration {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTurnDuration {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsDetailedActions {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsDetailedActions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsEffort {
    pub title: &'static str,
    pub hint: &'static str,
    pub auto: &'static str,
}

impl SettingsPrefsRowsEffort {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "auto" => Some(self.auto),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsThinking {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsThinking {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsOutputStyle {
    pub title: &'static str,
    pub hint: &'static str,
    pub default: &'static str,
}

impl SettingsPrefsRowsOutputStyle {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "default" => Some(self.default),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsResponseLanguage {
    pub title: &'static str,
    pub hint: &'static str,
    pub english: &'static str,
}

impl SettingsPrefsRowsResponseLanguage {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "english" => Some(self.english),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsPromptSuggestions {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsPromptSuggestions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoCompact {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutoCompact {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsIdleCompact {
    pub title: &'static str,
    pub hint: &'static str,
    pub off: &'static str,
    pub after: fn(f64) -> String,
}

pub struct SettingsPrefsRowsCacheTimer {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsCacheTimer {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCacheTtl {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsCacheTtlOptions,
}

pub struct SettingsPrefsRowsCacheTtlOptions {
    pub auto: &'static str,
    pub _5m: &'static str,
    pub _1h: &'static str,
}

impl SettingsPrefsRowsCacheTtlOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "5m" => Some(self._5m),
            "1h" => Some(self._1h),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCacheLead {
    pub title: &'static str,
    pub hint: &'static str,
    pub auto: &'static str,
    pub before: fn(f64) -> String,
}

pub struct SettingsPrefsRowsCacheCostLimit {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsCacheCostLimit {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCacheCostStyle {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsCacheCostStyleOptions,
}

pub struct SettingsPrefsRowsCacheCostStyleOptions {
    pub usd: &'static str,
    pub times: &'static str,
}

impl SettingsPrefsRowsCacheCostStyleOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "usd" => Some(self.usd),
            "times" => Some(self.times),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoContinue {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutoContinue {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoModeInPlan {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutoModeInPlan {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWorkflows {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsWorkflows {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsUltracodeKeyword {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsUltracodeKeyword {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsWorkflowSize {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsWorkflowSizeOptions,
}

pub struct SettingsPrefsRowsWorkflowSizeOptions {
    pub small: &'static str,
    pub medium: &'static str,
    pub large: &'static str,
    pub unrestricted: &'static str,
}

impl SettingsPrefsRowsWorkflowSizeOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "small" => Some(self.small),
            "medium" => Some(self.medium),
            "large" => Some(self.large),
            "unrestricted" => Some(self.unrestricted),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsInbound {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsInboundOptions,
}

pub struct SettingsPrefsRowsInboundOptions {
    pub default: &'static str,
    pub accept: &'static str,
    pub hold: &'static str,
    pub refuse: &'static str,
}

impl SettingsPrefsRowsInboundOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "default" => Some(self.default),
            "accept" => Some(self.accept),
            "hold" => Some(self.hold),
            "refuse" => Some(self.refuse),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsArtifacts {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsArtifacts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsModel {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsMaxLive {
    pub title: &'static str,
    pub hint: &'static str,
    pub locked: &'static str,
    pub taken: fn(f64, f64) -> String,
    pub kept: fn(f64) -> String,
    pub heavy: fn(&str, &str) -> String,
    pub waiting: fn(&str) -> String,
}

pub struct SettingsPrefsRowsPermissions {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsPermissions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAgentNote {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAgentNote {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsRemoteByDefault {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsRemoteByDefault {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTagColors {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTagColors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsSavedTags {
    pub title: &'static str,
    pub hint: &'static str,
    pub name: &'static str,
    pub when: &'static str,
    pub when_placeholder: &'static str,
    pub count: &'static str,
    pub add: &'static str,
    pub new_name: &'static str,
    pub usual: &'static str,
    pub usual_none: &'static str,
    pub remove: fn(&str) -> String,
    pub up: fn(&str) -> String,
    pub full: &'static str,
    pub color: &'static str,
    pub color_of: fn(&str) -> String,
    pub color_number: fn(f64) -> String,
    pub color_auto: &'static str,
    pub none: &'static str,
    pub none_text: &'static str,
}

pub struct SettingsPrefsRowsTagRules {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTagRules {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoTag {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutoTag {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoTagFallback {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsAutoTagFallbackOptions,
}

pub struct SettingsPrefsRowsAutoTagFallbackOptions {
    pub suggest: &'static str,
    pub none: &'static str,
}

impl SettingsPrefsRowsAutoTagFallbackOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "suggest" => Some(self.suggest),
            "none" => Some(self.none),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsSessionLayout {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsSessionLayoutOptions,
}

pub struct SettingsPrefsRowsSessionLayoutOptions {
    pub windows: &'static str,
    pub tabs: &'static str,
}

impl SettingsPrefsRowsSessionLayoutOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "windows" => Some(self.windows),
            "tabs" => Some(self.tabs),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsTabsBySection {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTabsBySection {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsQuietTabs {
    pub title: &'static str,
    pub hint: &'static str,
    pub never: &'static str,
    pub after: fn(f64) -> String,
}

pub struct SettingsPrefsRowsRestoreTabs {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsRestoreTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsNextAfterAnswer {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsNextAfterAnswer {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAbsenceRecap {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAbsenceRecap {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsPipelineNews {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsPipelineNews {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsSectionsByTag {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsSectionsByTag {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoTagRule {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsAutoTagRule {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitSuggest {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsGitSuggest {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitStyle {
    pub title: &'static str,
    pub hints: SettingsPrefsRowsGitStyleHints,
    pub options: SettingsPrefsRowsGitStyleOptions,
}

pub struct SettingsPrefsRowsGitStyleHints {
    pub repo: &'static str,
    pub conventional: &'static str,
    pub short: &'static str,
}

impl SettingsPrefsRowsGitStyleHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "repo" => Some(self.repo),
            "conventional" => Some(self.conventional),
            "short" => Some(self.short),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitStyleOptions {
    pub repo: &'static str,
    pub conventional: &'static str,
    pub short: &'static str,
}

impl SettingsPrefsRowsGitStyleOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "repo" => Some(self.repo),
            "conventional" => Some(self.conventional),
            "short" => Some(self.short),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitRule {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsGitRule {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitReview {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsGitReview {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitPullRule {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsGitPullRule {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGitMerge {
    pub title: &'static str,
    pub hint: &'static str,
    pub repository: &'static str,
}

impl SettingsPrefsRowsGitMerge {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "repository" => Some(self.repository),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsCodexWorker {
    pub title: &'static str,
    pub hint: &'static str,
    pub missing: &'static str,
    pub signed_out: &'static str,
    pub usage: fn(f64, &str, &str) -> String,
    pub window: fn(f64) -> String,
    pub plan: fn(&str) -> String,
}

pub struct SettingsPrefsRowsCodexModel {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsCodexModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGeminiWorker {
    pub title: &'static str,
    pub hint: &'static str,
    pub missing: &'static str,
    pub signed_out: &'static str,
}

impl SettingsPrefsRowsGeminiWorker {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "missing" => Some(self.missing),
            "signedOut" => Some(self.signed_out),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsGeminiModel {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsGeminiModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsKimiWorker {
    pub title: &'static str,
    pub hint: &'static str,
    pub missing: &'static str,
    pub signed_out: &'static str,
}

impl SettingsPrefsRowsKimiWorker {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "missing" => Some(self.missing),
            "signedOut" => Some(self.signed_out),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsKimiModel {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsKimiModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsOpencodeWorker {
    pub title: &'static str,
    pub hint: &'static str,
    pub missing: &'static str,
    pub signed_out: &'static str,
}

impl SettingsPrefsRowsOpencodeWorker {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "missing" => Some(self.missing),
            "signedOut" => Some(self.signed_out),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsOpencodeModel {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsOpencodeModel {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAgents {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAgents {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsDefaultProvider {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsDefaultProvider {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsProviderFallback {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsProviderFallback {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsProviderFallbackOrder {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsProviderFallbackOrder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsImageAgent {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsImageAgent {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsImageRelay {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsImageRelay {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsIsolate {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsIsolateOptions,
}

pub struct SettingsPrefsRowsIsolateOptions {
    pub busy: &'static str,
    pub always: &'static str,
    pub never: &'static str,
}

impl SettingsPrefsRowsIsolateOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "busy" => Some(self.busy),
            "always" => Some(self.always),
            "never" => Some(self.never),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAccountsBrowser {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: SettingsPrefsRowsAccountsBrowserOptions,
}

pub struct SettingsPrefsRowsAccountsBrowserOptions {
    pub shared: &'static str,
    pub chrome: &'static str,
}

impl SettingsPrefsRowsAccountsBrowserOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "shared" => Some(self.shared),
            "chrome" => Some(self.chrome),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsComputerApps {
    pub title: &'static str,
    pub hint: &'static str,
    pub none: &'static str,
    pub remove: &'static str,
    pub remove_label: fn(&str) -> String,
}

pub struct SettingsPrefsRowsKeptSites {
    pub title: &'static str,
    pub hint: &'static str,
    pub placeholder: &'static str,
}

impl SettingsPrefsRowsKeptSites {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "placeholder" => Some(self.placeholder),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutoPip {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutoPip {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsShareMemory {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsShareMemory {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsResumeWork {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsResumeWork {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsKeepCheckpoints {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsKeepCheckpoints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAgentCursor {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAgentCursor {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsRoots {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsRoots {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsDefaultFolder {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsDefaultFolder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutomata {
    pub title: &'static str,
    pub hint: &'static str,
    pub action: &'static str,
}

impl SettingsPrefsRowsAutomata {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "action" => Some(self.action),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutomataPaused {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutomataPaused {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsRunPermissionMinutes {
    pub title: &'static str,
    pub hint: &'static str,
    pub off: &'static str,
    pub after: fn(f64) -> String,
}

pub struct SettingsPrefsRowsHooksAddress {
    pub title: &'static str,
    pub hint: &'static str,
    pub guide: fn(f64) -> String,
    pub ngrok_domain: &'static str,
    pub ngrok: &'static str,
    pub cloudflare: &'static str,
    pub quick_name: &'static str,
    pub quick: &'static str,
    pub closed: &'static str,
}

pub struct SettingsPrefsRowsTailscaleTrust {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsTailscaleTrust {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsJournalFolder {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsJournalFolder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAutomataFolder {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsAutomataFolder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsVersion {
    pub title: &'static str,
    pub tagline: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsVersion {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "tagline" => Some(self.tagline),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsClaude {
    pub title: &'static str,
    pub hint: &'static str,
}

impl SettingsPrefsRowsClaude {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsAccount {
    pub login: &'static str,
    pub switch: &'static str,
    pub logout: &'static str,
    pub waiting: &'static str,
    pub logout_question: &'static str,
    pub logout_warning: &'static str,
}

impl SettingsPrefsRowsAccount {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "login" => Some(self.login),
            "switch" => Some(self.switch),
            "logout" => Some(self.logout),
            "waiting" => Some(self.waiting),
            "logoutQuestion" => Some(self.logout_question),
            "logoutWarning" => Some(self.logout_warning),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsLinks {
    pub title: &'static str,
    pub intro: &'static str,
}

impl SettingsPrefsRowsLinks {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "intro" => Some(self.intro),
            _ => None,
        }
    }
}

pub struct SettingsPrefsRowsStar {
    pub title: &'static str,
    pub hint: &'static str,
    pub action: &'static str,
}

impl SettingsPrefsRowsStar {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            "action" => Some(self.action),
            _ => None,
        }
    }
}

pub struct SettingsPrefsShortcuts {
    pub search: &'static str,
    pub open_file: &'static str,
    pub search_files: &'static str,
    pub settings: &'static str,
    pub usage: &'static str,
    pub terminal: &'static str,
    pub thread_search: &'static str,
    pub new_session: &'static str,
    pub quick_session: &'static str,
    pub tag_session: &'static str,
    pub next_waiting: &'static str,
    pub last_tab: &'static str,
    pub dictate: &'static str,
    pub window_left: &'static str,
    pub window_right: &'static str,
    pub window_zoom: &'static str,
    pub next_session: &'static str,
    pub previous_session: &'static str,
    pub previous_ask: &'static str,
    pub next_ask: &'static str,
    pub focus_message: &'static str,
    pub rename_session: &'static str,
    pub pin_session: &'static str,
    pub rest_session: &'static str,
    pub close_session: &'static str,
    pub changes: &'static str,
    pub files: &'static str,
    pub browser: &'static str,
    pub project_session: &'static str,
    pub command: &'static str,
    pub interrupt: &'static str,
    pub r#move: &'static str,
    pub magnets: &'static str,
    pub groups: SettingsPrefsShortcutsGroups,
    pub drag: &'static str,
    pub click: &'static str,
    pub open_alone: &'static str,
    pub open_beside: &'static str,
    pub close_tab: &'static str,
    pub new_tab: &'static str,
    pub close_current: &'static str,
    pub go_to_tab: &'static str,
    pub reopen_tab: &'static str,
    pub next_tab: &'static str,
    pub delete_key: &'static str,
    pub change: fn(&str, &str) -> String,
    pub change_hint: &'static str,
    pub listening: &'static str,
    pub listening_for: fn(&str) -> String,
    pub reserved: &'static str,
    pub taken: fn(&str) -> String,
    pub reset: fn(&str) -> String,
    pub reset_all: &'static str,
}

pub struct SettingsPrefsShortcutsGroups {
    pub everywhere: &'static str,
    pub sessions: &'static str,
    pub windows: &'static str,
}

impl SettingsPrefsShortcutsGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "everywhere" => Some(self.everywhere),
            "sessions" => Some(self.sessions),
            "windows" => Some(self.windows),
            _ => None,
        }
    }
}

pub struct SettingsRules {
    pub intro: &'static str,
    pub templates: SettingsRulesTemplates,
    pub one_of: &'static str,
    pub yours: &'static str,
    pub one_at_atime: &'static str,
    pub scope: &'static str,
    pub all_repos: &'static str,
    pub status_note: &'static str,
    pub status_sections: &'static str,
    pub none_yet: &'static str,
    pub more: fn(f64) -> String,
    pub and_section: fn(&str) -> String,
    pub new_rule: &'static str,
    pub order: &'static str,
    pub tip: SettingsRulesTip,
    pub hits: fn(f64) -> String,
    pub toggle: &'static str,
    pub toggle_group: &'static str,
    pub edit: &'static str,
    pub up: &'static str,
    pub remove: &'static str,
    pub remove_group: &'static str,
    pub add: &'static str,
    pub cancel: &'static str,
    pub save: &'static str,
    pub create: &'static str,
    pub titles: SettingsRulesTitles,
    pub when: &'static str,
    pub outcome: &'static str,
    pub and: &'static str,
    pub add_condition: &'static str,
    pub add_action: &'static str,
    pub remove_condition: &'static str,
    pub remove_action: &'static str,
    pub kinds: SettingsRulesKinds,
    pub actions: SettingsRulesActions,
    pub pr_states: SettingsRulesPrStates,
    pub pr_targets: SettingsRulesPrTargets,
    pub other_branch: &'static str,
    pub branch_name: &'static str,
    pub run_states: SettingsRulesRunStates,
    pub fields: SettingsRulesFields,
    pub r#in: &'static str,
    pub contains: &'static str,
    pub to: &'static str,
    pub text_placeholder: &'static str,
    pub repo_filter: &'static str,
    pub repo_other: &'static str,
    pub repo_hint: &'static str,
    pub whole_folder: &'static str,
    pub copies: fn(f64) -> String,
    pub no_repo: &'static str,
    pub no_repo_hint: &'static str,
    pub no_match: &'static str,
    pub no_match_hint: &'static str,
    pub pick: &'static str,
    pub new_tag: &'static str,
    pub new_section: &'static str,
    pub tag_name: &'static str,
    pub section_name: &'static str,
    pub sentence: SettingsRulesSentence,
    pub preview: SettingsRulesPreview,
}

pub struct SettingsRulesTemplates {
    pub status: SettingsRulesTemplatesStatus,
    pub ticket: SettingsRulesTemplatesTicket,
    pub repo: SettingsRulesTemplatesRepo,
}

pub struct SettingsRulesTemplatesStatus {
    pub title: &'static str,
    pub text: &'static str,
    pub added: &'static str,
}

impl SettingsRulesTemplatesStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "added" => Some(self.added),
            _ => None,
        }
    }
}

pub struct SettingsRulesTemplatesTicket {
    pub title: &'static str,
    pub text: &'static str,
}

impl SettingsRulesTemplatesTicket {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct SettingsRulesTemplatesRepo {
    pub title: &'static str,
    pub text: &'static str,
}

impl SettingsRulesTemplatesRepo {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct SettingsRulesTip {
    pub before: &'static str,
    pub next: &'static str,
    pub action: &'static str,
    pub after: &'static str,
}

impl SettingsRulesTip {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "before" => Some(self.before),
            "next" => Some(self.next),
            "action" => Some(self.action),
            "after" => Some(self.after),
            _ => None,
        }
    }
}

pub struct SettingsRulesTitles {
    pub new: &'static str,
    pub rule: &'static str,
    pub row: &'static str,
}

impl SettingsRulesTitles {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "new" => Some(self.new),
            "rule" => Some(self.rule),
            "row" => Some(self.row),
            _ => None,
        }
    }
}

pub struct SettingsRulesKinds {
    pub repo: &'static str,
    pub text: &'static str,
    pub pr: &'static str,
    pub run: &'static str,
}

impl SettingsRulesKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "repo" => Some(self.repo),
            "text" => Some(self.text),
            "pr" => Some(self.pr),
            "run" => Some(self.run),
            _ => None,
        }
    }
}

pub struct SettingsRulesActions {
    pub add: &'static str,
    pub remove: &'static str,
    pub section: &'static str,
}

impl SettingsRulesActions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "add" => Some(self.add),
            "remove" => Some(self.remove),
            "section" => Some(self.section),
            _ => None,
        }
    }
}

pub struct SettingsRulesPrStates {
    pub open: &'static str,
    pub draft: &'static str,
    pub approved: &'static str,
    pub changes: &'static str,
    pub merged: &'static str,
    pub shipped: &'static str,
    pub closed: &'static str,
    pub none: &'static str,
}

impl SettingsRulesPrStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "open" => Some(self.open),
            "draft" => Some(self.draft),
            "approved" => Some(self.approved),
            "changes" => Some(self.changes),
            "merged" => Some(self.merged),
            "shipped" => Some(self.shipped),
            "closed" => Some(self.closed),
            "none" => Some(self.none),
            _ => None,
        }
    }
}

pub struct SettingsRulesPrTargets {
    pub any: &'static str,
    pub main: &'static str,
    pub staging: &'static str,
}

impl SettingsRulesPrTargets {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "any" => Some(self.any),
            "main" => Some(self.main),
            "staging" => Some(self.staging),
            _ => None,
        }
    }
}

pub struct SettingsRulesRunStates {
    pub working: &'static str,
    pub waiting: &'static str,
    pub idle: &'static str,
}

impl SettingsRulesRunStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "waiting" => Some(self.waiting),
            "idle" => Some(self.idle),
            _ => None,
        }
    }
}

pub struct SettingsRulesFields {
    pub title: &'static str,
    pub branch: &'static str,
    pub message: &'static str,
}

impl SettingsRulesFields {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "branch" => Some(self.branch),
            "message" => Some(self.message),
            _ => None,
        }
    }
}

pub struct SettingsRulesSentence {
    pub r#if: &'static str,
    pub or: &'static str,
    pub and: &'static str,
    pub contains: &'static str,
    pub repo_is: &'static str,
    pub no_pr: &'static str,
    pub pr: &'static str,
    pub to: &'static str,
    pub run_is: &'static str,
    pub section: &'static str,
    pub removes: &'static str,
    pub nothing: &'static str,
    pub fields: SettingsRulesSentenceFields,
    pub pr_states: SettingsRulesSentencePrStates,
    pub run_states: SettingsRulesSentenceRunStates,
}

pub struct SettingsRulesSentenceFields {
    pub title: &'static str,
    pub branch: &'static str,
    pub message: &'static str,
}

impl SettingsRulesSentenceFields {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "branch" => Some(self.branch),
            "message" => Some(self.message),
            _ => None,
        }
    }
}

pub struct SettingsRulesSentencePrStates {
    pub open: &'static str,
    pub draft: &'static str,
    pub approved: &'static str,
    pub changes: &'static str,
    pub merged: &'static str,
    pub shipped: &'static str,
    pub closed: &'static str,
}

impl SettingsRulesSentencePrStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "open" => Some(self.open),
            "draft" => Some(self.draft),
            "approved" => Some(self.approved),
            "changes" => Some(self.changes),
            "merged" => Some(self.merged),
            "shipped" => Some(self.shipped),
            "closed" => Some(self.closed),
            _ => None,
        }
    }
}

pub struct SettingsRulesSentenceRunStates {
    pub working: &'static str,
    pub waiting: &'static str,
    pub idle: &'static str,
}

impl SettingsRulesSentenceRunStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "waiting" => Some(self.waiting),
            "idle" => Some(self.idle),
            _ => None,
        }
    }
}

pub struct SettingsRulesPreview {
    pub touched: fn(f64) -> String,
    pub above: &'static str,
    pub manual: &'static str,
    pub none: &'static str,
    pub none_hint: &'static str,
    pub waiting: fn(f64) -> String,
    pub no_repo: &'static str,
}

pub struct SettingsFolders {
    pub locked_by: &'static str,
    pub locked_list: fn(&str) -> String,
    pub added: &'static str,
    pub not_looked_into: &'static str,
    pub projects: fn(f64) -> String,
    pub searching: &'static str,
    pub other_placeholder: &'static str,
    pub browse: &'static str,
    pub browse_failed: &'static str,
    pub other_label: &'static str,
    pub add: &'static str,
    pub default_folder: &'static str,
}

pub struct SettingsHabits {
    pub model: &'static str,
    pub permissions: &'static str,
    pub sound: &'static str,
    pub notifications: &'static str,
    pub agent_note: &'static str,
    pub agent_note_hint: &'static str,
    pub agent_note_placeholder: &'static str,
}

impl SettingsHabits {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "model" => Some(self.model),
            "permissions" => Some(self.permissions),
            "sound" => Some(self.sound),
            "notifications" => Some(self.notifications),
            "agentNote" => Some(self.agent_note),
            "agentNoteHint" => Some(self.agent_note_hint),
            "agentNotePlaceholder" => Some(self.agent_note_placeholder),
            _ => None,
        }
    }
}

pub struct Board {
    pub title: &'static str,
    pub tabs: &'static str,
    pub add: &'static str,
    pub new_placeholder: &'static str,
    pub create: &'static str,
    pub cancel: &'static str,
    pub bad_name: &'static str,
    pub empty: fn(&str) -> String,
    pub empty_hint: &'static str,
    pub help: &'static str,
    pub help_what: fn(&str) -> String,
    pub help_sessions: &'static str,
    pub help_folder: &'static str,
    pub claude_line: fn(&str) -> String,
    pub edit: &'static str,
    pub edit_hint: &'static str,
    pub view: &'static str,
    pub view_hint: &'static str,
    pub copy: &'static str,
    pub search: &'static str,
    pub searching: &'static str,
    pub no_match: fn(&str) -> String,
    pub hits: fn(f64) -> String,
    pub rename: &'static str,
    pub rename_label: &'static str,
    pub rename_save: &'static str,
    pub taken: fn(&str) -> String,
    pub delete: &'static str,
    pub delete_ask: fn(&str) -> String,
    pub delete_confirm: &'static str,
    pub star: fn(&str) -> String,
    pub unstar: fn(&str) -> String,
    pub changed: fn(&str) -> String,
    pub blank: &'static str,
    pub write: &'static str,
    pub edit_label: fn(&str) -> String,
    pub loading: &'static str,
    pub conflict: &'static str,
}

pub struct Mods {
    pub title: &'static str,
    pub news: &'static str,
    pub rail: &'static str,
    pub pin: &'static str,
    pub unpin: &'static str,
    pub rail_up: &'static str,
    pub rail_down: &'static str,
    pub rail_place: fn(&str, f64, f64) -> String,
    pub rail_pages: &'static str,
    pub rail_hide: &'static str,
    pub rail_more: &'static str,
    pub rail_hidden: fn(&str) -> String,
    pub rail_hidden_later: fn(&str) -> String,
    pub rail_full: fn(f64) -> String,
    pub menu: fn(&str) -> String,
    pub from_computer: &'static str,
    pub unread: &'static str,
    pub remove: &'static str,
    pub remove_title: fn(&str) -> String,
    pub new_heading: &'static str,
    pub create: &'static str,
    pub catalog: ModsCatalog,
    pub call_refused: &'static str,
    pub connect: ModsConnect,
    pub window_label: fn(&str) -> String,
    pub reload: &'static str,
    pub rerun_title: fn(&str) -> String,
    pub reload_title: fn(f64) -> String,
    pub fold: &'static str,
    pub unfold: &'static str,
    pub close: &'static str,
    pub building: fn(Option<&str>) -> String,
    pub building_text: &'static str,
    pub ready: fn(&str) -> String,
    pub show_session: &'static str,
    pub run_question: fn(&str) -> String,
    pub run_text: fn(&str) -> String,
    pub launch_text: fn(&str) -> String,
    pub run: &'static str,
    pub cancel: &'static str,
    pub settings: &'static str,
    pub settings_title: fn(&str) -> String,
    pub settings_view: ModsSettingsView,
    pub openings: ModsOpenings,
    pub shortcuts: ModsShortcuts,
    pub dashboards: ModsDashboards,
}

pub struct ModsCatalog {
    pub another: &'static str,
    pub another_title: fn(&str) -> String,
    pub install: &'static str,
    pub install_title: fn(&str) -> String,
    pub install_named: fn(&str) -> String,
    pub official_title: &'static str,
    pub update: &'static str,
    pub update_title: &'static str,
}

pub struct ModsConnect {
    pub change: &'static str,
    pub keyed: &'static str,
    pub back: &'static str,
    pub accounts: &'static str,
    pub sign_in: fn(&str) -> String,
    pub sign_in_again: fn(&str) -> String,
    pub another: fn(&str) -> String,
    pub which: fn(&str) -> String,
    pub already: &'static str,
    pub beside: &'static str,
    pub command: fn(&str) -> String,
    pub allow: &'static str,
    pub with_key: &'static str,
    pub tick: ModsConnectTick,
    pub title: fn(&str) -> String,
    pub services: ModsConnectServices,
    pub may: ModsConnectMay,
    pub connect: &'static str,
    pub make: &'static str,
    pub kept: &'static str,
    pub kept_here: &'static str,
    pub row: &'static str,
    pub disconnect: &'static str,
    pub disconnected: &'static str,
}

pub struct ModsConnectTick {
    pub sentry: &'static str,
}

impl ModsConnectTick {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "sentry" => Some(self.sentry),
            _ => None,
        }
    }
}

pub struct ModsConnectServices {
    pub jira: &'static str,
    pub linear: &'static str,
    pub sentry: &'static str,
    pub github: &'static str,
    pub gitlab: &'static str,
}

impl ModsConnectServices {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "jira" => Some(self.jira),
            "linear" => Some(self.linear),
            "sentry" => Some(self.sentry),
            "github" => Some(self.github),
            "gitlab" => Some(self.gitlab),
            _ => None,
        }
    }
}

pub struct ModsConnectMay {
    pub jira: fn(&str) -> String,
    pub linear: fn(&str) -> String,
    pub sentry: fn(&str) -> String,
    pub github: fn(&str) -> String,
    pub gitlab: fn(&str) -> String,
}

pub struct ModsSettingsView {
    pub title: fn(&str) -> String,
    pub tabs: ModsSettingsViewTabs,
    pub look: &'static str,
    pub r#where: &'static str,
    pub rail: &'static str,
    pub rail_hint: &'static str,
    pub floating: &'static str,
    pub floating_hint: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub description_placeholder: &'static str,
    pub icon: &'static str,
    pub icon_search: &'static str,
    pub icons: &'static str,
    pub logos: &'static str,
    pub icon_import: &'static str,
    pub icon_picture: &'static str,
    pub icon_none: &'static str,
    pub refresh: &'static str,
    pub refresh_label: &'static str,
    pub pace: fn(f64) -> String,
    pub refresh_hint: fn(f64) -> String,
    pub refresh_never: &'static str,
    pub button: &'static str,
    pub button_reload: &'static str,
    pub button_run: fn(&str) -> String,
    pub button_reload_hint: &'static str,
    pub button_run_hint: &'static str,
    pub env: &'static str,
    pub env_hint: &'static str,
    pub add_variable: &'static str,
    pub env_invalid: &'static str,
    pub edit_with_agent: &'static str,
    pub cancel: &'static str,
    pub save: &'static str,
    pub close: &'static str,
    pub button_pick: &'static str,
}

pub struct ModsSettingsViewTabs {
    pub overview: &'static str,
    pub advanced: &'static str,
}

impl ModsSettingsViewTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "overview" => Some(self.overview),
            "advanced" => Some(self.advanced),
            _ => None,
        }
    }
}

pub struct ModsOpenings {
    pub page: &'static str,
    pub beside: &'static str,
    pub floating: &'static str,
}

impl ModsOpenings {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "page" => Some(self.page),
            "beside" => Some(self.beside),
            "floating" => Some(self.floating),
            _ => None,
        }
    }
}

pub struct ModsShortcuts {
    pub title: &'static str,
    pub menu: &'static str,
    pub add_mod: &'static str,
    pub add: &'static str,
    pub full: fn(f64) -> String,
    pub run: &'static str,
    pub open: &'static str,
    pub started: fn(&str) -> String,
    pub kinds: ModsShortcutsKinds,
    pub pick: ModsShortcutsPick,
    pub none: ModsShortcutsNone,
    pub labels: ModsShortcutsLabels,
    pub add_key: &'static str,
    pub more: fn(f64) -> String,
}

pub struct ModsShortcutsKinds {
    pub pipeline: &'static str,
    pub trigger: &'static str,
    pub command: &'static str,
    pub session: &'static str,
}

impl ModsShortcutsKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pipeline" => Some(self.pipeline),
            "trigger" => Some(self.trigger),
            "command" => Some(self.command),
            "session" => Some(self.session),
            _ => None,
        }
    }
}

pub struct ModsShortcutsPick {
    pub pipeline: &'static str,
    pub trigger: &'static str,
    pub command: &'static str,
    pub session: &'static str,
}

impl ModsShortcutsPick {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pipeline" => Some(self.pipeline),
            "trigger" => Some(self.trigger),
            "command" => Some(self.command),
            "session" => Some(self.session),
            _ => None,
        }
    }
}

pub struct ModsShortcutsNone {
    pub pipeline: &'static str,
    pub trigger: &'static str,
    pub command: &'static str,
    pub session: &'static str,
}

impl ModsShortcutsNone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "pipeline" => Some(self.pipeline),
            "trigger" => Some(self.trigger),
            "command" => Some(self.command),
            "session" => Some(self.session),
            _ => None,
        }
    }
}

pub struct ModsShortcutsLabels {
    pub pipeline: fn(&str) -> String,
    pub trigger: fn(&str) -> String,
    pub command: fn(&str) -> String,
    pub session: fn(&str) -> String,
}

pub struct ModsDashboards {
    pub label: &'static str,
    pub heading: &'static str,
    pub intro: &'static str,
    pub from_computer: &'static str,
    pub first_name: &'static str,
    pub tab_news: fn(&str) -> String,
    pub new_name: fn(f64) -> String,
    pub create: &'static str,
    pub mine: &'static str,
    pub start: &'static str,
    pub open: fn(&str) -> String,
    pub back: &'static str,
    pub edit: &'static str,
    pub done: &'static str,
    pub full_screen: &'static str,
    pub leave_full_screen: &'static str,
    pub rename: &'static str,
    pub name_label: &'static str,
    pub remove: &'static str,
    pub rename_named: fn(&str) -> String,
    pub remove_named: fn(&str) -> String,
    pub remove_question: fn(&str) -> String,
    pub remove_text: &'static str,
    pub add: &'static str,
    pub add_named: fn(&str) -> String,
    pub all_placed: &'static str,
    pub new_mod: &'static str,
    pub all_mods: &'static str,
    pub tile_label: fn(&str) -> String,
    pub take_off: &'static str,
    pub move_before: fn(&str) -> String,
    pub take_off_named: fn(&str) -> String,
    pub resize: &'static str,
    pub empty: &'static str,
    pub empty_text: &'static str,
    pub placed_from_computer: &'static str,
    pub cancel: &'static str,
    pub mod_count: fn(f64) -> String,
    pub to_install: fn(f64) -> String,
    pub start_named: fn(&str) -> String,
    pub start_installing: fn(&str, &str) -> String,
    pub mod_actions: fn(&str) -> String,
    pub open_window: &'static str,
    pub close_window: &'static str,
    pub remove_mod: &'static str,
    pub remove_mod_question: fn(&str) -> String,
    pub remove_mod_text: &'static str,
    pub ask: ModsDashboardsAsk,
    pub change: ModsDashboardsChange,
    pub examples: &'static [ModsDashboardsExamples],
    pub created: fn(&str) -> String,
    pub updated: fn(&str) -> String,
    pub unchanged: &'static str,
    pub failed: &'static str,
    pub prompt: fn(&str) -> String,
    pub change_prompt: fn(&str, &str) -> String,
    pub templates: &'static [ModsDashboardsTemplates],
}

pub struct ModsDashboardsAsk {
    pub title: &'static str,
    pub label: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub follow: &'static str,
    pub asking: &'static str,
    pub see: &'static str,
}

impl ModsDashboardsAsk {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "send" => Some(self.send),
            "busy" => Some(self.busy),
            "follow" => Some(self.follow),
            "asking" => Some(self.asking),
            "see" => Some(self.see),
            _ => None,
        }
    }
}

pub struct ModsDashboardsChange {
    pub title: &'static str,
    pub label: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub follow: &'static str,
    pub asking: &'static str,
    pub see: &'static str,
}

impl ModsDashboardsChange {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "send" => Some(self.send),
            "busy" => Some(self.busy),
            "follow" => Some(self.follow),
            "asking" => Some(self.asking),
            "see" => Some(self.see),
            _ => None,
        }
    }
}

pub struct ModsDashboardsExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct ModsDashboardsTemplates {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
}

pub struct Addons {
    pub tools_title: &'static str,
    pub mods_title: &'static str,
    pub add_server: &'static str,
    pub close: &'static str,
    pub tools: AddonsTools,
    pub panel: AddonsPanel,
    pub server: AddonsServer,
    pub mods: AddonsMods,
}

pub struct AddonsTools {
    pub intro: &'static str,
    pub search: &'static str,
    pub installed: &'static str,
    pub categories: AddonsToolsCategories,
    pub found: &'static str,
    pub found_in: fn(&str) -> String,
    pub give: &'static str,
    pub give_named: fn(&str) -> String,
    pub own: &'static str,
    pub own_remote: &'static str,
    pub own_local: &'static str,
    pub none: fn(&str) -> String,
    pub none_text: &'static str,
    pub map: &'static str,
    pub next: &'static str,
    pub connect_named: fn(&str) -> String,
    pub others: fn(f64) -> String,
    pub connectable: &'static str,
    pub filter: &'static str,
    pub filters: AddonsToolsFilters,
    pub kinds: &'static str,
    pub kind: AddonsToolsKind,
    pub r#use: fn(&str) -> String,
    pub none_on: &'static str,
    pub ask: AddonsToolsAsk,
    pub examples: &'static [AddonsToolsExamples],
    pub install: &'static str,
    pub connect: &'static str,
    pub finish: &'static str,
    pub states: AddonsToolsStates,
}

pub struct AddonsToolsCategories {
    pub code: &'static str,
    pub project: &'static str,
    pub knowledge: &'static str,
    pub product: &'static str,
}

impl AddonsToolsCategories {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "code" => Some(self.code),
            "project" => Some(self.project),
            "knowledge" => Some(self.knowledge),
            "product" => Some(self.product),
            _ => None,
        }
    }
}

pub struct AddonsToolsFilters {
    pub all: &'static str,
    pub on: &'static str,
}

impl AddonsToolsFilters {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "on" => Some(self.on),
            _ => None,
        }
    }
}

pub struct AddonsToolsKind {
    pub all: &'static str,
    pub code: &'static str,
    pub team: &'static str,
    pub product: &'static str,
}

impl AddonsToolsKind {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "code" => Some(self.code),
            "team" => Some(self.team),
            "product" => Some(self.product),
            _ => None,
        }
    }
}

pub struct AddonsToolsAsk {
    pub title: &'static str,
    pub label: &'static str,
    pub send: &'static str,
}

impl AddonsToolsAsk {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "send" => Some(self.send),
            _ => None,
        }
    }
}

pub struct AddonsToolsExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct AddonsToolsStates {
    pub on: &'static str,
    pub local: &'static str,
    pub off: &'static str,
    pub busy: &'static str,
    pub checking: &'static str,
    pub installing: &'static str,
    pub signed_out: &'static str,
    pub failed: &'static str,
    pub some: fn(f64, f64) -> String,
    pub connections: fn(f64) -> String,
}

pub struct AddonsPanel {
    pub logo: AddonsPanelLogo,
    pub site: fn(&str) -> String,
    pub remove: &'static str,
    pub private: fn(&str) -> String,
    pub waiting: &'static str,
    pub cancel: &'static str,
    pub sign_out: &'static str,
    pub sign_out_of: fn(&str) -> String,
    pub sign_in_to: fn(&str) -> String,
    pub retry: &'static str,
    pub problems: AddonsPanelProblems,
    pub accounts: &'static str,
    pub sees: fn(&str, &str) -> String,
    pub later: &'static str,
    pub launch: &'static str,
    pub asks: &'static str,
    pub pick_runner: fn(&str) -> String,
    pub claude_only: &'static str,
    pub only_claude: fn(&str) -> String,
    pub no_claude: fn(&str) -> String,
    pub claude_has_it: fn(&str) -> String,
    pub everyone: &'static str,
    pub connections: &'static str,
    pub connection_name: &'static str,
    pub unnamed: fn(f64) -> String,
    pub another: &'static str,
    pub other_browser: &'static str,
    pub not_opened: &'static str,
    pub rename: fn(&str) -> String,
    pub forget: fn(&str) -> String,
    pub used_by: &'static str,
    pub who_opens: &'static str,
    pub opens: fn(&str) -> String,
    pub none: &'static str,
    pub try_again: &'static str,
    pub signs_elsewhere: fn(&str, &str) -> String,
    pub go_there: fn(&str) -> String,
    pub connection_problems: AddonsPanelConnectionProblems,
    pub own_key: &'static str,
    pub bad_key: fn(&str) -> String,
    pub own_command: &'static str,
    pub start_again: &'static str,
    pub keyed: &'static str,
    pub local: &'static str,
    pub github: AddonsPanelGithub,
}

pub struct AddonsPanelLogo {
    pub change: &'static str,
    pub reset: &'static str,
    pub unreadable: &'static str,
}

impl AddonsPanelLogo {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "change" => Some(self.change),
            "reset" => Some(self.reset),
            "unreadable" => Some(self.unreadable),
            _ => None,
        }
    }
}

pub struct AddonsPanelProblems {
    pub timed_out: &'static str,
    pub refused: &'static str,
    pub no_terminal: &'static str,
    pub no_sign_in: &'static str,
}

impl AddonsPanelProblems {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "timedOut" => Some(self.timed_out),
            "refused" => Some(self.refused),
            "noTerminal" => Some(self.no_terminal),
            "noSignIn" => Some(self.no_sign_in),
            _ => None,
        }
    }
}

pub struct AddonsPanelConnectionProblems {
    pub timed_out: fn() -> String,
    pub refused: fn() -> String,
    pub unknown_app: fn(&str) -> String,
    pub key_needed: fn(&str) -> String,
    pub unreachable: fn(&str) -> String,
}

pub struct AddonsPanelGithub {
    pub turn_on: &'static str,
    pub note: &'static str,
    pub install: &'static str,
    pub other_install: &'static str,
    pub sign_in: &'static str,
    pub r#as: fn(&str) -> String,
    pub turn_off: &'static str,
}

pub struct AddonsServer {
    pub title: &'static str,
    pub intro: &'static str,
    pub command_note: &'static str,
    pub name: &'static str,
    pub name_example: &'static str,
    pub url: &'static str,
    pub url_example: &'static str,
    pub ways: &'static str,
    pub way: AddonsServerWay,
    pub key: &'static str,
    pub key_hint: &'static str,
    pub header: &'static str,
    pub header_hint: &'static str,
    pub bad_header: &'static str,
    pub command: &'static str,
    pub command_example: &'static str,
    pub command_hint: &'static str,
    pub bad_name: &'static str,
    pub reserved: &'static str,
    pub taken: &'static str,
    pub bad_url: &'static str,
    pub add: &'static str,
    pub cancel: &'static str,
}

pub struct AddonsServerWay {
    pub address: &'static str,
    pub command: &'static str,
}

impl AddonsServerWay {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "address" => Some(self.address),
            "command" => Some(self.command),
            _ => None,
        }
    }
}

pub struct AddonsMods {
    pub intro: &'static str,
    pub from_computer: &'static str,
    pub create: &'static str,
    pub create_note: &'static str,
    pub wanted: &'static str,
    pub wanted_example: &'static str,
    pub cancel: &'static str,
    pub mine: &'static str,
    pub ready: &'static str,
    pub search: &'static str,
    pub none_found: fn(&str) -> String,
    pub none_found_text: &'static str,
    pub open: &'static str,
    pub building: &'static str,
    pub unfinished: &'static str,
    pub making: AddonsModsMaking,
    pub fresh: &'static str,
    pub sort: &'static str,
    pub sorts: AddonsModsSorts,
    pub describe: AddonsModsDescribe,
    pub examples: &'static [AddonsModsExamples],
}

pub struct AddonsModsMaking {
    pub steps: &'static [&'static str],
    pub doing: &'static [&'static str],
    pub usual: fn(&str) -> String,
    pub usually: &'static str,
    pub almost: &'static str,
    pub longer: &'static str,
    pub paused: fn(&str) -> String,
    pub stopped: &'static str,
    pub follow: &'static str,
    pub reply: &'static str,
    pub cancel: &'static str,
}

pub struct AddonsModsSorts {
    pub recent: &'static str,
    pub oldest: &'static str,
    pub name: &'static str,
}

impl AddonsModsSorts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "recent" => Some(self.recent),
            "oldest" => Some(self.oldest),
            "name" => Some(self.name),
            _ => None,
        }
    }
}

pub struct AddonsModsDescribe {
    pub title: &'static str,
    pub label: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub follow: &'static str,
    pub asking: &'static str,
    pub see: &'static str,
}

impl AddonsModsDescribe {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "send" => Some(self.send),
            "busy" => Some(self.busy),
            "follow" => Some(self.follow),
            "asking" => Some(self.asking),
            "see" => Some(self.see),
            _ => None,
        }
    }
}

pub struct AddonsModsExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct Automata {
    pub title: &'static str,
    pub tabs: AutomataTabs,
    pub spawned: AutomataSpawned,
    pub run_in: AutomataRunIn,
    pub sections: AutomataSections,
    pub board: AutomataBoard,
    pub room: AutomataRoom,
    pub triggers: AutomataTriggers,
    pub connections: AutomataConnections,
    pub access: AutomataAccess,
    pub forges: AutomataForges,
    pub runs: AutomataRuns,
}

pub struct AutomataTabs {
    pub triggers: &'static str,
    pub runs: &'static str,
    pub connections: &'static str,
    pub access: &'static str,
}

impl AutomataTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "triggers" => Some(self.triggers),
            "runs" => Some(self.runs),
            "connections" => Some(self.connections),
            "access" => Some(self.access),
            _ => None,
        }
    }
}

pub struct AutomataSpawned {
    pub title: &'static str,
    pub hint: &'static str,
    pub options: AutomataSpawnedOptions,
    pub hide_hint: &'static str,
}

pub struct AutomataSpawnedOptions {
    pub close: &'static str,
    pub hide: &'static str,
    pub keep: &'static str,
}

impl AutomataSpawnedOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "close" => Some(self.close),
            "hide" => Some(self.hide),
            "keep" => Some(self.keep),
            _ => None,
        }
    }
}

pub struct AutomataRunIn {
    pub title: &'static str,
    pub options: AutomataRunInOptions,
    pub hints: AutomataRunInHints,
}

pub struct AutomataRunInOptions {
    pub new: &'static str,
    pub worktree: &'static str,
    pub same: &'static str,
}

impl AutomataRunInOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "new" => Some(self.new),
            "worktree" => Some(self.worktree),
            "same" => Some(self.same),
            _ => None,
        }
    }
}

pub struct AutomataRunInHints {
    pub new: &'static str,
    pub worktree: &'static str,
    pub same: &'static str,
}

impl AutomataRunInHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "new" => Some(self.new),
            "worktree" => Some(self.worktree),
            "same" => Some(self.same),
            _ => None,
        }
    }
}

pub struct AutomataSections {
    pub take_out: &'static str,
    pub remove_title: &'static str,
}

impl AutomataSections {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "takeOut" => Some(self.take_out),
            "removeTitle" => Some(self.remove_title),
            _ => None,
        }
    }
}

pub struct AutomataBoard {
    pub note: &'static str,
    pub describe: AutomataBoardDescribe,
    pub views: AutomataBoardViews,
    pub search: &'static str,
    pub found: fn(f64) -> String,
    pub all: &'static str,
    pub by: AutomataBoardBy,
    pub starts: AutomataBoardStarts,
    pub group: AutomataBoardGroup,
    pub see_all: fn(f64) -> String,
    pub new_intro: &'static str,
    pub start: &'static str,
    pub categories: AutomataBoardCategories,
    pub with_tool: fn(&str) -> String,
    pub templates: &'static [AutomataBoardTemplates],
    pub live: &'static str,
    pub since: fn(&str) -> String,
    pub history: AutomataBoardHistory,
    pub all_runs: &'static str,
    pub add: &'static str,
    pub more: &'static str,
    pub day: AutomataBoardDay,
    pub filters: AutomataBoardFilters,
    pub filters_label: &'static str,
    pub r#in: fn(&str) -> String,
    pub never: &'static str,
    pub on_call: &'static str,
    pub watch: AutomataBoardWatch,
    pub editor: AutomataBoardEditor,
    pub days: &'static [&'static str],
    pub no_match: &'static str,
    pub all_paused: &'static str,
    pub all_paused_short: &'static str,
    pub resume_all: &'static str,
    pub pause_all: &'static str,
    pub account: &'static str,
    pub connections: &'static str,
    pub all_runs_intro: &'static str,
    pub close: &'static str,
    pub detail: AutomataBoardDetail,
}

pub struct AutomataBoardDescribe {
    pub title: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub created: fn(&str) -> String,
    pub failed: &'static str,
    pub unchanged: &'static str,
    pub see: &'static str,
    pub asking: &'static str,
    pub follow: &'static str,
    pub examples: &'static [AutomataBoardDescribeExamples],
    pub prompt: fn(&str, &str) -> String,
}

pub struct AutomataBoardDescribeExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct AutomataBoardViews {
    pub list: &'static str,
    pub history: &'static str,
}

impl AutomataBoardViews {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "list" => Some(self.list),
            "history" => Some(self.history),
            _ => None,
        }
    }
}

pub struct AutomataBoardBy {
    pub label: &'static str,
    pub folder: &'static str,
    pub next: &'static str,
    pub name: &'static str,
}

impl AutomataBoardBy {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "label" => Some(self.label),
            "folder" => Some(self.folder),
            "next" => Some(self.next),
            "name" => Some(self.name),
            _ => None,
        }
    }
}

pub struct AutomataBoardStarts {
    pub today: &'static str,
    pub tomorrow: &'static str,
    pub later: &'static str,
    pub on_call: &'static str,
    pub paused: &'static str,
    pub never: &'static str,
}

impl AutomataBoardStarts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "today" => Some(self.today),
            "tomorrow" => Some(self.tomorrow),
            "later" => Some(self.later),
            "onCall" => Some(self.on_call),
            "paused" => Some(self.paused),
            "never" => Some(self.never),
            _ => None,
        }
    }
}

pub struct AutomataBoardGroup {
    pub paused: fn(f64) -> String,
    pub next: &'static str,
}

pub struct AutomataBoardCategories {
    pub all: &'static str,
    pub watch: &'static str,
    pub code: &'static str,
    pub security: &'static str,
    pub team: &'static str,
    pub product: &'static str,
}

impl AutomataBoardCategories {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "watch" => Some(self.watch),
            "code" => Some(self.code),
            "security" => Some(self.security),
            "team" => Some(self.team),
            "product" => Some(self.product),
            _ => None,
        }
    }
}

pub struct AutomataBoardTemplates {
    pub id: &'static str,
    pub category: &'static str,
    pub logo: &'static str,
    pub cron: &'static str,
    pub place: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub when: &'static str,
    pub needs: &'static str,
    pub prompt: &'static str,
}

pub struct AutomataBoardHistory {
    pub all: &'static str,
    pub failed: &'static str,
}

impl AutomataBoardHistory {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "failed" => Some(self.failed),
            _ => None,
        }
    }
}

pub struct AutomataBoardDay {
    pub title: &'static str,
    pub now: &'static str,
    pub hour: fn(f64) -> String,
    pub legend: AutomataBoardDayLegend,
}

pub struct AutomataBoardDayLegend {
    pub ok: &'static str,
    pub capped: &'static str,
    pub bad: &'static str,
    pub ask: &'static str,
    pub live: &'static str,
    pub planned: &'static str,
}

impl AutomataBoardDayLegend {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "ok" => Some(self.ok),
            "capped" => Some(self.capped),
            "bad" => Some(self.bad),
            "ask" => Some(self.ask),
            "live" => Some(self.live),
            "planned" => Some(self.planned),
            _ => None,
        }
    }
}

pub struct AutomataBoardFilters {
    pub all: &'static str,
    pub cron: &'static str,
    pub webhook: &'static str,
    pub paused: &'static str,
    pub check: &'static str,
}

impl AutomataBoardFilters {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "cron" => Some(self.cron),
            "webhook" => Some(self.webhook),
            "paused" => Some(self.paused),
            "check" => Some(self.check),
            _ => None,
        }
    }
}

pub struct AutomataBoardWatch {
    pub title: &'static str,
    pub ask: &'static str,
    pub work: &'static str,
    pub reply: &'static str,
    pub retry: &'static str,
    pub see_run: &'static str,
    pub dismiss_title: &'static str,
    pub dismiss: fn(&str) -> String,
    pub since: fn(&str) -> String,
}

pub struct AutomataBoardEditor {
    pub nexts: &'static str,
    pub untitled: &'static str,
    pub off: fn(f64) -> String,
}

pub struct AutomataBoardDetail {
    pub tabs: AutomataBoardDetailTabs,
    pub open: &'static str,
    pub paused_one: &'static str,
    pub what: &'static str,
    pub settings: &'static str,
    pub run: &'static str,
    pub runs: &'static str,
    pub see_all: &'static str,
    pub see_less: &'static str,
    pub edit: &'static str,
    pub folder: &'static str,
    pub cap: &'static str,
    pub no_cap: &'static str,
    pub notify: &'static str,
    pub notify_none: &'static str,
    pub notify_issue: &'static str,
    pub notify_done: &'static str,
    pub tools: &'static str,
    pub tools_count: fn(f64) -> String,
    pub role: &'static str,
    pub effort: &'static str,
    pub copy_hook: &'static str,
    pub hook_copied: &'static str,
    pub ok_count: fn(f64, f64) -> String,
    pub days: &'static str,
    pub today: &'static str,
    pub launches: &'static str,
    pub session: fn(&str) -> String,
    pub script: &'static str,
    pub condition: &'static str,
    pub a_script: &'static str,
    pub script_hidden: &'static str,
    pub script_working: &'static str,
    pub show_output: &'static str,
    pub hide_output: &'static str,
}

pub struct AutomataBoardDetailTabs {
    pub overview: &'static str,
    pub settings: &'static str,
    pub advanced: &'static str,
}

impl AutomataBoardDetailTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "overview" => Some(self.overview),
            "settings" => Some(self.settings),
            "advanced" => Some(self.advanced),
            _ => None,
        }
    }
}

pub struct AutomataRoom {
    pub empty: &'static str,
    pub empty_text: &'static str,
    pub add: &'static str,
    pub count: fn(f64, f64) -> String,
    pub next: fn(&str, &str) -> String,
    pub no_next: &'static str,
    pub manage: &'static str,
}

pub struct AutomataTriggers {
    pub none: &'static str,
    pub add: &'static str,
    pub off: &'static str,
    pub scheduled: &'static str,
    pub hooked: &'static str,
    pub fold: fn(&str) -> String,
    pub unfold: fn(&str) -> String,
    pub webhook: &'static str,
    pub cron: fn(&str) -> String,
    pub monthly: fn(f64) -> String,
    pub fields: AutomataTriggersFields,
    pub groups: AutomataTriggersGroups,
    pub cancel_new: &'static str,
    pub new_intro: &'static str,
    pub create: &'static str,
    pub errors: AutomataTriggersErrors,
    pub save: &'static str,
    pub saved: &'static str,
    pub run_now: &'static str,
    pub test: &'static str,
    pub test_body: &'static str,
    pub test_body_hint: &'static str,
    pub test_body_default: &'static str,
    pub pause: &'static str,
    pub resume: &'static str,
    pub working: fn(&str) -> String,
    pub working_many: fn(f64) -> String,
    pub asking: fn(&str) -> String,
    pub waiting: &'static str,
    pub paused_short: &'static str,
    pub paused: &'static str,
    pub stop: &'static str,
    pub stop_hint: fn(&str) -> String,
    pub remove: &'static str,
    pub history: AutomataTriggersHistory,
    pub authors: AutomataTriggersAuthors,
    pub field_names: AutomataTriggersFieldNames,
    pub deleted: AutomataTriggersDeleted,
    pub hook_url: &'static str,
    pub hook_title: &'static str,
    pub hook_after_create: &'static str,
    pub hook_saving: &'static str,
    pub hook_hint: &'static str,
    pub hook_script_hint: &'static str,
    pub hook_local_only: &'static str,
    pub hook_go_public: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub runs: &'static str,
    pub no_runs: &'static str,
    pub open_session: &'static str,
    pub seat_why: &'static str,
    pub outcome: AutomataTriggersOutcome,
    pub cancel_queued: &'static str,
    pub source: AutomataTriggersSource,
    pub busy_rule: fn(bool, bool) -> String,
}

pub struct AutomataTriggersFields {
    pub name: &'static str,
    pub name_placeholder: &'static str,
    pub folder: &'static str,
    pub folder_hint: &'static str,
    pub prompt: &'static str,
    pub prompt_placeholder: &'static str,
    pub launches: &'static str,
    pub launches_hint: &'static str,
    pub a_session: &'static str,
    pub a_script: &'static str,
    pub condition: &'static str,
    pub condition_hint: &'static str,
    pub script: &'static str,
    pub script_hint: &'static str,
    pub script_folder: &'static str,
    pub script_folder_hint: &'static str,
    pub give: &'static str,
    pub give_hint: &'static str,
    pub keys_script_hint: &'static str,
    pub task: &'static str,
    pub task_placeholder: &'static str,
    pub kind: &'static str,
    pub cron: &'static str,
    pub webhook: &'static str,
    pub schedule_hint: &'static str,
    pub frequency: &'static str,
    pub at: &'static str,
    pub days: &'static str,
    pub custom_cron: &'static str,
    pub frequencies: AutomataTriggersFieldsFrequencies,
    pub day_names: &'static [&'static str],
    pub no_next: &'static str,
    pub agent: &'static str,
    pub agent_hint: &'static str,
    pub agent_model_hint: &'static str,
    pub role: &'static str,
    pub no_role: &'static str,
    pub role_hint: &'static str,
    pub role_agent_note: &'static str,
    pub model: &'static str,
    pub mode: &'static str,
    pub presets: &'static str,
    pub preset: AutomataTriggersFieldsPreset,
    pub rules: &'static str,
    pub rules_placeholder: &'static str,
    pub keys: &'static str,
    pub keys_save: &'static str,
    pub pick_saved: &'static str,
    pub pick_close: &'static str,
    pub pick_hint: &'static str,
    pub pick_none: &'static str,
    pub pick_replaces: &'static str,
    pub unlink: fn(&str) -> String,
    pub link_problems: AutomataTriggersFieldsLinkProblems,
    pub link_broken: fn(&[String]) -> String,
    pub keys_hint: &'static str,
    pub rules_hint: &'static str,
    pub may_start: &'static str,
    pub may_start_hint: &'static str,
    pub launch_choices: &'static str,
    pub launch_choices_hint: &'static str,
    pub remote: &'static str,
    pub remote_hint: &'static str,
    pub messengers: &'static str,
    pub messengers_hint: &'static str,
    pub notify_done: &'static str,
    pub notify_done_hint: &'static str,
    pub enabled: &'static str,
    pub enabled_hint: &'static str,
    pub effort: &'static str,
    pub effort_default: &'static str,
    pub effort_hint: &'static str,
    pub mode_hint: &'static str,
    pub plugins_off: &'static str,
    pub plugins_off_hint: &'static str,
    pub servers_off: &'static str,
    pub servers_off_hint: &'static str,
    pub claude_md_off: &'static str,
    pub claude_md_off_hint: &'static str,
    pub skills_off: &'static str,
    pub skills_off_hint: &'static str,
    pub tools_off: &'static str,
    pub tools_off_hint: &'static str,
    pub memory_off: &'static str,
    pub memory_off_hint: &'static str,
    pub browser: &'static str,
    pub browser_hint: &'static str,
    pub browser_default: fn(&str) -> String,
    pub browsers: AutomataTriggersFieldsBrowsers,
    pub account_hint: &'static str,
    pub account_default: &'static str,
    pub max_cost: &'static str,
    pub max_cost_hint: &'static str,
    pub max_minutes: &'static str,
    pub max_minutes_hint: &'static str,
    pub at_once: &'static str,
    pub at_once_hint: &'static str,
    pub at_once_above: fn(f64) -> String,
    pub no_cap: &'static str,
    pub catch_up: &'static str,
    pub catch_up_hint: &'static str,
    pub once: &'static str,
    pub once_hint: &'static str,
}

pub struct AutomataTriggersFieldsFrequencies {
    pub hours1: &'static str,
    pub hours3: &'static str,
    pub hours6: &'static str,
    pub daily: &'static str,
    pub days: &'static str,
    pub custom: &'static str,
}

impl AutomataTriggersFieldsFrequencies {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "hours1" => Some(self.hours1),
            "hours3" => Some(self.hours3),
            "hours6" => Some(self.hours6),
            "daily" => Some(self.daily),
            "days" => Some(self.days),
            "custom" => Some(self.custom),
            _ => None,
        }
    }
}

pub struct AutomataTriggersFieldsPreset {
    pub read: &'static str,
    pub edit: &'static str,
    pub test: &'static str,
    pub commit: &'static str,
    pub push: &'static str,
    pub pull_request: &'static str,
}

impl AutomataTriggersFieldsPreset {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "read" => Some(self.read),
            "edit" => Some(self.edit),
            "test" => Some(self.test),
            "commit" => Some(self.commit),
            "push" => Some(self.push),
            "pullRequest" => Some(self.pull_request),
            _ => None,
        }
    }
}

pub struct AutomataTriggersFieldsLinkProblems {
    pub gone: &'static str,
    pub unreadable: &'static str,
    pub other_project: &'static str,
}

impl AutomataTriggersFieldsLinkProblems {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "gone" => Some(self.gone),
            "unreadable" => Some(self.unreadable),
            "otherProject" => Some(self.other_project),
            _ => None,
        }
    }
}

pub struct AutomataTriggersFieldsBrowsers {
    pub shared: &'static str,
    pub chrome: &'static str,
}

impl AutomataTriggersFieldsBrowsers {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "shared" => Some(self.shared),
            "chrome" => Some(self.chrome),
            _ => None,
        }
    }
}

pub struct AutomataTriggersGroups {
    pub what: &'static str,
    pub when: &'static str,
    pub with: &'static str,
    pub start: &'static str,
    pub caps: &'static str,
    pub condition: &'static str,
    pub how: &'static str,
    pub rules: &'static str,
    pub restrict: &'static str,
    pub options: &'static str,
}

impl AutomataTriggersGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "what" => Some(self.what),
            "when" => Some(self.when),
            "with" => Some(self.with),
            "start" => Some(self.start),
            "caps" => Some(self.caps),
            "condition" => Some(self.condition),
            "how" => Some(self.how),
            "rules" => Some(self.rules),
            "restrict" => Some(self.restrict),
            "options" => Some(self.options),
            _ => None,
        }
    }
}

pub struct AutomataTriggersErrors {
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

impl AutomataTriggersErrors {
    /// The text under the key the page reads it with.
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

pub struct AutomataTriggersHistory {
    pub title: &'static str,
    pub hint: &'static str,
    pub replaced_by: fn(&str, &str) -> String,
    pub changed: fn(&str) -> String,
    pub previous_prompt: &'static str,
    pub restore: &'static str,
    pub restore_hint: &'static str,
}

pub struct AutomataTriggersAuthors {
    pub session: fn(&str) -> String,
    pub messenger: fn(&str) -> String,
    pub external: &'static str,
    pub page: &'static str,
    pub restore: &'static str,
}

pub struct AutomataTriggersFieldNames {
    pub name: &'static str,
    pub cwd: &'static str,
    pub prompt: &'static str,
    pub kind: &'static str,
    pub cron: &'static str,
    pub permission_mode: &'static str,
    pub team: &'static str,
    pub model: &'static str,
    pub effort: &'static str,
    pub role: &'static str,
    pub once: &'static str,
    pub script: &'static str,
    pub other: &'static str,
}

impl AutomataTriggersFieldNames {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "name" => Some(self.name),
            "cwd" => Some(self.cwd),
            "prompt" => Some(self.prompt),
            "kind" => Some(self.kind),
            "cron" => Some(self.cron),
            "permissionMode" => Some(self.permission_mode),
            "team" => Some(self.team),
            "model" => Some(self.model),
            "effort" => Some(self.effort),
            "role" => Some(self.role),
            "once" => Some(self.once),
            "script" => Some(self.script),
            "other" => Some(self.other),
            _ => None,
        }
    }
}

pub struct AutomataTriggersDeleted {
    pub title: &'static str,
    pub by: fn(&str, &str) -> String,
    pub restore: &'static str,
    pub restore_hint: fn(&str) -> String,
}

pub struct AutomataTriggersOutcome {
    pub working: &'static str,
    pub asking: &'static str,
    pub done: &'static str,
    pub queued: &'static str,
    pub seat: &'static str,
    pub script: &'static str,
    pub cancelled: &'static str,
    pub skipped: &'static str,
    pub nothing: &'static str,
    pub failed: &'static str,
    pub missed: &'static str,
    pub succeeded: &'static str,
    pub errored: &'static str,
    pub limited: &'static str,
    pub capped: &'static str,
    pub unfinished: &'static str,
}

impl AutomataTriggersOutcome {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "asking" => Some(self.asking),
            "done" => Some(self.done),
            "queued" => Some(self.queued),
            "seat" => Some(self.seat),
            "script" => Some(self.script),
            "cancelled" => Some(self.cancelled),
            "skipped" => Some(self.skipped),
            "nothing" => Some(self.nothing),
            "failed" => Some(self.failed),
            "missed" => Some(self.missed),
            "succeeded" => Some(self.succeeded),
            "errored" => Some(self.errored),
            "limited" => Some(self.limited),
            "capped" => Some(self.capped),
            "unfinished" => Some(self.unfinished),
            _ => None,
        }
    }
}

pub struct AutomataTriggersSource {
    pub cron: &'static str,
    pub webhook: &'static str,
    pub manual: &'static str,
    pub agent: &'static str,
    pub test: &'static str,
    pub catch_up: &'static str,
}

impl AutomataTriggersSource {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "cron" => Some(self.cron),
            "webhook" => Some(self.webhook),
            "manual" => Some(self.manual),
            "agent" => Some(self.agent),
            "test" => Some(self.test),
            "catchUp" => Some(self.catch_up),
            _ => None,
        }
    }
}

pub struct AutomataConnections {
    pub head: &'static str,
    pub title: &'static str,
    pub invite_title: &'static str,
    pub intro: &'static str,
    pub link: fn(&str) -> String,
    pub preview: AutomataConnectionsPreview,
    pub add: &'static str,
    pub services: AutomataConnectionsServices,
    pub slack_app: AutomataConnectionsSlackApp,
    pub app_token: &'static str,
    pub app_token_placeholder: &'static str,
    pub discord_chat: &'static str,
    pub slack_chat: &'static str,
    pub link_short: &'static str,
    pub add_to_server: &'static str,
    pub open_chat: &'static str,
    pub waiting_code: &'static str,
    pub checking: fn(&str) -> String,
    pub next: &'static str,
    pub settings: &'static str,
    pub done_title: fn(&str) -> String,
    pub scan: &'static str,
    pub qr_label: &'static str,
    pub open_here: &'static str,
    pub waiting_phone: &'static str,
    pub name: &'static str,
    pub waiting: &'static str,
    pub linked: &'static str,
    pub problem: &'static str,
    pub by_hand: &'static str,
    pub by_hand_text: fn(Option<&str>) -> String,
    pub linked_text: &'static str,
    pub test: &'static str,
    pub replace_token: &'static str,
    pub problems: AutomataConnectionsProblems,
    pub mark_relayed: &'static str,
    pub mark_relayed_hint: &'static str,
    pub all_sessions: &'static str,
    pub all_sessions_hint: &'static str,
    pub model: &'static str,
    pub model_hint: &'static str,
    pub confirm_title: fn(&str) -> String,
    pub confirm: &'static str,
    pub confirm_remove: &'static str,
    pub errors: AutomataConnectionsErrors,
}

pub struct AutomataConnectionsPreview {
    pub asks: &'static str,
    pub allow: &'static str,
    pub deny: &'static str,
    pub answer: &'static str,
}

impl AutomataConnectionsPreview {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "asks" => Some(self.asks),
            "allow" => Some(self.allow),
            "deny" => Some(self.deny),
            "answer" => Some(self.answer),
            _ => None,
        }
    }
}

pub struct AutomataConnectionsServices {
    pub telegram: AutomataConnectionsServicesTelegram,
    pub discord: AutomataConnectionsServicesDiscord,
    pub slack: AutomataConnectionsServicesSlack,
}

pub struct AutomataConnectionsServicesTelegram {
    pub needs: &'static str,
    pub create: &'static str,
    pub create_text: &'static str,
    pub open: &'static str,
    pub paste: &'static str,
    pub token: &'static str,
    pub token_placeholder: &'static str,
    pub token_hint: &'static str,
    pub link_chat: &'static str,
    pub relink: &'static str,
    pub confirm: &'static str,
    pub wrong_token: &'static str,
    pub not_token: &'static str,
}

impl AutomataConnectionsServicesTelegram {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "needs" => Some(self.needs),
            "create" => Some(self.create),
            "createText" => Some(self.create_text),
            "open" => Some(self.open),
            "paste" => Some(self.paste),
            "token" => Some(self.token),
            "tokenPlaceholder" => Some(self.token_placeholder),
            "tokenHint" => Some(self.token_hint),
            "linkChat" => Some(self.link_chat),
            "relink" => Some(self.relink),
            "confirm" => Some(self.confirm),
            "wrongToken" => Some(self.wrong_token),
            "notToken" => Some(self.not_token),
            _ => None,
        }
    }
}

pub struct AutomataConnectionsServicesDiscord {
    pub needs: &'static str,
    pub create: &'static str,
    pub create_text: &'static str,
    pub open: &'static str,
    pub paste: &'static str,
    pub token: &'static str,
    pub token_placeholder: &'static str,
    pub token_hint: &'static str,
    pub link_chat: &'static str,
    pub relink: &'static str,
    pub confirm: &'static str,
    pub wrong_token: &'static str,
    pub not_token: &'static str,
}

impl AutomataConnectionsServicesDiscord {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "needs" => Some(self.needs),
            "create" => Some(self.create),
            "createText" => Some(self.create_text),
            "open" => Some(self.open),
            "paste" => Some(self.paste),
            "token" => Some(self.token),
            "tokenPlaceholder" => Some(self.token_placeholder),
            "tokenHint" => Some(self.token_hint),
            "linkChat" => Some(self.link_chat),
            "relink" => Some(self.relink),
            "confirm" => Some(self.confirm),
            "wrongToken" => Some(self.wrong_token),
            "notToken" => Some(self.not_token),
            _ => None,
        }
    }
}

pub struct AutomataConnectionsServicesSlack {
    pub needs: &'static str,
    pub create: &'static str,
    pub create_text: &'static str,
    pub open: &'static str,
    pub paste: &'static str,
    pub token: &'static str,
    pub token_placeholder: &'static str,
    pub token_hint: &'static str,
    pub link_chat: &'static str,
    pub relink: &'static str,
    pub confirm: &'static str,
    pub wrong_token: &'static str,
    pub not_token: &'static str,
}

impl AutomataConnectionsServicesSlack {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "needs" => Some(self.needs),
            "create" => Some(self.create),
            "createText" => Some(self.create_text),
            "open" => Some(self.open),
            "paste" => Some(self.paste),
            "token" => Some(self.token),
            "tokenPlaceholder" => Some(self.token_placeholder),
            "tokenHint" => Some(self.token_hint),
            "linkChat" => Some(self.link_chat),
            "relink" => Some(self.relink),
            "confirm" => Some(self.confirm),
            "wrongToken" => Some(self.wrong_token),
            "notToken" => Some(self.not_token),
            _ => None,
        }
    }
}

pub struct AutomataConnectionsSlackApp {
    pub description: &'static str,
    pub command: &'static str,
    pub hint: &'static str,
}

impl AutomataConnectionsSlackApp {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "description" => Some(self.description),
            "command" => Some(self.command),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct AutomataConnectionsProblems {
    pub elsewhere: fn() -> String,
    pub network: fn(&str) -> String,
    pub chat: fn(&str) -> String,
}

pub struct AutomataConnectionsErrors {
    pub app_token: &'static str,
    pub model: &'static str,
    pub too_many: &'static str,
    pub unknown: &'static str,
}

impl AutomataConnectionsErrors {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "appToken" => Some(self.app_token),
            "model" => Some(self.model),
            "tooMany" => Some(self.too_many),
            "unknown" => Some(self.unknown),
            _ => None,
        }
    }
}

pub struct AutomataAccess {
    pub head: &'static str,
    pub intro: &'static str,
    pub title: &'static str,
    pub enable: &'static str,
    pub regenerate: &'static str,
    pub regenerate_hint: &'static str,
    pub disable: &'static str,
    pub connect: &'static str,
    pub secret: &'static str,
    pub url: &'static str,
}

impl AutomataAccess {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "head" => Some(self.head),
            "intro" => Some(self.intro),
            "title" => Some(self.title),
            "enable" => Some(self.enable),
            "regenerate" => Some(self.regenerate),
            "regenerateHint" => Some(self.regenerate_hint),
            "disable" => Some(self.disable),
            "connect" => Some(self.connect),
            "secret" => Some(self.secret),
            "url" => Some(self.url),
            _ => None,
        }
    }
}

pub struct AutomataForges {
    pub title: &'static str,
    pub intro: &'static str,
    pub refresh: &'static str,
    pub names: AutomataForgesNames,
    pub toggle: fn(&str) -> String,
    pub checking: &'static str,
    pub installed: fn(&str, &str) -> String,
    pub account: fn(&str, &str) -> String,
    pub error: fn(&str) -> String,
    pub not_signed_in: AutomataForgesNotSignedIn,
    pub not_installed: &'static str,
    pub install: AutomataForgesInstall,
}

pub struct AutomataForgesNames {
    pub github: &'static str,
    pub gitlab: &'static str,
    pub gitea: &'static str,
}

impl AutomataForgesNames {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "github" => Some(self.github),
            "gitlab" => Some(self.gitlab),
            "gitea" => Some(self.gitea),
            _ => None,
        }
    }
}

pub struct AutomataForgesNotSignedIn {
    pub github: &'static str,
    pub gitlab: &'static str,
    pub gitea: &'static str,
}

impl AutomataForgesNotSignedIn {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "github" => Some(self.github),
            "gitlab" => Some(self.gitlab),
            "gitea" => Some(self.gitea),
            _ => None,
        }
    }
}

pub struct AutomataForgesInstall {
    pub github: &'static str,
    pub gitlab: &'static str,
    pub gitea: &'static str,
}

impl AutomataForgesInstall {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "github" => Some(self.github),
            "gitlab" => Some(self.gitlab),
            "gitea" => Some(self.gitea),
            _ => None,
        }
    }
}

pub struct AutomataRuns {
    pub intro: &'static str,
    pub off: &'static str,
    pub missing: fn(&str) -> String,
    pub running: &'static str,
    pub recent: &'static str,
    pub none: &'static str,
    pub none_running: &'static str,
    pub pick: &'static str,
    pub status: AutomataRunsStatus,
    pub role: &'static str,
    pub no_role: &'static str,
    pub model: fn(&str) -> String,
    pub task: &'static str,
    pub no_task: &'static str,
    pub folder: &'static str,
    pub started: fn(&str) -> String,
    pub lasted: fn(&str) -> String,
    pub subagents: &'static str,
    pub conversation: &'static str,
    pub truncated: &'static str,
    pub no_transcript: &'static str,
}

pub struct AutomataRunsStatus {
    pub running: &'static str,
    pub done: &'static str,
    pub failed: &'static str,
    pub interrupted: &'static str,
}

impl AutomataRunsStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "running" => Some(self.running),
            "done" => Some(self.done),
            "failed" => Some(self.failed),
            "interrupted" => Some(self.interrupted),
            _ => None,
        }
    }
}

pub struct Search {
    pub title: &'static str,
    pub field: &'static str,
    pub placeholder: &'static str,
    pub command_placeholder: &'static str,
    pub filters: SearchFilters,
    pub filters_label: &'static str,
    pub groups: SearchGroups,
    pub launch_pipeline: fn(&str) -> String,
    pub as_request: fn(&str) -> String,
    pub type_request: &'static str,
    pub agents: fn(f64) -> String,
    pub results: &'static str,
    pub you: &'static str,
    pub peer: &'static str,
    pub searching: &'static str,
    pub no_result: fn(&str) -> String,
    pub no_result_hint: &'static str,
    pub no_command: &'static str,
    pub send_to: &'static str,
    pub new_session: &'static str,
    pub more_commands: fn(f64) -> String,
    pub keys: SearchKeys,
    pub states: SearchStates,
    pub actions: SearchActions,
    pub project: SearchProject,
    pub show_in_rail: fn(&str) -> String,
    pub show_in_rail_words: &'static str,
    pub action_words: SearchActionWords,
}

pub struct SearchFilters {
    pub all: &'static str,
    pub session: &'static str,
    pub message: &'static str,
    pub pipeline: &'static str,
    pub command: &'static str,
    pub action: &'static str,
}

impl SearchFilters {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "session" => Some(self.session),
            "message" => Some(self.message),
            "pipeline" => Some(self.pipeline),
            "command" => Some(self.command),
            "action" => Some(self.action),
            _ => None,
        }
    }
}

pub struct SearchGroups {
    pub recent: &'static str,
    pub session: &'static str,
    pub message: &'static str,
    pub pipeline: &'static str,
    pub command: &'static str,
    pub action: &'static str,
    pub setting: &'static str,
}

impl SearchGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "recent" => Some(self.recent),
            "session" => Some(self.session),
            "message" => Some(self.message),
            "pipeline" => Some(self.pipeline),
            "command" => Some(self.command),
            "action" => Some(self.action),
            "setting" => Some(self.setting),
            _ => None,
        }
    }
}

pub struct SearchKeys {
    pub navigate: &'static str,
    pub open: &'static str,
    pub filter: &'static str,
    pub close: &'static str,
    pub complete: &'static str,
}

impl SearchKeys {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "navigate" => Some(self.navigate),
            "open" => Some(self.open),
            "filter" => Some(self.filter),
            "close" => Some(self.close),
            "complete" => Some(self.complete),
            _ => None,
        }
    }
}

pub struct SearchStates {
    pub work: &'static str,
    pub waiting: &'static str,
    pub ready: &'static str,
    pub resting: &'static str,
    pub closed: &'static str,
    pub error: &'static str,
}

impl SearchStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "work" => Some(self.work),
            "waiting" => Some(self.waiting),
            "ready" => Some(self.ready),
            "resting" => Some(self.resting),
            "closed" => Some(self.closed),
            "error" => Some(self.error),
            _ => None,
        }
    }
}

pub struct SearchActions {
    pub new_session: &'static str,
    pub open_file: &'static str,
    pub search_files: &'static str,
    pub tools: &'static str,
    pub mods: &'static str,
    pub pipelines: &'static str,
    pub dashboards: &'static str,
    pub swarm: &'static str,
    pub settings: &'static str,
    pub usage: &'static str,
    pub rewind: &'static str,
    pub board: &'static str,
    pub tidy_windows: &'static str,
    pub automata: &'static str,
    pub recap: &'static str,
    pub new_automaton: &'static str,
    pub shortcuts: &'static str,
    pub terminal: &'static str,
    pub branches: &'static str,
    pub sound_on: &'static str,
    pub sound_off: &'static str,
    pub notifications_on: &'static str,
    pub notifications_off: &'static str,
}

impl SearchActions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "newSession" => Some(self.new_session),
            "openFile" => Some(self.open_file),
            "searchFiles" => Some(self.search_files),
            "tools" => Some(self.tools),
            "mods" => Some(self.mods),
            "pipelines" => Some(self.pipelines),
            "dashboards" => Some(self.dashboards),
            "swarm" => Some(self.swarm),
            "settings" => Some(self.settings),
            "usage" => Some(self.usage),
            "rewind" => Some(self.rewind),
            "board" => Some(self.board),
            "tidyWindows" => Some(self.tidy_windows),
            "automata" => Some(self.automata),
            "recap" => Some(self.recap),
            "newAutomaton" => Some(self.new_automaton),
            "shortcuts" => Some(self.shortcuts),
            "terminal" => Some(self.terminal),
            "branches" => Some(self.branches),
            "soundOn" => Some(self.sound_on),
            "soundOff" => Some(self.sound_off),
            "notificationsOn" => Some(self.notifications_on),
            "notificationsOff" => Some(self.notifications_off),
            _ => None,
        }
    }
}

pub struct SearchProject {
    pub title: &'static str,
    pub modes: SearchProjectModes,
    pub open_file: &'static str,
    pub search_files: &'static str,
    pub files_placeholder: fn(&str) -> String,
    pub text_placeholder: fn(&str) -> String,
    pub searching: &'static str,
    pub too_short: &'static str,
    pub no_file: fn(&str) -> String,
    pub no_text: fn(&str) -> String,
    pub ignored: &'static str,
    pub count: fn(f64, f64, bool) -> String,
    pub line: fn(f64) -> String,
    pub switch_mode: &'static str,
}

pub struct SearchProjectModes {
    pub files: &'static str,
    pub text: &'static str,
}

impl SearchProjectModes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "files" => Some(self.files),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct SearchActionWords {
    pub new_session: &'static str,
    pub open_file: &'static str,
    pub search_files: &'static str,
    pub tools: &'static str,
    pub mods: &'static str,
    pub pipelines: &'static str,
    pub dashboards: &'static str,
    pub swarm: &'static str,
    pub settings: &'static str,
    pub usage: &'static str,
    pub rewind: &'static str,
    pub board: &'static str,
    pub tidy_windows: &'static str,
    pub automata: &'static str,
    pub recap: &'static str,
    pub new_automaton: &'static str,
    pub shortcuts: &'static str,
    pub terminal: &'static str,
    pub branches: &'static str,
    pub sound_on: &'static str,
    pub sound_off: &'static str,
    pub notifications_on: &'static str,
    pub notifications_off: &'static str,
}

impl SearchActionWords {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "newSession" => Some(self.new_session),
            "openFile" => Some(self.open_file),
            "searchFiles" => Some(self.search_files),
            "tools" => Some(self.tools),
            "mods" => Some(self.mods),
            "pipelines" => Some(self.pipelines),
            "dashboards" => Some(self.dashboards),
            "swarm" => Some(self.swarm),
            "settings" => Some(self.settings),
            "usage" => Some(self.usage),
            "rewind" => Some(self.rewind),
            "board" => Some(self.board),
            "tidyWindows" => Some(self.tidy_windows),
            "automata" => Some(self.automata),
            "recap" => Some(self.recap),
            "newAutomaton" => Some(self.new_automaton),
            "shortcuts" => Some(self.shortcuts),
            "terminal" => Some(self.terminal),
            "branches" => Some(self.branches),
            "soundOn" => Some(self.sound_on),
            "soundOff" => Some(self.sound_off),
            "notificationsOn" => Some(self.notifications_on),
            "notificationsOff" => Some(self.notifications_off),
            _ => None,
        }
    }
}

pub struct Usage {
    pub note: &'static str,
    pub refresh: &'static str,
    pub updated: fn(&str) -> String,
    pub scanning: &'static str,
    pub loading: &'static str,
    pub empty: &'static str,
    pub tabs: UsageTabs,
    pub tabs_label: &'static str,
    pub tiles: UsageTiles,
    pub turns: fn(f64) -> String,
    pub rebuilds: UsageRebuilds,
    pub total: &'static str,
    pub chart: UsageChart,
    pub totals: UsageTotals,
    pub parts: UsageParts,
    pub empty_period: &'static str,
    pub by_model: &'static str,
    pub by_project: &'static str,
    pub by_day: &'static str,
    pub no_project: &'static str,
    pub tokens_detail: fn(&str, &str, &str, &str) -> String,
    pub tokens_short: fn(&str) -> String,
    pub unpriced: &'static str,
    pub agents: UsageAgents,
    pub today: &'static str,
    pub yesterday: &'static str,
    pub more: fn(f64) -> String,
    pub rewind: UsageRewind,
}

pub struct UsageTabs {
    pub overview: &'static str,
    pub rewind: &'static str,
}

impl UsageTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "overview" => Some(self.overview),
            "rewind" => Some(self.rewind),
            _ => None,
        }
    }
}

pub struct UsageTiles {
    pub today: &'static str,
    pub week: &'static str,
    pub month: &'static str,
}

impl UsageTiles {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "today" => Some(self.today),
            "week" => Some(self.week),
            "month" => Some(self.month),
            _ => None,
        }
    }
}

pub struct UsageRebuilds {
    pub label: &'static str,
    pub count: fn(f64) -> String,
}

pub struct UsageChart {
    pub others: &'static str,
    pub cost: &'static str,
    pub tokens: &'static str,
    pub cost_hourly: &'static str,
    pub tokens_hourly: &'static str,
    pub over: fn(&str, f64) -> String,
    pub over_hours: fn(&str) -> String,
    pub sessions: fn(f64) -> String,
    pub metric: &'static str,
    pub metrics: UsageChartMetrics,
    pub range: &'static str,
    pub ranges: fn(f64) -> String,
    pub range_hours: &'static str,
    pub label: fn(&str, f64) -> String,
    pub label_hours: fn(&str) -> String,
    pub hour_range: fn(&str, &str) -> String,
}

pub struct UsageChartMetrics {
    pub cost: &'static str,
    pub tokens: &'static str,
}

impl UsageChartMetrics {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "cost" => Some(self.cost),
            "tokens" => Some(self.tokens),
            _ => None,
        }
    }
}

pub struct UsageTotals {
    pub title: &'static str,
    pub processed: &'static str,
    pub cached_input: &'static str,
    pub uncached_input: &'static str,
    pub output: &'static str,
    pub savings: &'static str,
}

impl UsageTotals {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "processed" => Some(self.processed),
            "cachedInput" => Some(self.cached_input),
            "uncachedInput" => Some(self.uncached_input),
            "output" => Some(self.output),
            "savings" => Some(self.savings),
            _ => None,
        }
    }
}

pub struct UsageParts {
    pub title: &'static str,
    pub label: &'static str,
    pub input: &'static str,
    pub cache_write: &'static str,
    pub cache_read: &'static str,
    pub output: &'static str,
}

impl UsageParts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "label" => Some(self.label),
            "input" => Some(self.input),
            "cacheWrite" => Some(self.cache_write),
            "cacheRead" => Some(self.cache_read),
            "output" => Some(self.output),
            _ => None,
        }
    }
}

pub struct UsageAgents {
    pub title: &'static str,
    pub what: &'static str,
    pub no_cost: &'static str,
}

impl UsageAgents {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "what" => Some(self.what),
            "noCost" => Some(self.no_cost),
            _ => None,
        }
    }
}

pub struct UsageRewind {
    pub previous: &'static str,
    pub next: &'static str,
    pub agent_time: &'static str,
    pub agent_time_hint: &'static str,
    pub sessions: &'static str,
    pub sessions_hint: &'static str,
    pub cost: &'static str,
    pub cost_hint: &'static str,
    pub peak: &'static str,
    pub peak_hint: fn(&str) -> String,
    pub top_project: &'static str,
    pub top_project_hint: fn(f64) -> String,
    pub busiest_day: &'static str,
    pub busiest_day_hint: fn(&str) -> String,
    pub none: &'static str,
    pub sessions_by_day: &'static str,
    pub cost_by_day: &'static str,
    pub heatmap: &'static str,
    pub heatmap_label: &'static str,
    pub models: &'static str,
    pub hours: fn(f64, f64) -> String,
}

pub struct Branches {
    pub launcher: BranchesLauncher,
    pub tune: BranchesTune,
    pub pill: fn(&str, &str) -> String,
    pub setting_up: fn(&str) -> String,
    pub icon: fn(&str) -> String,
    pub card: BranchesCard,
    pub local_files: fn(&str) -> String,
    pub switch_off: BranchesSwitchOff,
    pub panel: BranchesPanel,
}

pub struct BranchesLauncher {
    pub busy: fn(&str, f64, &str) -> String,
    pub place: &'static str,
    pub here: &'static str,
    pub here_hint: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
    pub copy_hint: &'static str,
    pub leads: BranchesLauncherLeads,
    pub other_start: &'static str,
    pub already: &'static str,
    pub base: &'static str,
    pub search: &'static str,
    pub groups: BranchesLauncherGroups,
    pub remote: &'static str,
    pub reading: &'static str,
    pub none: &'static str,
    pub dirty: fn(f64) -> String,
    pub tidy: fn(f64, &str) -> String,
    pub tidy_action: &'static str,
}

pub struct BranchesLauncherLeads {
    pub branch: &'static str,
    pub copy: &'static str,
    pub pull: &'static str,
}

impl BranchesLauncherLeads {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "branch" => Some(self.branch),
            "copy" => Some(self.copy),
            "pull" => Some(self.pull),
            _ => None,
        }
    }
}

pub struct BranchesLauncherGroups {
    pub worktrees: &'static str,
    pub branches: &'static str,
    pub pulls: &'static str,
    pub issues: &'static str,
}

impl BranchesLauncherGroups {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "worktrees" => Some(self.worktrees),
            "branches" => Some(self.branches),
            "pulls" => Some(self.pulls),
            "issues" => Some(self.issues),
            _ => None,
        }
    }
}

pub struct BranchesTune {
    pub folder: &'static str,
    pub shared: &'static str,
    pub isolated: &'static str,
    pub shared_title: &'static str,
    pub isolated_title: &'static str,
}

impl BranchesTune {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "folder" => Some(self.folder),
            "shared" => Some(self.shared),
            "isolated" => Some(self.isolated),
            "sharedTitle" => Some(self.shared_title),
            "isolatedTitle" => Some(self.isolated_title),
            _ => None,
        }
    }
}

pub struct BranchesCard {
    pub ready: fn(&str) -> String,
    pub commits: fn(f64) -> String,
    pub files: fn(f64) -> String,
    pub clean: &'static str,
    pub dirty: fn(f64) -> String,
    pub merge: &'static str,
    pub merge_title: fn(&str) -> String,
    pub queue: BranchesCardQueue,
    pub pull_request: &'static str,
    pub pull_request_title: fn(&str) -> String,
    pub more: &'static str,
    pub later: &'static str,
    pub later_title: &'static str,
    pub discard: &'static str,
    pub discard_question: fn(&str) -> String,
    pub discard_text: fn(&str) -> String,
    pub discard_confirm: &'static str,
    pub discarding: &'static str,
    pub desktop: &'static str,
    pub cancel: &'static str,
    pub moved: fn(&str) -> String,
    pub moved_text: fn(&str, Option<f64>) -> String,
    pub merged: fn(&str) -> String,
    pub merged_text: fn(&str, &str) -> String,
    pub discarded: &'static str,
    pub discarded_text: fn(&str, &str) -> String,
    pub kept: &'static str,
    pub kept_text: fn(&str) -> String,
    pub cleaned: &'static str,
    pub cleaned_text: fn(&str, &str) -> String,
    pub failed: &'static str,
    pub problems: BranchesCardProblems,
    pub retry: &'static str,
    pub dismiss: &'static str,
    pub dismiss_title: &'static str,
}

pub struct BranchesCardQueue {
    pub action: &'static str,
    pub action_title: fn(&str) -> String,
    pub title: fn(&str) -> String,
    pub place: fn(f64, f64) -> String,
    pub list: &'static str,
    pub stages: BranchesCardQueueStages,
    pub fixing: BranchesCardQueueFixing,
    pub leave: &'static str,
    pub leave_title: &'static str,
    pub output: &'static str,
    pub here: &'static str,
    pub there: &'static str,
    pub ask: BranchesCardQueueAsk,
}

pub struct BranchesCardQueueStages {
    pub waiting: &'static str,
    pub working: &'static str,
    pub preparing: &'static str,
    pub rebasing: &'static str,
    pub checking: &'static str,
    pub landing: &'static str,
    pub fixing: &'static str,
}

impl BranchesCardQueueStages {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "waiting" => Some(self.waiting),
            "working" => Some(self.working),
            "preparing" => Some(self.preparing),
            "rebasing" => Some(self.rebasing),
            "checking" => Some(self.checking),
            "landing" => Some(self.landing),
            "fixing" => Some(self.fixing),
            _ => None,
        }
    }
}

pub struct BranchesCardQueueFixing {
    pub conflict: &'static str,
    pub red: &'static str,
}

impl BranchesCardQueueFixing {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "conflict" => Some(self.conflict),
            "red" => Some(self.red),
            _ => None,
        }
    }
}

pub struct BranchesCardQueueAsk {
    pub title: &'static str,
    pub text: fn(&str) -> String,
    pub field: &'static str,
    pub found: &'static str,
    pub save: &'static str,
    pub saving: &'static str,
    pub late: &'static str,
    pub elsewhere: &'static str,
    pub close: &'static str,
}

pub struct BranchesCardProblems {
    pub dirty: fn(f64) -> String,
    pub behind: fn(&str) -> String,
    pub overlap: fn(&str, f64) -> String,
    pub elsewhere: fn(&str, &str) -> String,
    pub git: fn(&str) -> String,
    pub stopped: &'static str,
    pub conflict: fn(&str, &str) -> String,
    pub red: fn(f64) -> String,
    pub no_start: fn(f64, &str) -> String,
    pub timed_out: fn(f64, &str) -> String,
    pub no_check: fn(&str) -> String,
}

pub struct BranchesSwitchOff {
    pub title: fn(&str) -> String,
    pub branch: &'static str,
    pub has: fn(f64, f64) -> String,
    pub nothing: &'static str,
    pub merge: &'static str,
    pub merge_text: fn(&str) -> String,
    pub keep: &'static str,
    pub keep_text: &'static str,
    pub keep_folder: &'static str,
    pub keep_folder_text: &'static str,
    pub discard: &'static str,
    pub discard_text: &'static str,
    pub desktop: &'static str,
    pub cancel: &'static str,
}

pub struct BranchesPanel {
    pub title: fn(&str) -> String,
    pub loading: &'static str,
    pub empty: &'static str,
    pub not_repo: &'static str,
    pub list: &'static str,
    pub no_branch: &'static str,
    pub claude: &'static str,
    pub states: BranchesPanelStates,
    pub sessions: BranchesPanelSessions,
    pub ahead: fn(f64) -> String,
    pub rebranched: fn(&str) -> String,
    pub nobody: &'static str,
    pub folders: fn(f64) -> String,
    pub clean: fn(f64) -> String,
    pub lost: fn(f64, f64) -> String,
    pub lost_unknown: &'static str,
    pub failed: fn(&str) -> String,
    pub check: fn(&str) -> String,
    pub locked: &'static str,
    pub in_use: &'static str,
    pub close: &'static str,
}

pub struct BranchesPanelStates {
    pub working: &'static str,
    pub in_use: &'static str,
    pub merged: &'static str,
    pub ahead: fn(f64) -> String,
    pub dirty: &'static str,
    pub local: fn(f64) -> String,
    pub unread: &'static str,
}

pub struct BranchesPanelSessions {
    pub working: &'static str,
    pub ready: &'static str,
    pub resting: &'static str,
    pub off: &'static str,
}

impl BranchesPanelSessions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "ready" => Some(self.ready),
            "resting" => Some(self.resting),
            "off" => Some(self.off),
            _ => None,
        }
    }
}

pub struct Showcase {
    pub whats_new: ShowcaseWhatsNew,
}

pub struct ShowcaseWhatsNew {
    pub title: &'static str,
    pub kicker: fn(&str) -> String,
    pub fresh: &'static str,
    pub history: &'static str,
    pub back: &'static str,
    pub on_git_hub: &'static str,
    pub close: &'static str,
    pub reopen: &'static str,
    pub releases: ShowcaseWhatsNewReleases,
    pub actions: ShowcaseWhatsNewActions,
}

pub struct ShowcaseWhatsNewReleases {
    pub _3_6: ShowcaseWhatsNewReleases36,
}

pub struct ShowcaseWhatsNewReleases36 {
    pub title: &'static str,
    pub items: ShowcaseWhatsNewReleases36Items,
}

pub struct ShowcaseWhatsNewReleases36Items {
    pub swarm: ShowcaseWhatsNewReleases36ItemsSwarm,
    pub keys: ShowcaseWhatsNewReleases36ItemsKeys,
    pub rename: ShowcaseWhatsNewReleases36ItemsRename,
    pub point: ShowcaseWhatsNewReleases36ItemsPoint,
    pub icons: ShowcaseWhatsNewReleases36ItemsIcons,
}

pub struct ShowcaseWhatsNewReleases36ItemsSwarm {
    pub title: &'static str,
    pub text: &'static str,
}

impl ShowcaseWhatsNewReleases36ItemsSwarm {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct ShowcaseWhatsNewReleases36ItemsKeys {
    pub title: &'static str,
    pub text: &'static str,
}

impl ShowcaseWhatsNewReleases36ItemsKeys {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct ShowcaseWhatsNewReleases36ItemsRename {
    pub title: &'static str,
    pub text: &'static str,
}

impl ShowcaseWhatsNewReleases36ItemsRename {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct ShowcaseWhatsNewReleases36ItemsPoint {
    pub title: &'static str,
    pub text: &'static str,
}

impl ShowcaseWhatsNewReleases36ItemsPoint {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct ShowcaseWhatsNewReleases36ItemsIcons {
    pub title: &'static str,
    pub text: &'static str,
}

impl ShowcaseWhatsNewReleases36ItemsIcons {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct ShowcaseWhatsNewActions {
    pub swarm: &'static str,
    pub automata: &'static str,
    pub mods: &'static str,
    pub tools: &'static str,
    pub settings: &'static str,
    pub live_sessions: &'static str,
    pub session_tabs: &'static str,
    pub dashboards: &'static str,
    pub keys: &'static str,
    pub accounts: &'static str,
    pub devices: &'static str,
    pub shortcuts: &'static str,
    pub look: &'static str,
    pub pipelines: &'static str,
    pub connections: &'static str,
    pub notch: &'static str,
    pub memory: &'static str,
}

impl ShowcaseWhatsNewActions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "swarm" => Some(self.swarm),
            "automata" => Some(self.automata),
            "mods" => Some(self.mods),
            "tools" => Some(self.tools),
            "settings" => Some(self.settings),
            "liveSessions" => Some(self.live_sessions),
            "sessionTabs" => Some(self.session_tabs),
            "dashboards" => Some(self.dashboards),
            "keys" => Some(self.keys),
            "accounts" => Some(self.accounts),
            "devices" => Some(self.devices),
            "shortcuts" => Some(self.shortcuts),
            "look" => Some(self.look),
            "pipelines" => Some(self.pipelines),
            "connections" => Some(self.connections),
            "notch" => Some(self.notch),
            "memory" => Some(self.memory),
            _ => None,
        }
    }
}

pub struct Teams {
    pub title: &'static str,
    pub page_note: &'static str,
    pub summary: fn(f64, f64) -> String,
    pub add: &'static str,
    pub none: &'static str,
    pub none_intro: &'static str,
    pub columns: TeamsColumns,
    pub never: &'static str,
    pub states: TeamsStates,
    pub saved: &'static str,
    pub new_team: &'static str,
    pub describe: TeamsDescribe,
    pub settings: &'static str,
    pub name: &'static str,
    pub name_hint: &'static str,
    pub name_placeholder: &'static str,
    pub note: &'static str,
    pub note_placeholder: &'static str,
    pub folder_hint: &'static str,
    pub folder: &'static str,
    pub mode_hint: &'static str,
    pub account: &'static str,
    pub account_hint: &'static str,
    pub account_default: &'static str,
    pub launch_account: &'static str,
    pub mode: &'static str,
    pub lead: &'static str,
    pub lead_name: &'static str,
    pub lead_prompt: &'static str,
    pub lead_prompt_placeholder: &'static str,
    pub add_agent: &'static str,
    pub agent_name: &'static str,
    pub agent_job: &'static str,
    pub agent_job_placeholder: &'static str,
    pub agent_command: &'static str,
    pub agent_command_placeholder: &'static str,
    pub agent_prompt: &'static str,
    pub agent_prompt_placeholder: &'static str,
    pub model: &'static str,
    pub starts: &'static str,
    pub at_launch: &'static str,
    pub after: &'static str,
    pub you: &'static str,
    pub remove_agent: &'static str,
    pub remove: &'static str,
    pub confirm_remove: &'static str,
    pub remove_question: fn(&str) -> String,
    pub remove_text: &'static str,
    pub remove_pauses: fn(f64) -> String,
    pub create: &'static str,
    pub cancel: &'static str,
    pub launch: &'static str,
    pub launch_title: &'static str,
    pub task_placeholder: &'static str,
    pub bar: TeamsBar,
    pub salon: TeamsSalon,
    pub run: TeamsRun,
    pub flow: TeamsFlow,
    pub page: TeamsPage,
    pub templates: &'static [TeamsTemplates],
    pub template_steps: &'static [TeamsTemplateSteps],
    pub live: TeamsLive,
    pub new_agent: fn(f64) -> String,
    pub no_server: &'static str,
    pub errors: TeamsErrors,
    pub views: TeamsViews,
    pub agents: TeamsAgents,
    pub list: TeamsList,
    pub pipes: TeamsPipes,
}

pub struct TeamsColumns {
    pub name: &'static str,
    pub members: &'static str,
    pub last: &'static str,
    pub state: &'static str,
}

impl TeamsColumns {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "name" => Some(self.name),
            "members" => Some(self.members),
            "last" => Some(self.last),
            "state" => Some(self.state),
            _ => None,
        }
    }
}

pub struct TeamsStates {
    pub working: &'static str,
    pub asking: &'static str,
    pub waiting: &'static str,
    pub failed: &'static str,
    pub resting: &'static str,
    pub halted: &'static str,
}

impl TeamsStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "working" => Some(self.working),
            "asking" => Some(self.asking),
            "waiting" => Some(self.waiting),
            "failed" => Some(self.failed),
            "resting" => Some(self.resting),
            "halted" => Some(self.halted),
            _ => None,
        }
    }
}

pub struct TeamsDescribe {
    pub title: &'static str,
    pub make: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub updated: fn(&str) -> String,
    pub created: fn(&str) -> String,
    pub failed: &'static str,
    pub unchanged: &'static str,
    pub see: &'static str,
    pub asking: &'static str,
    pub follow: &'static str,
    pub examples: &'static [TeamsDescribeExamples],
    pub prompt: fn(&str, Option<&str>) -> String,
}

pub struct TeamsDescribeExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct TeamsBar {
    pub back: fn(&str) -> String,
    pub private: &'static str,
}

pub struct TeamsSalon {
    pub show_more: &'static str,
    pub show_less: &'static str,
    pub finished: &'static str,
    pub region: &'static str,
    pub go_label: fn(&str) -> String,
    pub go_title: fn(&str) -> String,
    pub go_from: fn(&str) -> String,
    pub go_task: fn(&str) -> String,
    pub go: fn(&str) -> String,
    pub label: fn(&str) -> String,
    pub working: fn(f64) -> String,
    pub asking: fn(f64) -> String,
    pub failing: fn(f64) -> String,
    pub done: fn(f64, f64) -> String,
    pub more: fn(f64) -> String,
    pub ended: &'static str,
    pub empty: &'static str,
    pub unlocked: &'static str,
    pub starts: fn(&str, f64) -> String,
    pub waits_go: fn(&str) -> String,
    pub waits_for: fn(&str, &str) -> String,
    pub met: fn(&str, &str) -> String,
    pub late: fn(&str, &str) -> String,
    pub part_done: fn(&str, f64) -> String,
    pub typing: fn(&[String]) -> String,
    pub all_done: &'static str,
    pub failed: fn(&str, &str) -> String,
    pub continues: fn(&str) -> String,
    pub too_long: fn(&str) -> String,
    pub interrupted: fn(&str) -> String,
    pub resumed: fn(&str) -> String,
    pub reopened: &'static str,
    pub sent_back: fn(&str, &str) -> String,
    pub returned: fn(&str) -> String,
    pub go_with: fn(&str, &str) -> String,
    pub declined: fn(&str, &str) -> String,
    pub interrupted_title: fn(&str) -> String,
    pub blocked: fn(&str) -> String,
    pub blocked_title: fn(&str) -> String,
    pub answer: fn(&str) -> String,
    pub cut: fn(&str) -> String,
    pub halted: &'static str,
    pub continued: &'static str,
    pub ko: fn(&str, &str) -> String,
    pub ko_taken: fn(&str) -> String,
    pub recruited: fn(&str, f64, &str) -> String,
    pub skipped: fn(&str) -> String,
    pub skip: &'static str,
    pub skip_hint: &'static str,
    pub failed_title: fn(&str) -> String,
    pub ko_worn: fn(f64) -> String,
    pub seat: fn(&str, &str) -> String,
    pub ko_title: fn(&str) -> String,
    pub flow_label: fn(&str) -> String,
    pub ko_holds: fn(&str) -> String,
    pub relaunch: fn(&str) -> String,
    pub reopen: &'static str,
    pub to: fn(&str) -> String,
    pub asks_key: fn(&str) -> String,
    pub requests: &'static str,
    pub request_count: fn(f64, f64) -> String,
    pub previous_request: &'static str,
    pub next_request: &'static str,
    pub asks: fn(&str, bool) -> String,
    pub members: &'static str,
    pub private_sessions: &'static str,
    pub settings: &'static str,
    pub edit_flow: &'static str,
    pub rest_title: &'static str,
    pub switch_off_question: fn(&str) -> String,
    pub switch_off_text: &'static str,
    pub send: &'static str,
    pub mention: &'static str,
}

pub struct TeamsRun {
    pub no_task: &'static str,
    pub waits_go: fn(&str) -> String,
    pub waits_failed: fn(&str) -> String,
    pub answer: &'static str,
    pub conversation: &'static str,
    pub finished: &'static str,
    pub history: &'static str,
    pub none: &'static str,
    pub failed: &'static str,
    pub progress: fn(f64, f64, &str) -> String,
    pub close: &'static str,
    pub launched: fn(&str) -> String,
    pub steps: TeamsRunSteps,
    pub reopen: &'static str,
    pub go: &'static str,
    pub open: &'static str,
    pub stop: &'static str,
    pub stop_hint: &'static str,
    pub r#continue: &'static str,
    pub halted: &'static str,
}

pub struct TeamsRunSteps {
    pub waiting: &'static str,
    pub ready: &'static str,
    pub started: &'static str,
    pub blocked: &'static str,
    pub done: &'static str,
    pub failed: &'static str,
    pub interrupted: &'static str,
}

impl TeamsRunSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "waiting" => Some(self.waiting),
            "ready" => Some(self.ready),
            "started" => Some(self.started),
            "blocked" => Some(self.blocked),
            "done" => Some(self.done),
            "failed" => Some(self.failed),
            "interrupted" => Some(self.interrupted),
            _ => None,
        }
    }
}

pub struct TeamsFlow {
    pub back: &'static str,
    pub starts_when: &'static str,
    pub at_launch: &'static str,
    pub all: &'static str,
    pub any: &'static str,
    pub any_mark: &'static str,
    pub duplicate: &'static str,
    pub remove: &'static str,
    pub zoom_in: &'static str,
    pub zoom_out: &'static str,
    pub empty: &'static str,
    pub unnamed: &'static str,
    pub first_agent: &'static str,
    pub label: &'static str,
    pub start: &'static str,
    pub start_hint: &'static str,
    pub lead: &'static str,
    pub lead_hint: &'static str,
    pub no_job: &'static str,
    pub ask_first: &'static str,
    pub run_settings: &'static str,
    pub runs_on: &'static str,
    pub runs_on_pipeline: &'static str,
    pub folder: &'static str,
    pub waits_go: &'static str,
    pub link_from: &'static str,
    pub link_to: &'static str,
    pub fit: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub unlink: &'static str,
    pub go: &'static str,
    pub relaunch: &'static str,
    pub open: &'static str,
    pub open_of: fn(&str) -> String,
    pub agent: &'static str,
    pub no_agent: &'static str,
    pub no_agent_hint: &'static str,
    pub script: &'static str,
    pub script_hint: &'static str,
    pub no_command: &'static str,
    pub running: &'static str,
    pub open_script: fn(&str) -> String,
    pub agent_option: fn(&str, &str) -> String,
    pub missing_agent: &'static str,
    pub edit_agent: fn(&str) -> String,
    pub pick: &'static str,
    pub search_add: &'static str,
    pub edit_step: &'static str,
    pub remove_link: &'static str,
    pub add_after: &'static str,
    pub insert: &'static str,
    pub pause: &'static str,
    pub pause_hint: &'static str,
    pub pause_default: &'static str,
    pub pause_of: fn(&str) -> String,
    pub pause_edit: &'static str,
    pub pause_before: fn(&str) -> String,
    pub pause_name: &'static str,
    pub pause_note: fn(&str) -> String,
    pub pause_then: fn(&str) -> String,
    pub pause_remove: &'static str,
    pub new_agent: &'static str,
    pub new_agent_hint: &'static str,
    pub model_of: fn(&str) -> String,
    pub command_of: fn(&str, &str) -> String,
    pub wait_title: &'static str,
    pub agents_group: &'static str,
    pub wait_field: &'static str,
    pub wait_none: &'static str,
    pub wait_kinds: TeamsFlowWaitKinds,
    pub wait_short: TeamsFlowWaitShort,
    pub wait_label: &'static str,
    pub wait_hints: TeamsFlowWaitHints,
    pub pr_events: TeamsFlowPrEvents,
    pub pr_name: fn(&str) -> String,
    pub delay_name: fn(f64) -> String,
    pub pr_which: &'static str,
    pub pr_first: &'static str,
    pub pr_all: &'static str,
    pub pr_all_name: fn(&str) -> String,
    pub pr_event: &'static str,
    pub pr_from: &'static str,
    pub pr_repo: &'static str,
    pub pr_repo_placeholder: &'static str,
    pub minutes: &'static str,
    pub wait_notes: TeamsFlowWaitNotes,
    pub recruit: &'static str,
    pub recruit_hint: &'static str,
    pub recruit_full: &'static str,
    pub recruit_most: &'static str,
    pub recruit_models: &'static str,
    pub recruit_models_hint: &'static str,
    pub recruit_models_none: &'static str,
    pub recruit_agent: &'static str,
    pub recruit_note: &'static str,
    pub recruits_card: fn(&str) -> String,
    pub recruits_most: fn(f64) -> String,
    pub recruits_group: fn(f64, &str) -> String,
    pub skipped: &'static str,
    pub wait_remove: &'static str,
    pub finish: &'static str,
    pub finish_choices: TeamsFlowFinishChoices,
    pub finish_notes: TeamsFlowFinishNotes,
    pub limit: &'static str,
    pub limit_none: &'static str,
    pub limit_then: TeamsFlowLimitThen,
    pub limit_after: &'static str,
    pub limit_note: &'static str,
    pub ko_back: &'static str,
    pub ko_back_note: &'static str,
    pub ko_target: &'static str,
    pub ko_pick: &'static str,
    pub ko_unlink: fn(&str) -> String,
    pub ko_option: fn(&str, &str) -> String,
    pub link_refused: TeamsFlowLinkRefused,
    pub ko_in: &'static str,
    pub ok_handle: &'static str,
    pub ko_handle: &'static str,
    pub ko_returns: fn(&str) -> String,
    pub if_ko: &'static str,
    pub paused: &'static str,
    pub paused_hint: &'static str,
    pub waits_on: fn(&str) -> String,
    pub late: &'static str,
    pub on_ko: &'static str,
    pub ko_choices: TeamsFlowKoChoices,
    pub ko_notes: TeamsFlowKoNotes,
    pub ko_marks: TeamsFlowKoMarks,
    pub ok: &'static str,
    pub ko: &'static str,
    pub held: &'static str,
    pub held_by: fn(&str) -> String,
    pub live_states: TeamsFlowLiveStates,
    pub live_ko: fn(&str) -> String,
}

pub struct TeamsFlowWaitKinds {
    pub you: &'static str,
    pub pull_request: &'static str,
    pub delay: &'static str,
    pub lead: &'static str,
}

impl TeamsFlowWaitKinds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "you" => Some(self.you),
            "pullRequest" => Some(self.pull_request),
            "delay" => Some(self.delay),
            "lead" => Some(self.lead),
            _ => None,
        }
    }
}

pub struct TeamsFlowWaitShort {
    pub you: &'static str,
    pub pull_request: &'static str,
    pub delay: &'static str,
    pub lead: &'static str,
}

impl TeamsFlowWaitShort {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "you" => Some(self.you),
            "pullRequest" => Some(self.pull_request),
            "delay" => Some(self.delay),
            "lead" => Some(self.lead),
            _ => None,
        }
    }
}

pub struct TeamsFlowWaitHints {
    pub you: &'static str,
    pub pull_request: &'static str,
    pub delay: &'static str,
    pub lead: &'static str,
}

impl TeamsFlowWaitHints {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "you" => Some(self.you),
            "pullRequest" => Some(self.pull_request),
            "delay" => Some(self.delay),
            "lead" => Some(self.lead),
            _ => None,
        }
    }
}

pub struct TeamsFlowPrEvents {
    pub opened: &'static str,
    pub checks_passed: &'static str,
    pub approved: &'static str,
    pub merged: &'static str,
}

impl TeamsFlowPrEvents {
    /// The text under the key the page reads it with.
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

pub struct TeamsFlowWaitNotes {
    pub you: fn(&str) -> String,
    pub pull_request: fn(&str) -> String,
    pub delay: fn(&str) -> String,
    pub lead: fn(&str) -> String,
}

pub struct TeamsFlowFinishChoices {
    pub turn: &'static str,
    pub verdict: &'static str,
}

impl TeamsFlowFinishChoices {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "turn" => Some(self.turn),
            "verdict" => Some(self.verdict),
            _ => None,
        }
    }
}

pub struct TeamsFlowFinishNotes {
    pub turn: &'static str,
    pub verdict: &'static str,
}

impl TeamsFlowFinishNotes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "turn" => Some(self.turn),
            "verdict" => Some(self.verdict),
            _ => None,
        }
    }
}

pub struct TeamsFlowLimitThen {
    pub notify: &'static str,
    pub halt: &'static str,
}

impl TeamsFlowLimitThen {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "notify" => Some(self.notify),
            "halt" => Some(self.halt),
            _ => None,
        }
    }
}

pub struct TeamsFlowLinkRefused {
    pub self_: &'static str,
    pub place: &'static str,
    pub linked: &'static str,
    pub next: &'static str,
    pub swap: &'static str,
    pub r#loop: &'static str,
    pub ko: &'static str,
}

impl TeamsFlowLinkRefused {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "self" => Some(self.self_),
            "place" => Some(self.place),
            "linked" => Some(self.linked),
            "next" => Some(self.next),
            "swap" => Some(self.swap),
            "loop" => Some(self.r#loop),
            "ko" => Some(self.ko),
            _ => None,
        }
    }
}

pub struct TeamsFlowKoChoices {
    pub halt: &'static str,
    pub lead: &'static str,
    pub r#continue: &'static str,
}

impl TeamsFlowKoChoices {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "halt" => Some(self.halt),
            "lead" => Some(self.lead),
            "continue" => Some(self.r#continue),
            _ => None,
        }
    }
}

pub struct TeamsFlowKoNotes {
    pub halt: &'static str,
    pub lead: &'static str,
    pub r#continue: &'static str,
}

impl TeamsFlowKoNotes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "halt" => Some(self.halt),
            "lead" => Some(self.lead),
            "continue" => Some(self.r#continue),
            _ => None,
        }
    }
}

pub struct TeamsFlowKoMarks {
    pub lead: &'static str,
    pub r#continue: &'static str,
}

impl TeamsFlowKoMarks {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "lead" => Some(self.lead),
            "continue" => Some(self.r#continue),
            _ => None,
        }
    }
}

pub struct TeamsFlowLiveStates {
    pub live: &'static str,
    pub stuck: &'static str,
    pub halted: &'static str,
    pub done: &'static str,
    pub ended: &'static str,
}

impl TeamsFlowLiveStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "live" => Some(self.live),
            "stuck" => Some(self.stuck),
            "halted" => Some(self.halted),
            "done" => Some(self.done),
            "ended" => Some(self.ended),
            _ => None,
        }
    }
}

pub struct TeamsPage {
    pub search: &'static str,
    pub search_agents: &'static str,
    pub none_found: &'static str,
    pub no_agent_found: &'static str,
    pub start: &'static str,
    pub categories: TeamsPageCategories,
    pub needs: fn(&str) -> String,
    pub back: &'static str,
    pub views: TeamsPageViews,
    pub beside: &'static str,
    pub agents: &'static str,
    pub runs: TeamsPageRuns,
    pub draft: &'static str,
}

pub struct TeamsPageCategories {
    pub all: &'static str,
    pub code: &'static str,
    pub product: &'static str,
    pub safety: &'static str,
}

impl TeamsPageCategories {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "all" => Some(self.all),
            "code" => Some(self.code),
            "product" => Some(self.product),
            "safety" => Some(self.safety),
            _ => None,
        }
    }
}

pub struct TeamsPageViews {
    pub flow: &'static str,
    pub runs: &'static str,
}

impl TeamsPageViews {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "flow" => Some(self.flow),
            "runs" => Some(self.runs),
            _ => None,
        }
    }
}

pub struct TeamsPageRuns {
    pub none: &'static str,
    pub search: &'static str,
    pub none_found: &'static str,
    pub now: &'static str,
    pub states: TeamsPageRunsStates,
    pub back: &'static str,
    pub more: &'static str,
    pub end: &'static str,
    pub file: &'static str,
    pub take: &'static str,
    pub says: fn(&str, &str) -> String,
}

pub struct TeamsPageRunsStates {
    pub ask: &'static str,
    pub work: &'static str,
    pub halted: &'static str,
    pub failed: &'static str,
    pub done: &'static str,
}

impl TeamsPageRunsStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "ask" => Some(self.ask),
            "work" => Some(self.work),
            "halted" => Some(self.halted),
            "failed" => Some(self.failed),
            "done" => Some(self.done),
            _ => None,
        }
    }
}

pub struct TeamsTemplates {
    pub id: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub task: &'static str,
    pub needs: &'static str,
    pub lead: &'static str,
}

pub struct TeamsTemplateSteps {
    pub template: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    pub job: &'static str,
    pub prompt: &'static str,
    pub go: &'static str,
    pub after: &'static str,
    pub ko: &'static str,
}

pub struct TeamsLive {
    pub label: &'static str,
    pub waits: &'static str,
    pub publish: &'static str,
    pub go: &'static str,
    pub asks: &'static str,
    pub if_ko: &'static str,
    pub states: TeamsLiveStates,
}

pub struct TeamsLiveStates {
    pub wait: &'static str,
    pub work: &'static str,
    pub ok: &'static str,
    pub ko: &'static str,
    pub go: &'static str,
    pub ask: &'static str,
}

impl TeamsLiveStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "wait" => Some(self.wait),
            "work" => Some(self.work),
            "ok" => Some(self.ok),
            "ko" => Some(self.ko),
            "go" => Some(self.go),
            "ask" => Some(self.ask),
            _ => None,
        }
    }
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
    /// The text under the key the page reads it with.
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

pub struct TeamsViews {
    pub missions: &'static str,
    pub runs: &'static str,
    pub agents: &'static str,
}

impl TeamsViews {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "missions" => Some(self.missions),
            "runs" => Some(self.runs),
            "agents" => Some(self.agents),
            _ => None,
        }
    }
}

pub struct TeamsAgents {
    pub title: &'static str,
    pub describe: TeamsAgentsDescribe,
    pub provided: &'static str,
    pub review: &'static str,
    pub save: &'static str,
    pub ready: &'static str,
    pub templates: &'static [TeamsAgentsTemplates],
    pub summary: fn(f64) -> String,
    pub add: &'static str,
    pub mine: &'static str,
    pub new_name: &'static str,
    pub name: &'static str,
    pub name_hint: &'static str,
    pub role: &'static str,
    pub role_placeholder: &'static str,
    pub prompt: &'static str,
    pub prompt_hint: &'static str,
    pub prompt_placeholder: &'static str,
    pub model: &'static str,
    pub model_hint: &'static str,
    pub skills: &'static str,
    pub skills_hint: &'static str,
    pub skill_placeholder: &'static str,
    pub remove_skill: fn(&str) -> String,
    pub missions: &'static str,
    pub color: &'static str,
    pub duplicate: &'static str,
    pub remove: &'static str,
    pub used_in: fn(&str) -> String,
    pub reset: &'static str,
    pub reset_hint: &'static str,
    pub modified: &'static str,
    pub no_name: &'static str,
}

pub struct TeamsAgentsDescribe {
    pub title: &'static str,
    pub send: &'static str,
    pub busy: &'static str,
    pub created: fn(&str) -> String,
    pub failed: &'static str,
    pub unchanged: &'static str,
    pub see: &'static str,
    pub asking: &'static str,
    pub follow: &'static str,
    pub examples: &'static [TeamsAgentsDescribeExamples],
    pub prompt: fn(&str) -> String,
}

pub struct TeamsAgentsDescribeExamples {
    pub logo: &'static str,
    pub words: &'static str,
}

pub struct TeamsAgentsTemplates {
    pub id: &'static str,
    pub name: &'static str,
    pub role: &'static str,
    pub about: &'static str,
    pub prompt: &'static str,
}

pub struct TeamsList {
    pub you: &'static str,
    pub lead: &'static str,
    pub agents: fn(f64) -> String,
    pub waits_for_you: fn(&str) -> String,
    pub progress: TeamsListProgress,
}

pub struct TeamsListProgress {
    pub permission: fn(&str) -> String,
    pub question: fn(&str) -> String,
    pub go: fn(&str) -> String,
    pub blocked: fn(&str) -> String,
    pub interrupted: fn(&str) -> String,
    pub answer: fn(&str) -> String,
    pub ko: fn(&str) -> String,
    pub failed: fn(&str) -> String,
    pub halted: fn() -> String,
    pub waiting: fn(&str) -> String,
    pub working: fn() -> String,
    pub finished: fn() -> String,
    pub resting: fn() -> String,
}

pub struct TeamsPipes {
    pub live: &'static str,
    pub failed: &'static str,
    pub views: TeamsPipesViews,
    pub account: fn(&str) -> String,
    pub account_default: &'static str,
    pub duplicate: &'static str,
    pub copy_name: fn(&str) -> String,
    pub launch: &'static str,
    pub tabs: TeamsPipesTabs,
    pub account_field: &'static str,
    pub model: &'static str,
    pub model_default: &'static str,
    pub effort: &'static str,
    pub permissions: &'static str,
    pub modes: TeamsPipesModes,
    pub mode_of_pipeline: fn(&str) -> String,
    pub fast: &'static str,
    pub ultracode: &'static str,
    pub launch_note: &'static str,
    pub lead_note: &'static str,
    pub add: TeamsPipesAdd,
    pub takes_over: fn(f64) -> String,
    pub go_word: fn(&str) -> String,
    pub send_back_to: fn(&str) -> String,
    pub no_go: &'static str,
    pub no_go_hint: &'static str,
    pub go: &'static str,
    pub open_session: &'static str,
    pub pipeline: fn(&str) -> String,
    pub edit: &'static str,
    pub progress: fn(f64, f64) -> String,
}

pub struct TeamsPipesViews {
    pub flow: &'static str,
    pub runs: &'static str,
    pub settings: &'static str,
}

impl TeamsPipesViews {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "flow" => Some(self.flow),
            "runs" => Some(self.runs),
            "settings" => Some(self.settings),
            _ => None,
        }
    }
}

pub struct TeamsPipesTabs {
    pub step: &'static str,
    pub run: &'static str,
}

impl TeamsPipesTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "step" => Some(self.step),
            "run" => Some(self.run),
            _ => None,
        }
    }
}

pub struct TeamsPipesModes {
    pub auto: &'static str,
    pub accept_edits: &'static str,
    pub manual: &'static str,
    pub plan: &'static str,
}

impl TeamsPipesModes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "auto" => Some(self.auto),
            "acceptEdits" => Some(self.accept_edits),
            "manual" => Some(self.manual),
            "plan" => Some(self.plan),
            _ => None,
        }
    }
}

pub struct TeamsPipesAdd {
    pub title: &'static str,
    pub after: fn(&str) -> String,
    pub between: fn(&str, &str) -> String,
    pub beside: fn(&str) -> String,
    pub anywhere: &'static str,
    pub search: &'static str,
    pub provided: &'static str,
    pub mine: &'static str,
    pub create: &'static str,
    pub ghost: &'static str,
    pub ghost_hint: &'static str,
}

pub struct Focus {
    pub search_everywhere: &'static str,
    pub quota_short: FocusQuotaShort,
    pub quota_short_hours: fn(f64) -> String,
    pub quota_short_days: fn(f64) -> String,
    pub quota_short_minutes: fn(f64) -> String,
    pub quota_label: fn(&str, f64) -> String,
    pub new_session: &'static str,
    pub resting: fn(f64) -> String,
    pub resting_show: &'static str,
    pub resting_hide: &'static str,
    pub resting_group: &'static str,
    pub give_go: &'static str,
    pub go_on_title: fn(&str) -> String,
    pub more: fn(f64) -> String,
    pub more_title: &'static str,
    pub background: fn(f64) -> String,
    pub background_title: fn(&str) -> String,
    pub folder_title: fn(&str) -> String,
    pub panel_close: &'static str,
    pub panel_expand: &'static str,
    pub panel_reduce: &'static str,
    pub panel_chat: &'static str,
    pub git_open: fn(f64, f64, f64) -> String,
    pub git_close: &'static str,
    pub tools: &'static str,
    pub run: &'static str,
    pub runs: &'static str,
    pub steps: &'static str,
    pub card_acts: &'static str,
    pub card_asks: &'static str,
    pub remote_on: &'static str,
    pub back: &'static str,
    pub tabs: FocusTabs,
    pub shared_browser: &'static str,
    pub other_browser: &'static str,
    pub agent_here: &'static str,
    pub agent_asks: &'static str,
    pub close_tab: fn(&str) -> String,
    pub open_tab: &'static str,
    pub panel_tabs: &'static str,
    pub open_tabs: FocusOpenTabs,
    pub to_finish: &'static str,
    pub to_finish_later: &'static str,
    pub pull_request: &'static str,
    pub checks: FocusChecks,
    pub file_status: FocusFileStatus,
    pub tab_bar: &'static str,
    pub machine_away: fn(&str) -> String,
    pub machine_typing: fn(&str) -> String,
    pub machine_no_chrome: fn(&str) -> String,
    pub machine_dropped: fn(&str) -> String,
}

pub struct FocusQuotaShort {
    pub five_hour: &'static str,
    pub seven_day: &'static str,
    pub seven_day_opus: &'static str,
    pub seven_day_sonnet: &'static str,
    pub seven_day_fable: &'static str,
}

impl FocusQuotaShort {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "five_hour" => Some(self.five_hour),
            "seven_day" => Some(self.seven_day),
            "seven_day_opus" => Some(self.seven_day_opus),
            "seven_day_sonnet" => Some(self.seven_day_sonnet),
            "seven_day_fable" => Some(self.seven_day_fable),
            _ => None,
        }
    }
}

pub struct FocusTabs {
    pub changes: &'static str,
    pub files: &'static str,
    pub browser: &'static str,
    pub simulator: &'static str,
    pub pages: &'static str,
    pub flow: &'static str,
}

impl FocusTabs {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "changes" => Some(self.changes),
            "files" => Some(self.files),
            "browser" => Some(self.browser),
            "simulator" => Some(self.simulator),
            "pages" => Some(self.pages),
            "flow" => Some(self.flow),
            _ => None,
        }
    }
}

pub struct FocusOpenTabs {
    pub label: &'static str,
    pub pages: &'static str,
    pub close_pages: &'static str,
    pub add: fn(&str) -> String,
    pub close: &'static str,
    pub close_one: fn(&str) -> String,
    pub close_menu: &'static str,
    pub close_this: &'static str,
    pub close_others: &'static str,
    pub close_calm: &'static str,
    pub closed: &'static str,
    pub keep: &'static str,
    pub other_window: &'static str,
    pub no_window_room: &'static str,
    pub move_to: &'static str,
    pub window_of: fn(f64, &str) -> String,
    pub move_left: &'static str,
    pub move_right: &'static str,
    pub reopen: &'static str,
    pub preview: &'static str,
    pub more: fn(f64) -> String,
    pub no_room: &'static str,
    pub fold: fn(&str) -> String,
    pub unfold: fn(&str) -> String,
    pub draft: &'static str,
    pub goes_on: fn(&str) -> String,
    pub close_window: &'static str,
    pub none_waiting: &'static str,
}

pub struct FocusChecks {
    pub passing: &'static str,
    pub failing: &'static str,
    pub pending: &'static str,
}

impl FocusChecks {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "passing" => Some(self.passing),
            "failing" => Some(self.failing),
            "pending" => Some(self.pending),
            _ => None,
        }
    }
}

pub struct FocusFileStatus {
    pub modified: &'static str,
    pub added: &'static str,
    pub deleted: &'static str,
    pub outside: &'static str,
}

impl FocusFileStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "modified" => Some(self.modified),
            "added" => Some(self.added),
            "deleted" => Some(self.deleted),
            "outside" => Some(self.outside),
            _ => None,
        }
    }
}

pub struct Git {
    pub tab: &'static str,
    pub title: &'static str,
    pub changes: &'static str,
    pub pull_request: &'static str,
    pub places: &'static str,
    pub into: fn(&str) -> String,
    pub on_base: fn(&str) -> String,
    pub detached: &'static str,
    pub update: &'static str,
    pub update_title: fn(&str, f64) -> String,
    pub updated: fn(&str) -> String,
    pub open: &'static str,
    pub refresh: &'static str,
    pub reading: &'static str,
    pub offline: &'static str,
    pub more: &'static str,
    pub cancel: &'static str,
    pub close: &'static str,
    pub tones: GitTones,
    pub steps: GitSteps,
    pub status: GitStatus,
    pub autopilot: GitAutopilot,
    pub review: GitReview,
    pub work: GitWork,
    pub commit: GitCommit,
    pub create: GitCreate,
    pub connect: GitConnect,
    pub pr: GitPr,
    pub fix: GitFix,
    pub theirs: GitTheirs,
    pub code: GitCode,
}

pub struct GitTones {
    pub bad: &'static str,
    pub warn: &'static str,
    pub good: &'static str,
    pub work: &'static str,
    pub done: &'static str,
    pub idle: &'static str,
}

impl GitTones {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "bad" => Some(self.bad),
            "warn" => Some(self.warn),
            "good" => Some(self.good),
            "work" => Some(self.work),
            "done" => Some(self.done),
            "idle" => Some(self.idle),
            _ => None,
        }
    }
}

pub struct GitSteps {
    pub label: &'static str,
    pub changes: &'static str,
    pub review: &'static str,
    pub pull: &'static str,
    pub feedback: &'static str,
    pub merge: &'static str,
    pub sent: fn(f64) -> String,
    pub picked: fn(f64, f64) -> String,
    pub reviewed: GitStepsReviewed,
    pub green: &'static str,
}

pub struct GitStepsReviewed {
    pub clean: &'static str,
    pub fixed: &'static str,
    pub skipped: &'static str,
}

impl GitStepsReviewed {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "clean" => Some(self.clean),
            "fixed" => Some(self.fixed),
            "skipped" => Some(self.skipped),
            _ => None,
        }
    }
}

pub struct GitStatus {
    pub nothing: &'static [&'static str],
    pub merging: &'static [&'static str],
    pub review: &'static [&'static str],
    pub reviewing: &'static [&'static str],
    pub fixing_review: &'static [&'static str],
    pub pull: &'static [&'static str],
    pub reading: &'static [&'static str],
    pub fix_ready: &'static [&'static str],
    pub pushing: &'static [&'static str],
    pub draft: &'static [&'static str],
    pub merged: &'static [&'static str],
    pub closed: &'static [&'static str],
    pub moved: &'static [&'static str],
    pub conflict: fn(&str) -> Vec<String>,
    pub elsewhere: fn(&str) -> Vec<String>,
    pub committing: &'static [&'static str],
    pub repairing: &'static [&'static str],
    pub opening: &'static [&'static str],
    pub files: fn(f64) -> Vec<String>,
    pub unpushed: fn(f64) -> Vec<String>,
    pub conflicts: fn(f64) -> Vec<String>,
    pub found: fn(f64) -> Vec<String>,
    pub fixing: fn(f64) -> Vec<String>,
    pub decide: fn(f64) -> Vec<String>,
    pub asks: fn(&str) -> Vec<String>,
    pub comments: fn(f64) -> Vec<String>,
    pub red: fn(f64) -> Vec<String>,
    pub checking: fn(f64, f64) -> Vec<String>,
    pub waiting: fn(&[String], &[String]) -> Vec<String>,
    pub ready: fn(&[String]) -> Vec<String>,
    pub stopped: GitStatusStopped,
}

pub struct GitStatusStopped {
    pub attempts: &'static [&'static str],
    pub budget: &'static [&'static str],
    pub moved: &'static [&'static str],
    pub empty: &'static [&'static str],
    pub failed: &'static [&'static str],
}

pub struct GitAutopilot {
    pub name: &'static str,
    pub settings: &'static str,
    pub options: GitAutopilotOptions,
    pub limits: &'static str,
    pub driving: &'static str,
    pub watching: &'static str,
    pub take_over: &'static str,
    pub again: &'static str,
}

pub struct GitAutopilotOptions {
    pub review: &'static str,
    pub checks: &'static str,
    pub comments: &'static str,
    pub conflicts: &'static str,
    pub merge: &'static str,
}

impl GitAutopilotOptions {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "review" => Some(self.review),
            "checks" => Some(self.checks),
            "comments" => Some(self.comments),
            "conflicts" => Some(self.conflicts),
            "merge" => Some(self.merge),
            _ => None,
        }
    }
}

pub struct GitReview {
    pub title: &'static str,
    pub pass: &'static str,
    pub ask: &'static str,
    pub by: fn(&str) -> String,
    pub self_: &'static str,
    pub leave: &'static str,
    pub fix: fn(f64) -> String,
    pub clean: &'static str,
    pub fixed: &'static str,
    pub skipped: &'static str,
}

pub struct GitWork {
    pub look: fn(f64) -> String,
    pub files: fn(f64) -> String,
    pub unpushed: fn(f64) -> String,
    pub merging: &'static str,
    pub conflicts: fn(f64) -> String,
    pub clean: &'static str,
    pub committed: &'static str,
    pub nothing: &'static str,
    pub no_repository: &'static str,
    pub no_repository_text: &'static str,
    pub review: &'static str,
    pub reviewing: &'static str,
    pub points: &'static str,
    pub seen: &'static str,
    pub seen_title: &'static str,
    pub list: &'static str,
    pub count: fn(f64) -> String,
    pub others: &'static str,
    pub by: fn(&str) -> String,
    pub outside: &'static str,
    pub commits: &'static str,
    pub local: &'static str,
    pub tick: fn(&str) -> String,
    pub open_file: fn(&str) -> String,
    pub discard: &'static str,
    pub discarded: fn(&str) -> String,
    pub restore: &'static str,
    pub see_others: fn(f64) -> String,
    pub see_less: &'static str,
    pub hidden: fn(f64) -> String,
    pub ranges: GitWorkRanges,
    pub status: GitWorkStatus,
}

pub struct GitWorkRanges {
    pub label: &'static str,
    pub work: &'static str,
    pub branch: &'static str,
    pub since: &'static str,
    pub commit: &'static str,
}

impl GitWorkRanges {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "label" => Some(self.label),
            "work" => Some(self.work),
            "branch" => Some(self.branch),
            "since" => Some(self.since),
            "commit" => Some(self.commit),
            _ => None,
        }
    }
}

pub struct GitWorkStatus {
    pub modified: &'static str,
    pub added: &'static str,
    pub deleted: &'static str,
    pub conflict: &'static str,
}

impl GitWorkStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "modified" => Some(self.modified),
            "added" => Some(self.added),
            "deleted" => Some(self.deleted),
            "conflict" => Some(self.conflict),
            _ => None,
        }
    }
}

pub struct GitCommit {
    pub tune: &'static str,
    pub branch: &'static str,
    pub message: &'static str,
    pub placeholder: &'static str,
    pub write: &'static str,
    pub writing: &'static str,
    pub write_first: &'static str,
    pub push: &'static str,
    pub only: &'static str,
    pub only_text: &'static str,
    pub open: &'static str,
    pub push_commits: fn(f64) -> String,
    pub from: fn(&[(String, f64)]) -> String,
    pub to_branch: fn(&str, &str) -> String,
    pub on_base: fn(&str) -> String,
    pub merge: fn(&str) -> String,
    pub busy: &'static str,
    pub refused: &'static str,
    pub refused_push: &'static str,
    pub committed_only: &'static str,
    pub catch_up: &'static str,
    pub repair: &'static str,
    pub conflict: fn(&str) -> String,
    pub settle: &'static str,
    pub done: &'static str,
}

pub struct GitCreate {
    pub refused: &'static str,
    pub title: fn(f64) -> String,
    pub lead: fn(&str, &str) -> String,
    pub name: &'static str,
    pub body: &'static str,
    pub body_placeholder: &'static str,
    pub write: &'static str,
    pub draft: &'static str,
    pub go: &'static str,
    pub pushes: fn(f64) -> String,
    pub left: fn(f64) -> String,
    pub on_base: fn(&str) -> String,
    pub nothing: &'static str,
}

pub struct GitConnect {
    pub title: &'static str,
    pub text: &'static str,
    pub missing: &'static str,
    pub sign_in: &'static str,
    pub on: &'static str,
    pub gitlab: GitConnectGitlab,
    pub recheck: &'static str,
    pub checking: &'static str,
}

pub struct GitConnectGitlab {
    pub title: &'static str,
    pub text: &'static str,
    pub missing: &'static str,
    pub on: &'static str,
}

impl GitConnectGitlab {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "missing" => Some(self.missing),
            "on" => Some(self.on),
            _ => None,
        }
    }
}

pub struct GitPr {
    pub stages: GitPrStages,
    pub decide: fn(f64) -> String,
    pub blocks: fn(f64) -> String,
    pub comments: fn(f64) -> String,
    pub asked: fn(&[String]) -> String,
    pub held: &'static str,
    pub green_of: fn(f64, f64) -> String,
    pub red_of: fn(f64, f64) -> String,
    pub reading: &'static str,
    pub failed: &'static str,
    pub description: &'static str,
    pub no_gitea: &'static str,
    pub ask: &'static str,
    pub fix: &'static str,
    pub unsorted: &'static str,
    pub leave: &'static str,
    pub ready: fn(f64) -> String,
    pub done: &'static str,
    pub points: fn(f64) -> String,
    pub checks: &'static str,
    pub reviewers: &'static str,
    pub add_reviewer: &'static str,
    pub add_reviewer_placeholder: &'static str,
    pub review_states: GitPrReviewStates,
    pub check_states: GitPrCheckStates,
    pub triage: fn(f64) -> String,
    pub triage_title: &'static str,
    pub triaging: &'static str,
    pub conflict: fn(&str) -> String,
    pub conflict_text: &'static str,
    pub red_on_base: fn(&str) -> String,
    pub rerun: &'static str,
    pub rerunning: &'static str,
    pub only: &'static str,
    pub line: fn(&str, Option<f64>) -> String,
    pub general: &'static str,
    pub stranger: &'static str,
    pub outdated: &'static str,
    pub choice: &'static str,
    pub chosen: fn(&str) -> String,
    pub reply: &'static str,
    pub reply_placeholder: &'static str,
    pub send: &'static str,
    pub settle: &'static str,
    pub fix_all: fn(f64) -> String,
    pub fix_note: &'static str,
    pub not_here: fn(&str) -> String,
    pub working: fn(f64) -> String,
    pub stop: &'static str,
    pub merge: &'static str,
    pub merge_question: fn(f64) -> String,
    pub methods: GitPrMethods,
    pub method_texts: GitPrMethodTexts,
    pub merge_note: fn(&str, &str) -> String,
    pub subject: &'static str,
    pub message: &'static str,
    pub also: fn(&[String]) -> String,
    pub cannot_merge: &'static str,
    pub catch_up: &'static str,
    pub reopen: &'static str,
    pub no_conflict: fn(&str) -> String,
    pub behind: fn(&str, f64) -> String,
    pub all_green: fn(f64) -> String,
    pub no_checks: &'static str,
    pub review_of: fn(&str) -> String,
    pub settle_conflict: &'static str,
    pub keeps_messages: &'static str,
    pub mark_ready: &'static str,
    pub merged: &'static str,
    pub rest: &'static str,
    pub account: fn(&str) -> String,
}

pub struct GitPrStages {
    pub merged: &'static str,
    pub closed: &'static str,
    pub pushing: &'static str,
    pub fixing: &'static str,
    pub ready: &'static str,
    pub draft: &'static str,
    pub checking: &'static str,
    pub mergeable: &'static str,
}

impl GitPrStages {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "merged" => Some(self.merged),
            "closed" => Some(self.closed),
            "pushing" => Some(self.pushing),
            "fixing" => Some(self.fixing),
            "ready" => Some(self.ready),
            "draft" => Some(self.draft),
            "checking" => Some(self.checking),
            "mergeable" => Some(self.mergeable),
            _ => None,
        }
    }
}

pub struct GitPrReviewStates {
    pub approved: &'static str,
    pub changes_requested: &'static str,
    pub commented: &'static str,
    pub pending: &'static str,
}

impl GitPrReviewStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "approved" => Some(self.approved),
            "changes_requested" => Some(self.changes_requested),
            "commented" => Some(self.commented),
            "pending" => Some(self.pending),
            _ => None,
        }
    }
}

pub struct GitPrCheckStates {
    pub success: &'static str,
    pub failure: &'static str,
    pub pending: &'static str,
    pub skipped: &'static str,
}

impl GitPrCheckStates {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "success" => Some(self.success),
            "failure" => Some(self.failure),
            "pending" => Some(self.pending),
            "skipped" => Some(self.skipped),
            _ => None,
        }
    }
}

pub struct GitPrMethods {
    pub squash: &'static str,
    pub merge: &'static str,
    pub rebase: &'static str,
}

impl GitPrMethods {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "squash" => Some(self.squash),
            "merge" => Some(self.merge),
            "rebase" => Some(self.rebase),
            _ => None,
        }
    }
}

pub struct GitPrMethodTexts {
    pub squash: &'static str,
    pub merge: &'static str,
    pub rebase: &'static str,
}

impl GitPrMethodTexts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "squash" => Some(self.squash),
            "merge" => Some(self.merge),
            "rebase" => Some(self.rebase),
            _ => None,
        }
    }
}

pub struct GitFix {
    pub title: &'static str,
    pub text: &'static str,
    pub left: fn(f64) -> String,
    pub to: fn(&str, &str) -> String,
    pub no_reply: &'static str,
    pub summary: fn(f64, f64, &str) -> String,
    pub push: &'static str,
    pub push_only: &'static str,
    pub reply_only: &'static str,
    pub undo: &'static str,
    pub whole: &'static str,
    pub only: &'static str,
}

pub struct GitTheirs {
    pub by: fn(&str) -> String,
    pub lead: &'static str,
    pub ask: &'static str,
    pub asking: &'static str,
    pub ask_title: &'static str,
    pub points: &'static str,
    pub none: &'static str,
    pub body: &'static str,
    pub body_placeholder: &'static str,
    pub comment: &'static str,
    pub request: &'static str,
    pub approve: &'static str,
    pub comment_text: &'static str,
    pub request_text: &'static str,
    pub approve_text: &'static str,
    pub count: fn(f64, &str) -> String,
    pub sent: &'static str,
}

pub struct GitCode {
    pub back: &'static str,
    pub position: fn(f64, f64) -> String,
    pub previous: &'static str,
    pub next: &'static str,
    pub seen: &'static str,
    pub reading: &'static str,
    pub gone: &'static str,
    pub answer: fn(&str) -> String,
    pub settled: &'static str,
    pub view: &'static str,
    pub split: &'static str,
    pub split_narrow: &'static str,
    pub blanks: &'static str,
    pub only_blanks: &'static str,
}

pub struct Onboarding {
    pub label: &'static str,
    pub count: fn(f64, f64) -> String,
    pub back: &'static str,
    pub next: &'static str,
    pub intro: OnboardingIntro,
    pub check: OnboardingCheck,
    pub apps: OnboardingApps,
    pub folders: OnboardingFolders,
    pub look: OnboardingLook,
    pub work: OnboardingWork,
    pub notify: OnboardingNotify,
    pub launch: OnboardingLaunch,
}

pub struct OnboardingIntro {
    pub name: &'static str,
    pub tagline: &'static str,
    pub skip: &'static str,
}

impl OnboardingIntro {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "name" => Some(self.name),
            "tagline" => Some(self.tagline),
            "skip" => Some(self.skip),
            _ => None,
        }
    }
}

pub struct OnboardingCheck {
    pub title: &'static str,
    pub lead: &'static str,
    pub ready: &'static str,
    pub ready_lead: fn(&str) -> String,
    pub which: &'static str,
    pub which_lead: &'static str,
    pub connect: fn(&str) -> String,
    pub connect_lead: &'static str,
    pub install: &'static str,
    pub install_lead: &'static str,
    pub without: &'static str,
    pub checking: &'static str,
    pub connected: &'static str,
    pub plan: fn(&str) -> String,
    pub signed_out: &'static str,
    pub missing: &'static str,
    pub needs_node: &'static str,
    pub needs: OnboardingCheckNeeds,
    pub after: OnboardingCheckAfter,
    pub terminal: &'static str,
    pub browser: &'static str,
    pub custom_sign_in: &'static str,
    pub sign_in: &'static str,
    pub git_missing: &'static str,
    pub git_why: &'static str,
    pub also_here: &'static str,
    pub add_agent: fn(&str) -> String,
    pub others: &'static str,
    pub claude_only: fn(&str) -> String,
    pub again: &'static str,
    pub copy: &'static str,
    pub copied: &'static str,
}

pub struct OnboardingCheckNeeds {
    pub claude: &'static str,
    pub codex: &'static str,
    pub gemini: &'static str,
    pub kimi: &'static str,
    pub opencode: &'static str,
}

impl OnboardingCheckNeeds {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "claude" => Some(self.claude),
            "codex" => Some(self.codex),
            "gemini" => Some(self.gemini),
            "kimi" => Some(self.kimi),
            "opencode" => Some(self.opencode),
            _ => None,
        }
    }
}

pub struct OnboardingCheckAfter {
    pub claude: &'static str,
    pub codex: &'static str,
    pub gemini: &'static str,
    pub kimi: &'static str,
    pub opencode: &'static str,
}

impl OnboardingCheckAfter {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "claude" => Some(self.claude),
            "codex" => Some(self.codex),
            "gemini" => Some(self.gemini),
            "kimi" => Some(self.kimi),
            "opencode" => Some(self.opencode),
            _ => None,
        }
    }
}

pub struct OnboardingApps {
    pub title: &'static str,
    pub lead: &'static str,
    pub choose: &'static str,
    pub nothing: &'static str,
    pub agents: &'static str,
    pub parts: OnboardingAppsParts,
    pub projects: fn(f64) -> String,
    pub theme: fn(&str) -> String,
    pub servers: fn(f64) -> String,
    pub conversations: fn(f64) -> String,
    pub take: &'static str,
    pub without: &'static str,
    pub rest: &'static str,
}

pub struct OnboardingAppsParts {
    pub projects: &'static str,
    pub theme: &'static str,
    pub servers: &'static str,
    pub conversations: &'static str,
}

impl OnboardingAppsParts {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "projects" => Some(self.projects),
            "theme" => Some(self.theme),
            "servers" => Some(self.servers),
            "conversations" => Some(self.conversations),
            _ => None,
        }
    }
}

pub struct OnboardingFolders {
    pub from_apps: &'static str,
    pub title: &'static str,
    pub lead: &'static str,
    pub searching: &'static str,
    pub projects: fn(f64) -> String,
    pub added: &'static str,
    pub is_default: &'static str,
    pub make_default: &'static str,
    pub add: &'static str,
    pub path_placeholder: &'static str,
    pub browse_failed: &'static str,
    pub locked: &'static str,
    pub need_one: &'static str,
}

pub struct OnboardingLook {
    pub title: &'static str,
    pub lead: &'static str,
    pub from: fn(&str) -> String,
}

pub struct OnboardingWork {
    pub title: &'static str,
    pub lead: &'static str,
    pub recommended: &'static str,
    pub modes: OnboardingWorkModes,
    pub model: &'static str,
    pub model_hint: &'static str,
    pub codex_modes: OnboardingWorkCodexModes,
    pub agent_model_hint: fn(&str) -> String,
    pub agent_default: fn(&str) -> String,
    pub isolate: &'static str,
    pub isolate_hint: &'static str,
}

pub struct OnboardingWorkModes {
    pub manual: OnboardingWorkModesManual,
    pub accept_edits: OnboardingWorkModesAcceptEdits,
    pub auto: OnboardingWorkModesAuto,
}

pub struct OnboardingWorkModesManual {
    pub title: &'static str,
    pub text: &'static str,
}

impl OnboardingWorkModesManual {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct OnboardingWorkModesAcceptEdits {
    pub title: &'static str,
    pub text: &'static str,
}

impl OnboardingWorkModesAcceptEdits {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct OnboardingWorkModesAuto {
    pub title: &'static str,
    pub text: &'static str,
}

impl OnboardingWorkModesAuto {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct OnboardingWorkCodexModes {
    pub manual: &'static str,
    pub auto: &'static str,
}

impl OnboardingWorkCodexModes {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "manual" => Some(self.manual),
            "auto" => Some(self.auto),
            _ => None,
        }
    }
}

pub struct OnboardingNotify {
    pub notifications: &'static str,
    pub notifications_hint: &'static str,
    pub allow: &'static str,
    pub allowed: &'static str,
    pub sound: &'static str,
    pub sound_hint: &'static str,
}

impl OnboardingNotify {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "notifications" => Some(self.notifications),
            "notificationsHint" => Some(self.notifications_hint),
            "allow" => Some(self.allow),
            "allowed" => Some(self.allowed),
            "sound" => Some(self.sound),
            "soundHint" => Some(self.sound_hint),
            _ => None,
        }
    }
}

pub struct OnboardingLaunch {
    pub open: &'static str,
    pub resume: &'static str,
    pub resume_lead: &'static str,
    pub first: &'static str,
    pub first_lead: fn(&str, &str) -> String,
    pub tour: &'static str,
    pub tour_hint: &'static str,
    pub tour_prompt: &'static str,
}

pub struct Recap {
    pub title: &'static str,
    pub nothing_waits: &'static str,
    pub at_work: fn(f64) -> String,
    pub yours: &'static str,
    pub working: &'static str,
    pub ended: &'static str,
    pub upcoming: &'static str,
    pub recent: &'static str,
    pub start: &'static str,
    pub start_note: &'static str,
    pub starts: RecapStarts,
    pub span: fn(&str, &str) -> String,
    pub last_day: &'static str,
    pub close: &'static str,
    pub waiting: fn(f64) -> String,
    pub failed: fn(f64) -> String,
    pub finished: fn(f64) -> String,
    pub blocked: fn(&str) -> String,
    pub recommended: &'static str,
    pub other_answer: &'static str,
    pub reply: &'static str,
    pub reply_to: fn(&str) -> String,
    pub send: &'static str,
    pub done: &'static str,
    pub done_message: &'static str,
    pub open: &'static str,
    pub waits_answer: &'static str,
    pub waits_permission: &'static str,
    pub retry: &'static str,
    pub resume: &'static str,
    pub resume_message: &'static str,
    pub stopped: &'static str,
    pub dismiss: fn(&str) -> String,
    pub mark_all_read: &'static str,
    pub quiet: fn(f64) -> String,
    pub empty: &'static str,
    pub empty_text: &'static str,
}

pub struct RecapStarts {
    pub session: RecapStartsSession,
    pub automaton: RecapStartsAutomaton,
    pub r#mod: RecapStartsMod,
}

pub struct RecapStartsSession {
    pub title: &'static str,
    pub hint: &'static str,
}

impl RecapStartsSession {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct RecapStartsAutomaton {
    pub title: &'static str,
    pub hint: &'static str,
}

impl RecapStartsAutomaton {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct RecapStartsMod {
    pub title: &'static str,
    pub hint: &'static str,
}

impl RecapStartsMod {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "hint" => Some(self.hint),
            _ => None,
        }
    }
}

pub struct Tour {
    pub again: &'static str,
    pub skip: &'static str,
    pub close: &'static str,
    pub next: &'static str,
    pub go: &'static str,
    pub pages: TourPages,
    pub scene: TourScene,
    pub film: TourFilm,
    pub first: TourFirst,
}

pub struct TourPages {
    pub swarm: TourPagesSwarm,
    pub automata: TourPagesAutomata,
    pub pipelines: TourPagesPipelines,
    pub tools: TourPagesTools,
    pub mods: TourPagesMods,
    pub dashboards: TourPagesDashboards,
}

pub struct TourPagesSwarm {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesSwarmSteps],
}

pub struct TourPagesSwarmSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourPagesAutomata {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesAutomataSteps],
}

pub struct TourPagesAutomataSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourPagesPipelines {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesPipelinesSteps],
}

pub struct TourPagesPipelinesSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourPagesTools {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesToolsSteps],
}

pub struct TourPagesToolsSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourPagesMods {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesModsSteps],
}

pub struct TourPagesModsSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourPagesDashboards {
    pub title: &'static str,
    pub note: &'static str,
    pub steps: &'static [TourPagesDashboardsSteps],
}

pub struct TourPagesDashboardsSteps {
    pub title: &'static str,
    pub text: &'static str,
}

pub struct TourScene {
    pub request: &'static str,
    pub ticket: &'static str,
    pub parts: &'static [&'static str],
    pub roles: TourSceneRoles,
    pub pull: &'static str,
    pub checks: &'static [&'static str],
    pub refused: &'static str,
    pub fixes: &'static str,
    pub fixed: &'static str,
    pub delivered: &'static str,
    pub night: &'static [&'static str],
}

pub struct TourSceneRoles {
    pub lead: TourSceneRolesLead,
    pub screen: TourSceneRolesScreen,
    pub server: TourSceneRolesServer,
    pub review: TourSceneRolesReview,
    pub tests: TourSceneRolesTests,
    pub ship: TourSceneRolesShip,
}

pub struct TourSceneRolesLead {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourSceneRolesScreen {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourSceneRolesServer {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourSceneRolesReview {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourSceneRolesTests {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourSceneRolesShip {
    pub name: &'static str,
    pub job: &'static str,
    pub says: &'static [&'static str],
}

pub struct TourFilm {
    pub daily: &'static str,
    pub pull_opens: &'static str,
    pub error_falls: &'static str,
    pub server_calls: &'static str,
    pub triage: &'static str,
    pub on_error: &'static str,
    pub active: &'static str,
    pub asked: &'static str,
    pub when: &'static str,
    pub folder: &'static str,
    pub with_tool: &'static str,
    pub limit: &'static str,
    pub limit_set: &'static str,
    pub ready: &'static str,
    pub crash: &'static str,
    pub crash_times: &'static str,
    pub errors_read: &'static str,
    pub finding: &'static str,
    pub add_test: &'static str,
    pub tests_pass: &'static str,
    pub asks_you: &'static str,
    pub publish: &'static str,
    pub yes: &'static str,
    pub no: &'static str,
    pub online: &'static str,
    pub recap: &'static str,
    pub packages: &'static str,
    pub links: &'static str,
    pub calm_night: &'static str,
    pub calm_note: &'static str,
    pub tickets: &'static str,
    pub connect: &'static str,
    pub connected: &'static str,
    pub ticket_read: &'static str,
    pub design_read: &'static str,
    pub who_uses: &'static str,
    pub no_access: &'static str,
    pub access: &'static str,
    pub wants_to_write: &'static str,
    pub allow: &'static str,
    pub allowed: &'static str,
    pub address: &'static str,
    pub company: &'static str,
    pub looks_for_tools: &'static str,
    pub tools_found: &'static str,
    pub tool_clients: &'static str,
    pub tool_stock: &'static str,
    pub tool_bills: &'static str,
    pub tool_orders: &'static str,
    pub tool_staff: &'static str,
    pub tool_stats: &'static str,
    pub beside_others: &'static str,
    pub reviews_asked: &'static str,
    pub building: &'static str,
    pub reviews: &'static str,
    pub rating: &'static str,
    pub rating_up: &'static str,
    pub just_now: &'static str,
    pub review: &'static str,
    pub answer: &'static str,
    pub send: &'static str,
    pub bigger: &'static str,
    pub reviews_count: &'static str,
    pub review_one: &'static str,
    pub review_two: &'static str,
    pub review_three: &'static str,
    pub review_old: &'static str,
    pub bad_review: &'static str,
    pub fix: &'static str,
    pub fixed: &'static str,
    pub seeking: &'static str,
    pub found: &'static str,
    pub fix_ready: &'static str,
    pub errors: &'static str,
    pub pulls: &'static str,
    pub sales: &'static str,
    pub new_today: &'static str,
    pub to_review: &'static str,
    pub sales_today: &'static str,
    pub morning: &'static str,
    pub release_day: &'static str,
    pub board_asked: &'static str,
    pub new_sale: &'static str,
}

impl TourFilm {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "daily" => Some(self.daily),
            "pullOpens" => Some(self.pull_opens),
            "errorFalls" => Some(self.error_falls),
            "serverCalls" => Some(self.server_calls),
            "triage" => Some(self.triage),
            "onError" => Some(self.on_error),
            "active" => Some(self.active),
            "asked" => Some(self.asked),
            "when" => Some(self.when),
            "folder" => Some(self.folder),
            "withTool" => Some(self.with_tool),
            "limit" => Some(self.limit),
            "limitSet" => Some(self.limit_set),
            "ready" => Some(self.ready),
            "crash" => Some(self.crash),
            "crashTimes" => Some(self.crash_times),
            "errorsRead" => Some(self.errors_read),
            "finding" => Some(self.finding),
            "addTest" => Some(self.add_test),
            "testsPass" => Some(self.tests_pass),
            "asksYou" => Some(self.asks_you),
            "publish" => Some(self.publish),
            "yes" => Some(self.yes),
            "no" => Some(self.no),
            "online" => Some(self.online),
            "recap" => Some(self.recap),
            "packages" => Some(self.packages),
            "links" => Some(self.links),
            "calmNight" => Some(self.calm_night),
            "calmNote" => Some(self.calm_note),
            "tickets" => Some(self.tickets),
            "connect" => Some(self.connect),
            "connected" => Some(self.connected),
            "ticketRead" => Some(self.ticket_read),
            "designRead" => Some(self.design_read),
            "whoUses" => Some(self.who_uses),
            "noAccess" => Some(self.no_access),
            "access" => Some(self.access),
            "wantsToWrite" => Some(self.wants_to_write),
            "allow" => Some(self.allow),
            "allowed" => Some(self.allowed),
            "address" => Some(self.address),
            "company" => Some(self.company),
            "looksForTools" => Some(self.looks_for_tools),
            "toolsFound" => Some(self.tools_found),
            "toolClients" => Some(self.tool_clients),
            "toolStock" => Some(self.tool_stock),
            "toolBills" => Some(self.tool_bills),
            "toolOrders" => Some(self.tool_orders),
            "toolStaff" => Some(self.tool_staff),
            "toolStats" => Some(self.tool_stats),
            "besideOthers" => Some(self.beside_others),
            "reviewsAsked" => Some(self.reviews_asked),
            "building" => Some(self.building),
            "reviews" => Some(self.reviews),
            "rating" => Some(self.rating),
            "ratingUp" => Some(self.rating_up),
            "justNow" => Some(self.just_now),
            "review" => Some(self.review),
            "answer" => Some(self.answer),
            "send" => Some(self.send),
            "bigger" => Some(self.bigger),
            "reviewsCount" => Some(self.reviews_count),
            "reviewOne" => Some(self.review_one),
            "reviewTwo" => Some(self.review_two),
            "reviewThree" => Some(self.review_three),
            "reviewOld" => Some(self.review_old),
            "badReview" => Some(self.bad_review),
            "fix" => Some(self.fix),
            "fixed" => Some(self.fixed),
            "seeking" => Some(self.seeking),
            "found" => Some(self.found),
            "fixReady" => Some(self.fix_ready),
            "errors" => Some(self.errors),
            "pulls" => Some(self.pulls),
            "sales" => Some(self.sales),
            "newToday" => Some(self.new_today),
            "toReview" => Some(self.to_review),
            "salesToday" => Some(self.sales_today),
            "morning" => Some(self.morning),
            "releaseDay" => Some(self.release_day),
            "boardAsked" => Some(self.board_asked),
            "newSale" => Some(self.new_sale),
            _ => None,
        }
    }
}

pub struct TourFirst {
    pub title: &'static str,
    pub count: fn(f64, f64) -> String,
    pub hide: &'static str,
    pub done: &'static str,
    pub over: &'static str,
    pub steps: TourFirstSteps,
}

pub struct TourFirstSteps {
    pub agent: TourFirstStepsAgent,
    pub folder: TourFirstStepsFolder,
    pub tool: TourFirstStepsTool,
    pub pipeline: TourFirstStepsPipeline,
    pub automation: TourFirstStepsAutomation,
    pub phone: TourFirstStepsPhone,
}

pub struct TourFirstStepsAgent {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsAgent {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct TourFirstStepsFolder {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsFolder {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct TourFirstStepsTool {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsTool {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct TourFirstStepsPipeline {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsPipeline {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct TourFirstStepsAutomation {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsAutomation {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct TourFirstStepsPhone {
    pub title: &'static str,
    pub text: &'static str,
}

impl TourFirstStepsPhone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            _ => None,
        }
    }
}

pub struct Computer {
    pub tab: &'static str,
    pub tab_asks: &'static str,
    pub tab_live: &'static str,
    pub off_title: &'static str,
    pub off_text: &'static str,
    pub promises: ComputerPromises,
    pub turn_on: &'static str,
    pub turn_on_at_computer: &'static str,
    pub turn_off: &'static str,
    pub stop: &'static str,
    pub phases: ComputerPhases,
    pub picture: fn(&str) -> String,
    pub no_picture: &'static str,
    pub ready_title: &'static str,
    pub ready_text: &'static str,
    pub waiting: fn(&str) -> String,
    pub waiting_unknown: &'static str,
    pub paused: fn(&str) -> String,
    pub paused_hint: &'static str,
    pub hidden_title: &'static str,
    pub hidden_password: &'static str,
    pub setup_title: &'static str,
    pub setup_text: &'static str,
    pub old_mac_title: &'static str,
    pub old_mac_text: &'static str,
    pub failure_title: &'static str,
    pub open_tab: fn(&str) -> String,
    pub card: ComputerCard,
    pub guide: ComputerGuide,
}

pub struct ComputerPromises {
    pub agree: &'static str,
    pub watch: &'static str,
    pub stop: &'static str,
}

impl ComputerPromises {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "agree" => Some(self.agree),
            "watch" => Some(self.watch),
            "stop" => Some(self.stop),
            _ => None,
        }
    }
}

pub struct ComputerPhases {
    pub off: &'static str,
    pub missing: &'static str,
    pub installing: &'static str,
    pub ready: &'static str,
    pub waiting: &'static str,
    pub acting: &'static str,
    pub paused: &'static str,
    pub asking: &'static str,
}

impl ComputerPhases {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "off" => Some(self.off),
            "missing" => Some(self.missing),
            "installing" => Some(self.installing),
            "ready" => Some(self.ready),
            "waiting" => Some(self.waiting),
            "acting" => Some(self.acting),
            "paused" => Some(self.paused),
            "asking" => Some(self.asking),
            _ => None,
        }
    }
}

pub struct ComputerCard {
    pub ask: ComputerCardAsk,
    pub entered: &'static str,
    pub reasons: ComputerCardReasons,
    pub allow: &'static str,
    pub always: &'static str,
    pub always_hint: &'static str,
    pub allow_once: &'static str,
    pub allow_session: &'static str,
    pub allow_session_hint: fn(&str) -> String,
    pub refuse: &'static str,
    pub at_computer: &'static str,
}

pub struct ComputerCardAsk {
    pub r#use: fn(&str) -> String,
    pub open: fn(&str) -> String,
    pub look: fn(&str) -> String,
    pub r#type: fn(&str, f64) -> String,
    pub press: fn(&str) -> String,
    pub click: ComputerCardAskClick,
    pub double_click: fn(&str) -> String,
    pub scroll: fn(&str) -> String,
}

pub struct ComputerCardAskClick {
    pub left: fn(&str) -> String,
    pub right: fn(&str) -> String,
    pub middle: fn(&str) -> String,
}

pub struct ComputerCardReasons {
    pub new: &'static str,
    pub files: &'static str,
    pub code: &'static str,
    pub passwords: &'static str,
    pub system: &'static str,
    pub terminal: &'static str,
    pub automation: &'static str,
    pub atrium: &'static str,
}

impl ComputerCardReasons {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "new" => Some(self.new),
            "files" => Some(self.files),
            "code" => Some(self.code),
            "passwords" => Some(self.passwords),
            "system" => Some(self.system),
            "terminal" => Some(self.terminal),
            "automation" => Some(self.automation),
            "atrium" => Some(self.atrium),
            _ => None,
        }
    }
}

pub struct ComputerGuide {
    pub title: &'static str,
    pub status: ComputerGuideStatus,
    pub steps: ComputerGuideSteps,
    pub driver: &'static str,
    pub driver_page: &'static str,
    pub install: &'static str,
    pub installing: &'static str,
    pub why: ComputerGuideWhy,
    pub tick: fn(&str) -> String,
    pub all_sessions: &'static str,
    pub all_programs: &'static str,
    pub ask: &'static str,
    pub open: &'static str,
    pub restart_app: &'static str,
    pub restart_terminal: &'static str,
    pub retry: &'static str,
}

pub struct ComputerGuideStatus {
    pub todo: &'static str,
    pub doing: &'static str,
    pub done: &'static str,
}

impl ComputerGuideStatus {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "todo" => Some(self.todo),
            "doing" => Some(self.doing),
            "done" => Some(self.done),
            _ => None,
        }
    }
}

pub struct ComputerGuideSteps {
    pub install: &'static str,
    pub screen: &'static str,
    pub accessibility: &'static str,
}

impl ComputerGuideSteps {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "install" => Some(self.install),
            "screen" => Some(self.screen),
            "accessibility" => Some(self.accessibility),
            _ => None,
        }
    }
}

pub struct ComputerGuideWhy {
    pub screen: &'static str,
    pub accessibility: &'static str,
}

impl ComputerGuideWhy {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "screen" => Some(self.screen),
            "accessibility" => Some(self.accessibility),
            _ => None,
        }
    }
}

pub struct Swarm {
    pub title: &'static str,
    pub label: &'static str,
    pub at_work: fn(f64) -> String,
    pub held: fn(f64, f64) -> String,
    pub waiting: fn(f64) -> String,
    pub asks: &'static str,
    pub failed: &'static str,
    pub sent_back: &'static str,
    pub done: &'static str,
    pub resting: fn(f64) -> String,
    pub at_rest: &'static str,
    pub whole: &'static str,
    pub hide_names: &'static str,
    pub show_names: &'static str,
    pub talk: &'static str,
    pub launch: &'static str,
    pub start: &'static str,
    pub open_session: &'static str,
    pub empty_title: &'static str,
    pub empty_text: &'static str,
}

pub struct Link {
    pub title: &'static str,
    pub intro: &'static str,
    pub name_label: &'static str,
    pub fallback_name: &'static str,
    pub r#continue: &'static str,
    pub sending: &'static str,
    pub check: &'static str,
    pub compare: &'static str,
    pub waiting: &'static str,
    pub linked: &'static str,
    pub reasons: LinkReasons,
    pub none: LinkNone,
    pub paste: LinkPaste,
}

pub struct LinkReasons {
    pub refused: &'static str,
    pub cancelled: &'static str,
    pub expired: &'static str,
    pub full: &'static str,
    pub denied: &'static str,
    pub busy: &'static str,
    pub network: &'static str,
    pub no_crypto: &'static str,
}

impl LinkReasons {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "refused" => Some(self.refused),
            "cancelled" => Some(self.cancelled),
            "expired" => Some(self.expired),
            "full" => Some(self.full),
            "denied" => Some(self.denied),
            "busy" => Some(self.busy),
            "network" => Some(self.network),
            "noCrypto" => Some(self.no_crypto),
            _ => None,
        }
    }
}

pub struct LinkNone {
    pub plain: &'static str,
    pub old: &'static str,
    pub key: &'static str,
    pub how: &'static str,
    pub other_browser: &'static str,
    pub installed: &'static str,
}

impl LinkNone {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "plain" => Some(self.plain),
            "old" => Some(self.old),
            "key" => Some(self.key),
            "how" => Some(self.how),
            "otherBrowser" => Some(self.other_browser),
            "installed" => Some(self.installed),
            _ => None,
        }
    }
}

pub struct LinkPaste {
    pub label: &'static str,
    pub placeholder: &'static str,
    pub invalid: &'static str,
}

impl LinkPaste {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "label" => Some(self.label),
            "placeholder" => Some(self.placeholder),
            "invalid" => Some(self.invalid),
            _ => None,
        }
    }
}

pub struct Offline {
    pub title: &'static str,
    pub text: &'static str,
    pub retry: &'static str,
}

impl Offline {
    /// The text under the key the page reads it with.
    pub fn get(&self, key: &str) -> Option<&'static str> {
        match key {
            "title" => Some(self.title),
            "text" => Some(self.text),
            "retry" => Some(self.retry),
            _ => None,
        }
    }
}
