//! The cases of the page's tests (src/state/*.test.ts), each under its title, and what the piece hears.

use std::collections::BTreeMap;

use jiff::civil::date;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

use super::agents::*;
use super::catalog::*;
use super::keys::*;
use super::logs::*;
use super::notices::*;
use super::setup::*;
use super::spend::*;
use super::star::*;
use super::usage::*;
use super::whats_new::*;
use super::windows::*;
use super::*;
use crate::protocol::{
    AccountApi, AccountInfo, AddedAgent, ApiProvider, ClaudeAccount, ClaudeInfo, CostReport, KeyScope, KeyUse, LogEntry, LogLevel, LogSource, Preferences, StoredKey, Tokens,
    WorkerDetails, WorkerLimit, WorkerSignIn,
};
use crate::rules::providers::{AskMode, ask_modes, provider_order};
use crate::state::State;

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|&each| each.to_owned()).collect()
}

fn status(list: &[(&str, WorkerSignIn)]) -> BTreeMap<String, WorkerSignIn> {
    list.iter().map(|(cli, state)| ((*cli).to_owned(), state.clone())).collect()
}

fn goose() -> AddedAgent {
    AddedAgent { id: "acp-goose".into(), name: "Goose".into(), command: Some("goose acp".to_owned().into()), on: false, model: "big".into() }
}

fn with(agents: Vec<AddedAgent>) -> Preferences {
    Preferences { agents: Some(agents), ..Preferences::default() }
}

fn preferences(value: Value) -> Preferences {
    serde_json::from_value(value).expect("preferences")
}

// Spend

fn account(spent: Option<f64>, uncounted: Option<&[&str]>, budget: f64) -> AccountInfo {
    AccountInfo { api: Some(AccountApi { provider: ApiProvider::Openrouter, budget, ..AccountApi::default() }), spent, uncounted: uncounted.map(words), ..AccountInfo::default() }
}

/// an amount says when it misses some costs, with and without a budget
#[test]
fn an_amount_says_when_it_misses_some_costs() {
    assert_eq!(spent_text(&account(Some(1.5), Some(&["acme/unknown"]), 0.0)), "1,50\u{a0}$ ce mois · des coûts non comptés");
    assert_eq!(spent_text(&account(None, Some(&["acme/unknown"]), 5.0)), "0,00\u{a0}$ ce mois sur 5,00\u{a0}$ · des coûts non comptés");
}

/// an amount that misses nothing reads as before
#[test]
fn an_amount_that_misses_nothing_reads_as_before() {
    assert_eq!(spent_text(&account(Some(1.5), Some(&[]), 0.0)), "1,50\u{a0}$ ce mois");
    assert_eq!(spent_text(&account(None, None, 0.0)), "0,00\u{a0}$ ce mois");
}

/// the account says which models are not counted, and nothing when all are
#[test]
fn the_account_says_which_models_are_not_counted() {
    assert_eq!(
        uncounted_text(&account(None, Some(&["acme/unknown", "acme/other"]), 0.0)).as_deref(),
        Some("Non compté: acme/unknown, acme/other, prix inconnu. Le montant et le budget n'en tiennent pas compte.")
    );
    assert_eq!(uncounted_text(&account(None, Some(&[]), 0.0)), None);
    assert_eq!(uncounted_text(&account(None, None, 0.0)), None);
}

/// a row too narrow for both has the amount and the warning apart
#[test]
fn a_narrow_row_has_the_two_apart() {
    let some = account(Some(1.5), Some(&["acme/unknown"]), 0.0);
    assert_eq!(amount_text(&some), "1,50\u{a0}$ ce mois");
    assert_eq!(uncounted_mark(&some), Some("des coûts non comptés"));
    assert_eq!(uncounted_mark(&account(None, Some(&[]), 0.0)), None);
}

// The agents as accounts

/// lists every agent once, the saved order first and the others after it
#[test]
fn lists_every_agent_once() {
    let order = provider_order(&[], &words(&["gemini", "codex", "gemini"]));
    assert_eq!(order, words(&["gemini", "codex", "claude", "kimi", "opencode"]));
}

/// moves an agent one place, and leaves the order as it is at either end
#[test]
fn moves_an_agent_one_place() {
    let order = provider_order(&[], &words(&["codex", "opencode", "gemini", "claude"]));
    let shown = words(&["codex", "gemini", "claude"]);
    assert_eq!(moved_relay(&order, &shown, "gemini", -1)[..4], words(&["gemini", "opencode", "codex", "claude"]), "over the one not shown");
    assert_eq!(moved_relay(&order, &shown, "codex", -1), order);
    assert_eq!(moved_relay(&order, &shown, "claude", 1), order);
    assert_eq!(moved_relay(&order, &shown, "opencode", 1), order, "one not shown stays");
}

/// starts new sessions on the default agent only while it is signed in
#[test]
fn starts_on_the_default_agent_while_signed_in() {
    let default = |cli: &str| preferences(json!({ "defaultProvider": cli }));
    assert_eq!(agent_default(&default("codex"), &status(&[("codex", WorkerSignIn::Ready)])).as_deref(), Some("codex"));
    assert_eq!(agent_default(&default("codex"), &status(&[("codex", WorkerSignIn::SignedOut)])), None);
    assert_eq!(agent_default(&default("claude"), &status(&[("codex", WorkerSignIn::Ready)])), None);
    assert_eq!(agent_default(&Preferences::default(), &status(&[("codex", WorkerSignIn::Ready)])), None);
}

fn limit(window_minutes: f64, percent: f64, resets_at: f64) -> WorkerLimit {
    WorkerLimit { percent, window_minutes, resets_at }
}

fn details(limits: Vec<WorkerLimit>) -> WorkerDetails {
    WorkerDetails { limits, ..WorkerDetails::default() }
}

/// shows the fullest usage window, one past its reset counting as empty
#[test]
fn shows_the_fullest_window() {
    let both = details(vec![limit(300.0, 80.0, 500.0), limit(10_080.0, 30.0, 5_000.0)]);
    assert_eq!(worker_limit(Some(&both), 1_000.0), Some(both.limits[1].clone()));
    assert_eq!(worker_limit(None, 1_000.0), None);
}

#[test]
fn names_an_agent_as_it_was_given() {
    assert_eq!(agent_name("acp-goose", &with(vec![goose()])), "Goose");
    assert_eq!(agent_name("acp-gone", &Preferences::default()), "Agent perso");
}

// The agents on offer

/// puts those installed and not added first, and says how each stands
#[test]
fn puts_those_installed_first() {
    let offers = agent_offers(&with(vec![goose()]), &status(&[("codex", WorkerSignIn::Ready)]), &words(&["goose", "cline"]), "");
    assert_eq!(offers[0], AgentOffer { cli: "acp-cline".into(), name: "Cline".into(), state: OfferState::Here });
    let state = |cli: &str| offers.iter().find(|offer| offer.cli == cli).map(|offer| offer.state);
    assert_eq!([state("acp-goose"), state("codex"), state("gemini")], [Some(OfferState::Added), Some(OfferState::Added), Some(OfferState::Missing)]);
}

/// shows only a few at first: those installed, none already in the list
#[test]
fn shows_only_a_few_at_first() {
    let few = few_offers(&with(vec![goose()]), &status(&[("codex", WorkerSignIn::Ready)]), &words(&["cline"]));
    assert_eq!(few.len(), FEW_AGENTS);
    assert_eq!(few[0].cli, "acp-cline");
    assert!(few.iter().all(|offer| offer.state != OfferState::Added));
}

/// searches by name, whatever the case
#[test]
fn searches_by_name() {
    let found = agent_offers(&Preferences::default(), &BTreeMap::new(), &[], " COPIL ");
    assert_eq!(found.iter().map(|offer| offer.name.as_str()).collect::<Vec<_>>(), ["GitHub Copilot"]);
}

/// keeps the others when one is added or removed
#[test]
fn keeps_the_others() {
    let added = with_agent(&with(vec![goose()]), "acp-cline", "Cline", "cline --acp");
    let cline = AddedAgent { id: "acp-cline".into(), name: "Cline".into(), command: Some("cline --acp".to_owned().into()), on: true, model: String::new() };
    assert_eq!(added.agents, Some(vec![goose(), cline]));
    let default = Preferences { default_provider: Some("codex".into()), ..added };
    assert_eq!(without_agent(&default, "acp-cline"), with(vec![goose()]));
}

/// gives new sessions back to Claude when the default agent is removed
#[test]
fn gives_new_sessions_back_to_claude() {
    let chosen = Preferences { default_provider: Some("acp-goose".into()), ..with(vec![goose()]) };
    assert_eq!(without_agent(&chosen, "acp-goose"), Preferences { default_provider: Some("claude".into()), ..with(vec![]) });
}

/// gives each command of the user’s own an id of its own
#[test]
fn gives_each_own_command_an_id() {
    assert_eq!(own_agent_id(&Preferences::default()), "acp-own-1");
    assert_eq!(own_agent_id(&with(vec![AddedAgent { id: "acp-own-1".into(), ..goose() }])), "acp-own-2");
}

#[test]
fn reads_every_agent_of_the_shipped_catalog() {
    let written = include_str!("../../../../../shared/agent-catalog-data.json").lines().filter(|line| line.starts_with("  {")).count();
    assert!(written > 20);
    assert_eq!(catalog().len(), written);
}

// Usage windows

/// uses the words Claude's windows use for five hours and the week, else its hours or days
#[test]
fn names_a_window_from_its_length() {
    crate::words::follow(Some("en"));
    let names = [300.0, 10_080.0, 60.0, 480.0, 1440.0, 43_200.0, 45.0, 1.0].map(limit_window_name);
    assert_eq!(names, ["5 hours", "7 days", "1 hour", "8 hours", "1 day", "30 days", "45 minutes", "1 minute"]);
}

/// shortens a window for a ring
#[test]
fn shortens_a_window() {
    crate::words::follow(Some("en"));
    assert_eq!([300.0, 10_080.0, 120.0, 20_160.0, 30.0].map(limit_window_short), ["5 h", "7 d", "2 h", "14 d", "30 min"]);
}

/// shows a window whose reset has passed as empty
#[test]
fn empties_a_window_past_its_reset() {
    let live = live_limits(&[limit(300.0, 80.0, 999.0), limit(10_080.0, 40.0, 1_001.0)], 1_000.0);
    assert_eq!(live.iter().map(|window| window.percent).collect::<Vec<_>>(), [0.0, 40.0]);
}

fn three_agents() -> BTreeMap<String, WorkerDetails> {
    let window = |minutes| limit(minutes, 10.0, 1.0);
    [("codex", vec![window(300.0), window(10_080.0)]), ("gemini", vec![]), ("kimi", vec![window(300.0)])]
        .into_iter()
        .map(|(cli, limits)| (cli.to_owned(), details(limits)))
        .collect()
}

/// lists the agents with windows
#[test]
fn lists_the_agents_with_windows() {
    assert_eq!(agents_with_limits(&three_agents()), words(&["codex", "kimi"]));
    let mut added = three_agents();
    added.insert("acp-goose".into(), details(vec![limit(300.0, 1.0, 1.0)]));
    assert_eq!(agents_with_limits(&added), words(&["codex", "kimi", "acp-goose"]), "the built-in ones first");
}

/// gives a ring to an agent a session runs on, and to the default agent, only when it has windows
#[test]
fn gives_a_ring_to_an_agent_in_use() {
    let all = three_agents();
    assert_eq!(agents_in_use(&all, [Some("codex"), None, Some("gemini")], None), words(&["codex"]));
    assert_eq!(agents_in_use(&all, [None], Some("kimi")), words(&["kimi"]));
    assert!(agents_in_use(&all, [], Some("claude")).is_empty());
}

/// takes the shortest window
#[test]
fn takes_the_shortest_window() {
    assert_eq!(shortest_limit(&[limit(10_080.0, 1.0, 1.0), limit(300.0, 1.0, 1.0)]).map(|window| window.window_minutes), Some(300.0));
    assert_eq!(shortest_limit(&[]), None);
}

#[test]
fn titles_an_agent_with_its_plan() {
    let plus = WorkerDetails { plan: Some("Plus".into()), ..WorkerDetails::default() };
    assert_eq!(agent_title("codex", Some(&plus), &Preferences::default()), "Codex · Plus");
    assert_eq!(agent_title("codex", None, &Preferences::default()), "Codex");
}

// The onboarding

fn claude(found: bool) -> ClaudeInfo {
    ClaudeInfo { found, ..ClaudeInfo::default() }
}

fn logged(logged_in: bool) -> ClaudeAccount {
    ClaudeAccount { logged_in, ..ClaudeAccount::default() }
}

fn shown(agents: &[SetupAgent]) -> Vec<String> {
    let state = |state| match state {
        SetupState::Ready => "ready",
        SetupState::SignedOut => "signedOut",
        SetupState::Missing => "missing",
    };
    agents.iter().map(|agent| format!("{} {}", agent.cli, state(agent.state))).collect()
}

/// says of each agent whether it is ready, signed out or missing
#[test]
fn says_how_each_agent_stands() {
    let found = status(&[("codex", WorkerSignIn::Ready), ("gemini", WorkerSignIn::SignedOut)]);
    let agents = setup_agents(Some(&claude(false)), None, &found, &Preferences::default());
    assert_eq!(shown(&agents), ["claude missing", "codex ready", "gemini signedOut", "kimi missing", "opencode missing"]);
}

/// needs an account for Claude Code, and leaves out an agent turned off in the settings
#[test]
fn needs_an_account_for_claude() {
    let chosen = preferences(json!({ "kimiWorker": false, "agents": [{ "id": "acp-goose", "name": "Goose", "on": true, "model": "" }] }));
    let agents = setup_agents(Some(&claude(true)), Some(&logged(false)), &status(&[("acp-goose", WorkerSignIn::Ready)]), &chosen);
    assert_eq!(shown(&agents), ["claude signedOut", "codex missing", "gemini missing", "opencode missing", "acp-goose ready"]);
}

/// takes the only ready agent, keeps a pick while it is ready, and none when none is
#[test]
fn takes_the_ready_agent() {
    let none = Preferences::default();
    let codex_only = setup_agents(Some(&claude(false)), None, &status(&[("codex", WorkerSignIn::Ready), ("gemini", WorkerSignIn::SignedOut)]), &none);
    assert_eq!(setup_default(&codex_only, None, &none).as_deref(), Some("codex"));
    assert_eq!(setup_default(&codex_only, Some("gemini"), &none).as_deref(), Some("codex"));
    let both = setup_agents(Some(&claude(true)), Some(&logged(true)), &status(&[("codex", WorkerSignIn::Ready)]), &none);
    assert_eq!(setup_default(&both, None, &none).as_deref(), Some("claude"));
    assert_eq!(setup_default(&both, Some("codex"), &none).as_deref(), Some("codex"));
    assert_eq!(setup_default(&both, None, &preferences(json!({ "defaultProvider": "codex" }))).as_deref(), Some("codex"));
    let nothing = setup_agents(Some(&claude(false)), None, &BTreeMap::new(), &none);
    assert_eq!(setup_default(&nothing, Some("claude"), &none), None);
}

/// gives the command of the computer it runs on
#[test]
fn gives_the_command_of_the_computer() {
    assert!(install_command("gemini", false).contains("install.sh"));
    assert!(install_command("gemini", true).contains("install.ps1"));
    assert!(install_command("acp-goose", false).contains("goose"));
    assert_eq!(install_command("acp-own-1", false), "");
    assert_eq!(install_command("claude", true), "npm install -g @anthropic-ai/claude-code");
    assert_eq!((sign_in_line("kimi"), sign_in_line("codex")), ("kimi".into(), "codex login".into()));
}

/// keeps the closest mode an agent has
#[test]
fn keeps_the_closest_mode() {
    assert_eq!(ask_mode_for(ask_modes("codex"), AskMode::AcceptEdits), AskMode::Auto);
    assert_eq!(ask_mode_for(ask_modes("opencode"), AskMode::Auto), AskMode::AcceptEdits);
    assert_eq!(ask_mode_for(ask_modes("kimi"), AskMode::Auto), AskMode::Manual);
    assert_eq!(ask_mode_for(ask_modes("claude"), AskMode::Manual), AskMode::Manual);
}

// Keys

fn key(name: &str, scope: KeyScope, owner: Option<&str>, used: Option<f64>) -> StoredKey {
    let last_used = used.map(|at| KeyUse { at, by: "Morgane".into() });
    StoredKey { name: name.into(), scope, owner: owner.map(str::to_owned), last_used, ..StoredKey::default() }
}

fn keys() -> Vec<StoredKey> {
    vec![
        key("B", KeyScope::Project, Some("/repo/app"), None),
        key("A", KeyScope::All, None, None),
        key("C", KeyScope::Project, Some("/repo/other"), None),
        key("A", KeyScope::Trigger, Some("t1"), None),
    ]
}

/// sorts by name, every session first
#[test]
fn sorts_keys_by_name() {
    let sorted: Vec<String> = sort_keys(&keys()).iter().map(|each| format!("{}:{}", each.name, each.scope.as_str())).collect();
    assert_eq!(sorted, ["A:all", "A:trigger", "B:project", "C:project"]);
}

/// marks a key unused for a month
#[test]
fn marks_a_stale_key() {
    let now = STALE_AFTER_MS * 2.0;
    assert!(is_stale(&key("A", KeyScope::All, None, Some(now - STALE_AFTER_MS - 1.0)), now));
    assert!(!is_stale(&key("A", KeyScope::All, None, Some(now - 1000.0)), now));
    assert!(!is_stale(&key("A", KeyScope::All, None, None), now), "never used is not stale");
}

/// offers the projects of the sessions and of the keys, once each
#[test]
fn offers_the_projects() {
    assert_eq!(project_choices([Some("/repo/app"), None, Some("/repo/app")], &keys()), words(&["/repo/app", "/repo/other"]));
}

// Notice cards

fn quiet() -> NoticeFacts<'static> {
    NoticeFacts { can_restart: true, phone_possible: true, ..NoticeFacts::default() }
}

/// shows a ready update at once, before anything else
#[test]
fn shows_a_ready_update_first() {
    assert_eq!(notice_shown(&NoticeFacts { ready: Some("2.2.0"), ..quiet() }), Some(Notice::Update));
    assert_eq!(notice_shown(&NoticeFacts { ready: Some("2.2.0"), looked: true, star_due: true, ..quiet() }), Some(Notice::Update));
}

/// does not show a version again after « Later », but the next one
#[test]
fn does_not_show_a_version_again() {
    assert_eq!(notice_shown(&NoticeFacts { ready: Some("2.2.0"), update_dismissed: "2.2.0", ..quiet() }), None);
    assert_eq!(notice_shown(&NoticeFacts { ready: Some("2.2.1"), update_dismissed: "2.2.0", ..quiet() }), Some(Notice::Update));
}

/// shows no update where it cannot restart the app
#[test]
fn shows_no_update_without_a_restart() {
    assert_eq!(notice_shown(&NoticeFacts { ready: Some("2.2.0"), can_restart: false, ..quiet() }), None);
}

/// offers to link a phone once a finished session was looked at, and only once
#[test]
fn offers_a_phone_once() {
    assert_eq!(notice_shown(&quiet()), None);
    assert_eq!(notice_shown(&NoticeFacts { looked: true, ..quiet() }), Some(Notice::Phone));
    assert_eq!(notice_shown(&NoticeFacts { looked: true, phone_done: true, ..quiet() }), None);
}

/// never offers a phone already linked nor where a phone cannot be linked
#[test]
fn never_offers_a_linked_phone() {
    assert_eq!(notice_shown(&NoticeFacts { looked: true, devices: 1, ..quiet() }), None);
    assert_eq!(notice_shown(&NoticeFacts { looked: true, phone_possible: false, ..quiet() }), None);
}

/// asks what the sessions a limit stopped do before anything else, even over a waiting permission
#[test]
fn asks_about_a_limit_first() {
    assert_eq!(notice_shown(&NoticeFacts { limit: true, ready: Some("2.2.0"), ..quiet() }), Some(Notice::Limit));
    assert_eq!(notice_shown(&NoticeFacts { limit: true, blocked: true, ..quiet() }), Some(Notice::Limit));
}

/// asks to sign in again before anything else, even over a limit or a waiting permission
#[test]
fn asks_to_sign_in_again_first() {
    assert_eq!(notice_shown(&NoticeFacts { signed_out: true, limit: true, blocked: true, ..quiet() }), Some(Notice::SignedOut));
}

/// shows nothing else while a session waits for a permission or an answer
#[test]
fn shows_nothing_over_a_permission() {
    assert_eq!(notice_shown(&NoticeFacts { blocked: true, ready: Some("2.2.0"), ..quiet() }), None);
}

/// asks for the star last
#[test]
fn asks_for_the_star_last() {
    let due = NoticeFacts { looked: true, star_due: true, ..quiet() };
    assert_eq!(notice_shown(&due), Some(Notice::Phone));
    assert_eq!(notice_shown(&NoticeFacts { phone_done: true, ..due }), Some(Notice::Star));
    assert_eq!(notice_shown(&NoticeFacts { star_due: true, phone_done: true, ..quiet() }), None);
}

// What's new

const SOME: [&str; 5] = ["1.31", "1.30", "1.29", "1.28", "1.27"];

fn told(current: &str, seen: Option<&str>) -> Option<&'static str> {
    release_to_show(current, seen, &SOME)
}

/// tells the latest release up to the version running to someone who never saw it
#[test]
fn tells_the_latest_release() {
    assert_eq!([told("1.30.1", None), told("1.31.0", None)], [Some("1.30"), Some("1.31")]);
}

/// tells only the latest release, even after several updates
#[test]
fn tells_only_the_latest() {
    assert_eq!([told("1.31.0", Some("1.30.1")), told("1.31.2", Some("1.20.0"))], [Some("1.31"), Some("1.31")]);
}

/// stays closed on a patch of a release already seen, or on an older version
#[test]
fn stays_closed_on_a_patch() {
    assert_eq!([told("1.30.2", Some("1.30.0")), told("1.29.0", Some("1.30.1"))], [None, None]);
}

/// has the news of the version being released
#[test]
fn has_the_news_of_the_version() {
    let package: Value = serde_json::from_str(include_str!("../../../../../package.json")).expect("package.json");
    let version = package["version"].as_str().expect("a version");
    assert!(minor_of(version) <= minor_of(RELEASES[0]), "Snowkite {version} has no news in state/accounts/whats_new.rs");
}

/// has the capture of the latest release
#[test]
fn has_the_capture_of_the_latest() {
    let file = format!("{}/../../public{}", env!("CARGO_MANIFEST_DIR"), capture_of(RELEASES[0]));
    assert!(std::path::Path::new(&file).exists(), "{file}");
}

/// compares the numbers, not the text
#[test]
fn compares_the_numbers() {
    assert_eq!(release_to_show("1.10.0", Some("1.9.0"), &["1.10", "1.9"]), Some("1.10"));
}

/// tells nothing for a version it cannot read, and the latest release for a seen version it cannot read
#[test]
fn reads_what_it_can_of_a_version() {
    assert_eq!([told("dev", None), told("1.30.0", Some("x"))], [None, Some("1.30")]);
}

const CHANGES: &str = "# Versions\n\n## 1.31.1\n\n- Fixed `x`.\n\n## 1.31.0\n\n- One.\n  still one.\n- Two.\n\nCame from someone:\n\n## 1.30.0\n\n- Old.";

/// groups the versions by minor, the latest first
#[test]
fn groups_the_versions() {
    let patch = |version: &str, items: &[&str]| PatchNotes { version: version.into(), items: words(items) };
    let expected = vec![
        MinorNotes { minor: "1.31".into(), patches: vec![patch("1.31.1", &["Fixed `x`."]), patch("1.31.0", &["One. still one.", "Two.", "Came from someone:"])] },
        MinorNotes { minor: "1.30".into(), patches: vec![patch("1.30.0", &["Old."])] },
    ];
    assert_eq!(parse_changelog(CHANGES, None), expected);
    assert_eq!(parse_changelog(&CHANGES.replace('\n', "\r\n"), None), expected, "a checkout on Windows");
}

/// leaves out the versions after the one running
#[test]
fn leaves_out_later_versions() {
    let minors: Vec<String> = parse_changelog(CHANGES, Some("1.30.2")).into_iter().map(|notes| notes.minor).collect();
    assert_eq!(minors, ["1.30"]);
}

/// reads the real changelog
#[test]
fn reads_the_real_changelog() {
    let minors = parse_changelog(include_str!("../../../../../CHANGELOG.md"), None);
    assert!(minors.len() > 1);
    assert!(minors.iter().all(|notes| notes.patches.iter().all(|patch| !patch.items.is_empty())));
}

// The star prompt

const DAY: f64 = 86_400_000.0;

fn start() -> f64 {
    date(2026, 12, 1).at(12, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).expect("a time").timestamp().as_millisecond() as f64
}

fn used(days: usize, finished: usize) -> StarPrompt {
    let zone = TimeZone::UTC;
    let mut prompt = StarPrompt::default();
    for day in 0..days {
        prompt = with_day(prompt, start() + day as f64 * DAY, &zone);
    }
    for session in 0..finished {
        prompt = with_finished(prompt, &format!("s{session}"));
    }
    prompt
}

/// never asks on the first days nor before enough finished sessions
#[test]
fn never_asks_too_soon() {
    assert!(!star_due(&StarPrompt::default(), start()));
    assert!(!star_due(&used(DAYS_NEEDED - 1, FINISHED_NEEDED), start() + 30.0 * DAY));
    assert!(!star_due(&used(DAYS_NEEDED, FINISHED_NEEDED - 1), start() + 30.0 * DAY));
    assert!(star_due(&used(DAYS_NEEDED, FINISHED_NEEDED), start() + 30.0 * DAY));
}

/// counts a day and a session once
#[test]
fn counts_a_day_and_a_session_once() {
    let zone = TimeZone::UTC;
    let prompt = with_day(with_day(StarPrompt::default(), start(), &zone), start() + 1000.0, &zone);
    let prompt = with_finished(with_finished(prompt, "a"), "a");
    assert_eq!(prompt.days, ["2026-12-1"], "written as the page writes it");
    assert_eq!(prompt.finished, ["a"]);
    assert_eq!((used(10, 40).finished.len(), used(10, 40).days.len()), (FINISHED_NEEDED, DAYS_NEEDED));
}

/// comes back two weeks after « Later », and stops after a few
#[test]
fn comes_back_after_later() {
    let due = used(DAYS_NEEDED, FINISHED_NEEDED);
    let later = postponed(due.clone(), start());
    assert!(!star_due(&later, start() + (LATER_DAYS - 1.0) * DAY));
    assert!(star_due(&later, start() + LATER_DAYS * DAY));
    let many = (0..MOST_POSTPONED).fold(due, |prompt, _| postponed(prompt, start()));
    assert!(!star_due(&many, start() + 365.0 * DAY));
}

/// never asks again once starred or closed
#[test]
fn never_asks_again() {
    assert!(!star_due(&ended(used(DAYS_NEEDED, FINISHED_NEEDED)), start() + 365.0 * DAY));
}

/// reads a missing or broken record as a fresh one
#[test]
fn reads_a_broken_record_as_fresh() {
    assert_eq!(parse_prompt(&Value::Null), StarPrompt::default());
    let read = parse_prompt(&json!({ "days": "x", "finished": [1, "a"], "over": "yes" }));
    assert_eq!(read, StarPrompt { finished: words(&["a"]), ..StarPrompt::default() });
    let kept = used(DAYS_NEEDED, 2);
    assert_eq!(parse_prompt(&serde_json::to_value(&kept).expect("json")), kept);
}

// Usage view

fn million(input: u64) -> Value {
    json!({ "input": input * 1_000_000, "output": 0, "cacheWrite5m": 0, "cacheWrite1h": 0, "cacheRead": 0 })
}

fn report_value() -> Value {
    json!({
        "generatedAt": 0, "scanning": false, "recent": [],
        "models": [
            { "day": "2026-10-19", "model": "claude-opus-5-5", "tokens": million(1), "turns": 3 },
            { "day": "2026-10-20", "model": "claude-opus-5-5", "tokens": million(2), "turns": 2 },
            { "day": "2026-10-20", "model": "claude-fable-5-1", "tokens": million(1), "turns": 1 },
            { "day": "2026-10-12", "model": "claude-haiku-5-5", "tokens": million(10), "turns": 9 },
        ],
        "projects": [
            { "day": "2026-10-20", "project": "/code/a", "model": "claude-opus-5-5", "tokens": million(2) },
            { "day": "2026-10-20", "project": "/code/b", "model": "claude-fable-5-1", "tokens": million(1) },
        ],
        "hours": [{ "day": "2026-10-19", "hour": 13, "minutes": 30 }, { "day": "2026-10-19", "hour": 14, "minutes": 20 }, { "day": "2026-10-20", "hour": 9, "minutes": 10 }],
        "conversations": [
            { "id": "x", "project": "/code/a", "start": 0, "end": 0, "minutes": 50, "days": ["2026-10-19", "2026-10-20"] },
            { "id": "y", "project": "/code/b", "start": 0, "end": 0, "minutes": 10, "days": ["2026-10-20"] },
            { "id": "z", "project": "/code/a", "start": 0, "end": 0, "minutes": 5, "days": ["2026-10-12"] },
        ],
    })
}

fn read(value: Value) -> CostReport {
    serde_json::from_value(value).expect("a report")
}

fn report() -> CostReport {
    read(report_value())
}

fn utc() -> TimeZone {
    TimeZone::UTC
}

fn on(days: &[String]) -> Span<'_> {
    Span::Days(days)
}

fn costs(rows: Vec<(String, Spending)>) -> Vec<(String, f64)> {
    rows.into_iter().map(|(name, spending)| (name, spending.cost)).collect()
}

fn priced(list: &[(&str, f64)]) -> Vec<(String, f64)> {
    list.iter().map(|(name, cost)| ((*name).to_owned(), *cost)).collect()
}

/// cache rebuilds add up over the days asked for, across projects and models, none in a report without them
#[test]
fn adds_up_rebuilds() {
    let mut value = report_value();
    value["rebuilds"] = json!([
        { "day": "2026-10-20", "project": "/code/a", "model": "claude-opus-5-5", "count": 2, "usd": 0.5 },
        { "day": "2026-10-20", "project": "/code/b", "model": "claude-fable-5-1", "count": 1, "usd": 0.25 },
        { "day": "2026-10-12", "project": "/code/a", "model": "claude-opus-5-5", "count": 4, "usd": 2 },
    ]);
    assert_eq!(rebuilds_on(&read(value), &words(&["2026-10-19", "2026-10-20"])), (3, 0.75));
    assert_eq!(rebuilds_on(&report(), &words(&["2026-10-20"])), (0, 0.0));
}

/// days run across month ends, oldest first
#[test]
fn runs_days_across_months() {
    assert_eq!(days_until("2026-11-02", 3), words(&["2026-10-31", "2026-11-01", "2026-11-02"]));
    assert_eq!(days_after("2026-10-30", 3), words(&["2026-10-30", "2026-10-31", "2026-11-01"]));
    assert_eq!([monday_of("2026-10-25"), monday_of("2026-10-19")], ["2026-10-19", "2026-10-19"]);
    assert!(days_until("", 3).is_empty(), "no day to count from");
}

/// spending is priced per model and added up over the days asked for
#[test]
fn prices_per_model() {
    let report = report();
    let two = words(&["2026-10-19", "2026-10-20"]);
    assert_eq!(spent_on(&report, on(&two[1..]), &utc()).cost, 2.0 * 4.0 + 10.0);
    let models: Vec<(String, f64, u64)> = by_model(&report, on(&two), &utc()).into_iter().map(|(model, spending)| (model, spending.cost, spending.turns)).collect();
    assert_eq!(models, [("claude-opus-5-5".to_owned(), 12.0, 5), ("claude-fable-5-1".to_owned(), 10.0, 1)]);
    assert_eq!(costs(by_project(&report, on(&two[1..]), &utc())), priced(&[("/code/b", 10.0), ("/code/a", 8.0)]));
}

/// a model keeps its colour whatever the period: its rank over the whole report
#[test]
fn keeps_a_model_its_colour() {
    let report = report();
    let series = series_of(&report);
    assert_eq!(series, words(&["claude-opus-5-5", "claude-fable-5-1", "claude-haiku-5-5"]));
    assert_eq!(slot_of(&words(&["a", "b", "c", "d", "e"]), "e"), OTHERS);
    let days = per_day(&report, &words(&["2026-10-19", "2026-10-20", "2026-10-21"]), &series);
    assert_eq!(days[1].1["claude-fable-5-1"].cost, 10.0);
    assert!(days[2].1.is_empty());
}

/// the rewind tells the week: time, sessions, peak, top project and busiest day
#[test]
fn tells_the_week() {
    let report = report();
    let rewind = rewind_of(&report, "2026-10-19", &series_of(&report), &utc());
    assert_eq!((rewind.minutes, rewind.sessions), (60.0, 2));
    assert_eq!(rewind.sessions_by_day[..3], [1, 2, 0]);
    assert_eq!(rewind.peak, Some((12, 50.0)));
    assert_eq!(rewind.top_project, Some(("/code/a".to_owned(), 1)));
    assert_eq!(rewind.busiest_day, Some(("2026-10-19".to_owned(), 50.0)));
    assert_eq!(rewind.heatmap[0][13], 30.0);
    assert_eq!(rewind.cost, 4.0 + 18.0);
}

fn hour_at(day: i8, hour: i8) -> f64 {
    date(2026, 10, day).at(hour, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).expect("a time").timestamp().as_millisecond() as f64
}

fn last_day() -> CostReport {
    let mut value = report_value();
    value["generatedAt"] = json!(hour_at(20, 15) + 20.0 * 60_000.0);
    let mut cached = million(1);
    cached["cacheRead"] = json!(1_000_000);
    value["recent"] = json!([
        { "hour": hour_at(20, 15), "project": "/code/a", "model": "claude-opus-5-5", "tokens": million(1), "turns": 2 },
        { "hour": hour_at(20, 14), "project": "/code/b", "model": "claude-fable-5-1", "tokens": cached, "turns": 1 },
        { "hour": hour_at(20, 14), "project": "/code/a", "model": "claude-opus-5-5", "tokens": million(1), "turns": 1 },
    ]);
    let spoke = |id: &str, end: f64, day: &str| json!({ "id": id, "project": "/code/a", "start": 0, "end": end, "minutes": 5, "days": [day] });
    value["conversations"] = json!([spoke("late", hour_at(19, 17), "2026-10-19"), spoke("early", hour_at(19, 14), "2026-10-19"), spoke("old", hour_at(12, 9), "2026-10-12")]);
    read(value)
}

/// the last 24 hours are ranked by model and by project from their hours
#[test]
fn ranks_the_last_day() {
    let report = last_day();
    let models: Vec<(String, f64, u64)> = by_model(&report, Span::LastDay, &utc()).into_iter().map(|(model, spending)| (model, spending.cost, spending.turns)).collect();
    assert_eq!(models, [("claude-fable-5-1".to_owned(), 10.25, 1), ("claude-opus-5-5".to_owned(), 8.0, 3)]);
    assert_eq!(costs(by_project(&report, Span::LastDay, &utc())), priced(&[("/code/b", 10.25), ("/code/a", 8.0)]));
    assert_eq!(spent_on(&report, Span::LastDay, &utc()).cost, 18.25);
}

/// a report from a server without the last hours has nothing in them
#[test]
fn has_no_hours_from_an_older_server() {
    let older = CostReport { recent: None, ..last_day() };
    assert_eq!(spent_on(&older, Span::LastDay, &utc()).cost, 0.0);
    assert_eq!(per_hour(&older, &series_of(&older)).len(), 24);
}

/// the hours run oldest first, from 23 hours before the current one to it
#[test]
fn runs_the_hours_oldest_first() {
    let report = last_day();
    let hours = per_hour(&report, &series_of(&report));
    assert_eq!((hours.len(), hours[0].0, hours[23].0), (24, hour_at(19, 16), hour_at(20, 15)));
    assert_eq!(hours[23].1["claude-opus-5-5"].cost, 4.0);
    assert_eq!(hours[22].1["claude-opus-5-5"].cost, 4.0);
    assert_eq!(hours[22].1["claude-fable-5-1"].cost, 10.25);
    assert_eq!(hours[23].0 - hours[22].0, 3_600_000.0);
}

/// a period's totals split its cost by kind of tokens and count what the cache saved
#[test]
fn splits_a_period_total() {
    let all = Tokens { input: 1_000_000, output: 1_000_000, cache_write_5m: 1_000_000, cache_write_1h: 0, cache_read: 1_000_000 };
    let read = Tokens { cache_read: 1_000_000, ..Tokens::default() };
    let input = Tokens { input: 1_000_000, ..Tokens::default() };
    let row = |model, fast, tokens, turns| SpendRow { model, fast, tokens, turns, ..SpendRow::default() };
    let summary = summary_of(&[row("claude-opus-5-5", false, &all, 2), row("claude-opus-5-5", true, &read, 1), row("claude-unknown-9", false, &input, 1)]);
    assert_eq!((summary.parts.input, summary.parts.cache_write, summary.parts.cache_read, summary.parts.output), (4.0, 5.0, 0.2 + 0.4, 20.0));
    assert!((summary.cost - (4.0 + 5.0 + 0.6 + 20.0)).abs() < 1e-9);
    assert!((summary.savings - (3.0 * (4.0 - 0.2) - 4.0 * 0.25)).abs() < 1e-9, "fast reads saved twice as much, writes cost their extra");
    assert_eq!(
        (summary.processed, summary.uncached_input, summary.cached_input, summary.cache_write, summary.output, summary.turns),
        (6_000_000, 2_000_000, 2_000_000, 1_000_000, 1_000_000, 4)
    );
}

/// sessions count in the last 24 hours by when they last wrote, in the days by the days they were active
#[test]
fn counts_sessions() {
    let report = last_day();
    let count = |span| sessions_in(&report, span, &utc());
    assert_eq!(count(Span::LastDay), 1, "yesterday 14:19 is more than 24 hours before 15:20");
    assert_eq!([count(Span::Last(7)), count(Span::Last(30))], [2, 3]);
}

/// the other agents block follows the period: hours for the last day, local days otherwise
#[test]
fn follows_the_period_for_other_agents() {
    let at = hour_at(20, 12);
    let hour = 3_600_000.0;
    let mut value = report_value();
    value["generatedAt"] = json!(at);
    value["agents"] = json!([
        { "hour": at - hour, "provider": "codex", "model": "m1", "project": "/work/app", "turns": 2, "costUsd": 0.5 },
        { "hour": at - 3.0 * 24.0 * hour, "provider": "codex", "model": "m1", "project": "/work/app", "turns": 3 },
        { "hour": at - 40.0 * 24.0 * hour, "provider": "opencode", "model": "", "project": "/work/app", "turns": 5 },
    ]);
    let with_agents = read(value);
    let row = |turns| AgentRow { provider: "codex".into(), model: "m1".into(), turns, tokens: None, cost_usd: Some(0.5) };
    assert_eq!(agent_usage_in(&with_agents, Span::LastDay, &utc()), [row(2)]);
    assert_eq!(agent_usage_in(&with_agents, Span::Last(7), &utc()), [row(5)]);
    assert_eq!(agent_usage_in(&with_agents, Span::Last(90), &utc()).len(), 2);
    assert!(agent_usage_in(&report(), Span::Last(90), &utc()).is_empty(), "a report from a server without the field");
}

// What the piece hears and does

fn heard(state: &mut State, message: Value) -> Vec<crate::state::Change> {
    state.hear(&serde_json::from_value(message).expect("a message")).changes
}

fn news(change: Change) -> Vec<crate::state::Change> {
    vec![change.into()]
}

fn entry(at: f64, text: &str) -> Value {
    json!({ "at": at, "level": "info", "source": "server", "text": text })
}

#[test]
fn keeps_what_the_server_says_of_the_accounts() {
    let mut state = State::default();
    let accounts = json!({ "t": "accounts", "accounts": [{ "id": "a", "name": "Router" }] });
    assert_eq!(heard(&mut state, accounts.clone()), news(Change::Accounts));
    assert!(heard(&mut state, accounts).is_empty(), "said again, nothing to draw");
    assert_eq!(state.accounts.accounts()[0].name, "Router");
    assert_eq!(heard(&mut state, json!({ "t": "claudeAccount", "account": { "loggedIn": true } })), news(Change::Claude));
    assert_eq!(heard(&mut state, json!({ "t": "claudeUpdate", "update": { "state": "checking" } })), news(Change::Claude));
    assert!(state.accounts.claude().is_some_and(|account| account.logged_in));
    assert_eq!(state.accounts.claude_update(), Some(&crate::protocol::ClaudeUpdate::Checking));
    assert_eq!(heard(&mut state, json!({ "t": "keys", "state": { "storage": "keychain", "keys": [] } })), news(Change::Keys));
    assert!(state.accounts.keys().is_some());
    assert_eq!(heard(&mut state, json!({ "t": "costs", "report": report_value() })), news(Change::Costs));
    assert_eq!(state.accounts.costs().map(|report| report.models.len()), Some(4));
}

#[test]
fn keeps_the_programs_of_the_computer_and_where_each_update_is() {
    let mut state = State::default();
    assert_eq!(state.accounts.setup(), None);
    let setup = json!({ "t": "setup", "git": null, "agents": { "codex": { "version": "1.2.0", "updates": true }, "gemini": { "updates": false } } });
    assert_eq!(heard(&mut state, setup.clone()), news(Change::Claude));
    assert!(heard(&mut state, setup).is_empty(), "said again, nothing to draw");
    let found = state.accounts.setup().expect("said");
    assert_eq!(found.git, None);
    assert_eq!(found.agents["codex"], crate::protocol::AgentProgram { version: Some("1.2.0".into()), updates: true });
    assert_eq!(heard(&mut state, json!({ "t": "agentUpdate", "cli": "codex", "update": { "state": "checking" } })), news(Change::Claude));
    heard(&mut state, json!({ "t": "agentUpdate", "cli": "gemini", "update": { "state": "failed", "text": "no" } }));
    assert_eq!(state.accounts.agent_update("codex"), Some(&crate::protocol::ClaudeUpdate::Checking));
    assert_eq!(state.accounts.agent_update("gemini"), Some(&crate::protocol::ClaudeUpdate::Failed { text: "no".into() }));
    assert_eq!(state.accounts.agent_update("kimi"), None);
    // its new version is known without asking the computer again
    heard(&mut state, json!({ "t": "agentUpdate", "cli": "codex", "update": { "state": "updated", "from": "1.2.0", "version": "1.3.0" } }));
    assert_eq!(state.accounts.setup().map(|found| found.agents["codex"].clone()), Some(crate::protocol::AgentProgram { version: Some("1.3.0".into()), updates: true }));
    // a server that says only git leaves the programs unsaid
    heard(&mut state, json!({ "t": "setup", "git": "2.54.0" }));
    assert_eq!(state.accounts.setup().map(|found| (found.git.as_deref(), found.agents.len())), Some((Some("2.54.0"), 0)));
}

/// The server that comes back may not be the one that was updating: what it still does, it says once done.
#[test]
fn an_update_under_way_is_not_waited_for_once_the_server_is_another() {
    let mut state = State::default();
    heard(&mut state, json!({ "t": "claudeUpdate", "update": { "state": "checking" } }));
    heard(&mut state, json!({ "t": "agentUpdate", "cli": "codex", "update": { "state": "checking" } }));
    heard(&mut state, json!({ "t": "agentUpdate", "cli": "gemini", "update": { "state": "failed", "text": "no" } }));
    heard(&mut state, json!({ "t": "hello", "sessions": [] }));
    assert_eq!((state.accounts.claude_update(), state.accounts.agent_update("codex")), (None, None));
    assert!(state.accounts.agent_update("gemini").is_some(), "what failed is still said");
}

#[test]
fn takes_a_new_log_line_only_once_the_list_was_asked_for() {
    let mut state = State::default();
    assert!(heard(&mut state, json!({ "t": "logEntry", "entry": entry(1.0, "early") })).is_empty(), "the list it asks for will hold this line");
    assert_eq!(state.accounts.server_logs(), None);
    heard(&mut state, json!({ "t": "logs", "entries": [entry(2.0, "first")] }));
    for at in 0..MAX_SERVER_LOG {
        heard(&mut state, json!({ "t": "logEntry", "entry": entry(3.0 + at as f64, "more") }));
    }
    let lines = state.accounts.server_logs().expect("asked");
    assert_eq!((lines.len(), lines[0].at), (MAX_SERVER_LOG, 3.0));
}

/// The page's own toasts are redacted, the last ones only, and go with the server's lines, newest first.
#[test]
fn keeps_its_own_toasts() {
    let mut state = State::default();
    let mut effects = Effects::default();
    state.accounts.keep_toast(LogLevel::Error, "cannot read sk-ant-REDACTED", 5.0, &mut effects);
    heard(&mut state, json!({ "t": "logs", "entries": [entry(7.0, "after"), entry(1.0, "before")] }));
    let lines = state.accounts.log_lines();
    assert_eq!(lines.iter().map(|line| line.at).collect::<Vec<_>>(), [7.0, 5.0, 1.0]);
    assert!(!lines[1].text.contains("abcdefgh"), "{}", lines[1].text);
    assert_eq!((&lines[1].level, &lines[1].source), (&LogLevel::Error, &LogSource::Toast));
    assert_eq!(effects.changes, news(Change::Logs));
    let many = (0..MAX_SHOWN_TOASTS + 1).fold(Vec::<LogEntry>::new(), |shown, at| keep_toast(&shown, LogLevel::Info, "x", at as f64));
    assert_eq!((many.len(), many[0].at), (MAX_SHOWN_TOASTS, 1.0));
}

#[test]
fn clears_the_logs_only_when_the_server_can_be_told() {
    let mut state = State::default();
    let mut effects = Effects::default();
    state.accounts.keep_toast(LogLevel::Info, "kept", 1.0, &mut effects);
    heard(&mut state, json!({ "t": "logs", "entries": [entry(2.0, "line")] }));
    let mut away = Effects::default();
    state.accounts.clear_logs(false, &mut away);
    assert_eq!((away.send.len(), state.accounts.log_lines().len()), (0, 2), "nothing goes without a word");
    let mut live = Effects::default();
    state.accounts.clear_logs(true, &mut live);
    assert_eq!(live.send, [json!({ "t": "clearLogs" })]);
    assert!(state.accounts.log_lines().is_empty());
}

#[test]
fn drops_its_own_toasts_when_the_logs_were_cleared_elsewhere() {
    let mut state = State::default();
    state.accounts.keep_toast(LogLevel::Info, "old", 1.0, &mut Effects::default());
    heard(&mut state, json!({ "t": "logs", "entries": [], "cleared": true }));
    assert!(state.accounts.log_lines().is_empty());
}

#[test]
fn asks_for_the_costs() {
    let mut effects = Effects::default();
    Accounts::load_costs(false, &mut effects);
    Accounts::load_costs(true, &mut effects);
    assert_eq!(effects.send, [json!({ "t": "costs" }), json!({ "t": "costs", "fresh": true })]);
}

#[test]
fn the_release_told_is_the_one_of_the_page() {
    let page = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/state/whats-new.ts"));
    let listed: Vec<String> = super::whats_new::RELEASES.iter().map(|release| format!("'{release}'")).collect();
    assert!(page.contains(&format!("export const RELEASES = [{}] as const;", listed.join(", "))), "{listed:?}");
}
