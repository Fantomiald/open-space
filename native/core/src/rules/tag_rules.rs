//! The rules that put tags and a section on a session by themselves (shared/tag-rules.ts).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use fancy_regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::js;
use super::list_sections::section_name;
use super::tags::{MAX_TAG, fold_tag, has_tag, strings, with_tags, without_tag};
use crate::protocol::{
    CodeRepo, Manual, PullRequestLink, PullRequestState, RuleAction, RuleActionKind, RuleCondition, RulePrState, RulePrTarget, RuleRunState, RuleTextField, SessionState,
    StatusGroup, TagRule, TagRules,
};

/// What the rules are told of a session.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RuleSubject {
    pub name: String,
    pub title: Option<String>,
    pub first_message: Option<String>,
    pub repo: Option<CodeRepo>,
    pub worktree: Option<WorktreeBranch>,
    pub pull_requests: Option<Vec<PullRequestLink>>,
    pub state: SessionState,
    pub resting: Option<bool>,
    pub manual: Option<Manual>,
}

/// The branch of a session's own worktree.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct WorktreeBranch {
    pub branch: String,
}

/// The tags a session is to have, and the section a rule gives it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RuleOutcome {
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
}

/// A repository seen among the sessions: how many are in it, and how many working copies it has.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeenRepo {
    pub main: String,
    pub count: usize,
    pub copies: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeenFolder {
    pub folder: String,
    pub count: usize,
    pub repos: Vec<SeenRepo>,
}

pub const RULE_PR_STATES: [RulePrState; 8] =
    [RulePrState::Open, RulePrState::Draft, RulePrState::Approved, RulePrState::Changes, RulePrState::Merged, RulePrState::Shipped, RulePrState::Closed, RulePrState::None];
pub const RULE_PR_TARGETS: [RulePrTarget; 3] = [RulePrTarget::Any, RulePrTarget::Main, RulePrTarget::Staging];
pub const RULE_RUN_STATES: [RuleRunState; 3] = [RuleRunState::Working, RuleRunState::Waiting, RuleRunState::Idle];
pub const RULE_TEXT_FIELDS: [RuleTextField; 3] = [RuleTextField::Title, RuleTextField::Branch, RuleTextField::Message];
pub const RULE_ACTION_KINDS: [RuleActionKind; 3] = [RuleActionKind::Add, RuleActionKind::Remove, RuleActionKind::Section];

pub const MAX_RULES: usize = 50;
pub const MAX_RULE_CONDITIONS: usize = 8;
pub const MAX_RULE_ACTIONS: usize = 8;
pub const MAX_RULE_REPOS: usize = 30;
pub const MAX_RULE_TEXT: usize = 80;
pub const MAX_BRANCH: usize = 200;
const MAX_REPO_PATH: usize = 500;

pub const STATUS_MAIN: &str = "To MEP";
pub const STATUS_STAGING: &str = "To staging";
pub const STATUS_SHIPPED: &str = "Done";
pub const STATUS_NONE: &str = "In progress";

pub fn rule_id() -> String {
    js::random_id(36)
}

/// The word of `list` that `value` is.
fn known<'a, T: From<&'a str> + PartialEq>(list: &[T], value: &'a Value) -> Option<T> {
    value.as_str().map(T::from).filter(|word| list.contains(word))
}

/// One of the targets offered, or a branch by its name.
fn parse_target(raw: &Value) -> RulePrTarget {
    let name = js::head(js::trim(raw.as_str().unwrap_or_default()), MAX_BRANCH);
    if name.is_empty() { RulePrTarget::Any } else { RulePrTarget::from(name.as_str()) }
}

fn parse_condition(raw: &Value) -> Option<RuleCondition> {
    match raw["kind"].as_str()? {
        "repo" => {
            let mut seen = HashSet::new();
            let repos: Vec<String> = strings(&raw["repos"])
                .map(js::trim)
                .filter(|each| !each.is_empty() && js::len(each) <= MAX_REPO_PATH && !each.contains('\0') && seen.insert(*each))
                .take(MAX_RULE_REPOS)
                .map(str::to_owned)
                .collect();
            (!repos.is_empty()).then_some(RuleCondition::Repo { repos })
        }
        "text" => {
            let text = js::head(js::trim(raw["text"].as_str().unwrap_or_default()), MAX_RULE_TEXT);
            let asked: Vec<&str> = strings(&raw["fields"]).collect();
            let mut fields: Vec<RuleTextField> = RULE_TEXT_FIELDS.into_iter().filter(|field| asked.contains(&field.as_str())).collect();
            if fields.is_empty() {
                fields = RULE_TEXT_FIELDS.to_vec();
            }
            (!text.is_empty()).then_some(RuleCondition::Text { text, fields })
        }
        "pr" => Some(RuleCondition::Pr { state: known(&RULE_PR_STATES, &raw["state"]).unwrap_or(RulePrState::Open), target: parse_target(&raw["target"]) }),
        "run" => Some(RuleCondition::Run { state: known(&RULE_RUN_STATES, &raw["state"]).unwrap_or(RuleRunState::Working) }),
        _ => None,
    }
}

fn parse_action(raw: &Value) -> Option<RuleAction> {
    let value = raw["value"].as_str()?;
    let kind = known(&RULE_ACTION_KINDS, &raw["kind"])?;
    let value = if kind == RuleActionKind::Section { section_name(value) } else { js::head(js::trim(&value.replace(',', " ")), MAX_TAG) };
    (!value.is_empty()).then_some(RuleAction { kind, value })
}

/// What `parse` reads of a list, `max` at most.
fn read<T>(raw: &Value, max: usize, parse: impl FnMut(&Value) -> Option<T>) -> Vec<T> {
    raw.as_array().into_iter().flatten().filter_map(parse).take(max).collect()
}

/// A rule of untrusted JSON. `taken` holds the ids already given, so that no two rules share one.
pub fn parse_rule(raw: &Value, taken: &mut HashSet<String>) -> Option<TagRule> {
    let when = read(&raw["when"], MAX_RULE_CONDITIONS, parse_condition);
    let actions = read(&raw["actions"], MAX_RULE_ACTIONS, parse_action);
    if when.is_empty() || actions.is_empty() {
        return None;
    }
    let id = raw["id"].as_str().filter(|id| js::is_id(id, 40) && !taken.contains(*id)).map_or_else(rule_id, str::to_owned);
    taken.insert(id.clone());
    Some(TagRule { id, on: raw["on"].as_bool() != Some(false), when, actions })
}

pub fn parse_tag_rules(raw: &Value) -> Option<TagRules> {
    if !raw.is_object() {
        return None;
    }
    let mut taken = HashSet::new();
    let rules = read(&raw["rules"], MAX_RULES, |each| parse_rule(each, &mut taken));
    let group = &raw["status"];
    let rows = read(&group["rows"], MAX_RULES, |each| parse_rule(each, &mut taken));
    let repos = match parse_condition(&serde_json::json!({ "kind": "repo", "repos": group["repos"] })) {
        Some(RuleCondition::Repo { repos }) => repos,
        _ => Vec::new(),
    };
    Some(TagRules { rules, status: (!rows.is_empty()).then(|| StatusGroup { on: group["on"].as_bool() != Some(false), repos, rows }) })
}

pub fn status_rows(with_sections: bool) -> Vec<TagRule> {
    let row = |state: RulePrState, target: RulePrTarget, name: &str| {
        let mut actions = vec![RuleAction { kind: RuleActionKind::Add, value: name.to_owned() }];
        if with_sections {
            actions.push(RuleAction { kind: RuleActionKind::Section, value: name.to_owned() });
        }
        TagRule { id: rule_id(), on: true, when: vec![RuleCondition::Pr { state, target }], actions }
    };
    vec![
        row(RulePrState::Open, RulePrTarget::Main, STATUS_MAIN),
        row(RulePrState::Open, RulePrTarget::Staging, STATUS_STAGING),
        row(RulePrState::Shipped, RulePrTarget::Any, STATUS_SHIPPED),
        row(RulePrState::None, RulePrTarget::Any, STATUS_NONE),
    ]
}

/// `folder` from the home, as "~/…", when it is inside it.
pub fn home_relative_path(home: &str, folder: &str) -> String {
    match folder.strip_prefix(home).filter(|rest| !home.is_empty() && (rest.is_empty() || rest.starts_with('/'))) {
        Some(rest) => format!("~{rest}"),
        None => folder.to_owned(),
    }
}

/// Whether `entry` (a folder, or a pattern with "*") covers the repository; `relative` writes a folder from the home.
pub fn repo_matches(entry: &str, repo: Option<&CodeRepo>, relative: &dyn Fn(&str) -> String) -> bool {
    let Some(repo) = repo else { return false };
    let clean = js::trim(entry).trim_end_matches('/');
    if clean.is_empty() {
        return false;
    }
    let paths = [&repo.root, &repo.main].into_iter().flat_map(|folder| [folder.clone(), relative(folder)]);
    let mut paths = paths.into_iter();
    if clean.contains('*') {
        let pattern = clean.split('*').map(fancy_regex::escape).collect::<Vec<_>>().join("[^/]*");
        let Ok(pattern) = Regex::new(&format!("^{pattern}(?:/.*)?$")) else { return false };
        return paths.any(|folder| pattern.is_match(&folder).unwrap_or(false));
    }
    paths.any(|folder| folder.strip_prefix(clean).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')))
}

/// The branch a session works on, "" when none is known.
pub fn branch_of(subject: &RuleSubject) -> &str {
    let own = subject.repo.as_ref().and_then(|repo| repo.branch.as_deref());
    let request = subject.pull_requests.as_ref().and_then(|requests| requests.last()).and_then(|latest| latest.head.as_deref());
    let worktree = subject.worktree.as_ref().map(|worktree| worktree.branch.as_str());
    [own, request, worktree].into_iter().flatten().find(|branch| !branch.is_empty()).unwrap_or_default()
}

pub fn run_state_of(subject: &RuleSubject) -> RuleRunState {
    match subject.state {
        _ if subject.resting == Some(true) => RuleRunState::Idle,
        SessionState::Starting | SessionState::Work => RuleRunState::Working,
        SessionState::Perm | SessionState::Wait => RuleRunState::Waiting,
        _ => RuleRunState::Idle,
    }
}

fn is_production(branch: &str) -> bool {
    matches!(branch, "main" | "master")
}

/// Merged, and its code is in main or master; a forge that does not say the base is taken at its word.
fn is_shipped(request: &PullRequestLink) -> bool {
    request.state == PullRequestState::Merged && (request.shipped == Some(true) || request.base.as_deref().is_none_or(is_production))
}

/// The pull request that says where the work stands: the least advanced one, the latest of those at the same point. A closed
/// one counts only when they all are.
fn deciding(subject: &RuleSubject) -> Option<&PullRequestLink> {
    subject.pull_requests.as_ref()?.iter().rev().min_by_key(|request| match request.state {
        PullRequestState::Closed => 3,
        PullRequestState::Merged if is_shipped(request) => 2,
        PullRequestState::Merged => 1,
        _ => 0,
    })
}

fn pr_matches(state: &RulePrState, target: &RulePrTarget, subject: &RuleSubject) -> bool {
    let latest = deciding(subject);
    if *state == RulePrState::None {
        return subject.repo.is_some() && latest.is_none();
    }
    let Some(latest) = latest else { return false };
    if *state == RulePrState::Shipped {
        return is_shipped(latest);
    }
    let base = latest.base.as_deref().unwrap_or_default();
    let aimed = match target {
        RulePrTarget::Any => true,
        RulePrTarget::Main => is_production(base),
        branch => base == branch.as_str(),
    };
    if !aimed {
        return false;
    }
    let open = matches!(latest.state.as_str(), "open" | "draft");
    match state {
        RulePrState::Open => open,
        RulePrState::Approved => open && latest.review.as_str() == "approved",
        RulePrState::Changes => open && latest.review.as_str() == "changes_requested",
        other => latest.state.as_str() == other.as_str(),
    }
}

fn text_of(subject: &RuleSubject, field: &RuleTextField) -> String {
    match field {
        RuleTextField::Title => format!("{} {}", subject.title.as_deref().unwrap_or_default(), subject.name),
        RuleTextField::Message => subject.first_message.clone().unwrap_or_default(),
        _ => branch_of(subject).to_owned(),
    }
}

pub fn condition_matches(condition: &RuleCondition, subject: &RuleSubject, relative: &dyn Fn(&str) -> String) -> bool {
    match condition {
        RuleCondition::Repo { repos } => repos.iter().any(|entry| repo_matches(entry, subject.repo.as_ref(), relative)),
        RuleCondition::Text { text, fields } => {
            let wanted = text.to_lowercase();
            !wanted.is_empty() && fields.iter().any(|field| text_of(subject, field).to_lowercase().contains(&wanted))
        }
        RuleCondition::Pr { state, target } => pr_matches(state, target, subject),
        RuleCondition::Run { state } => run_state_of(subject) == *state,
        // a kind this version does not know never holds
        RuleCondition::Other => false,
    }
}

/// Every condition holds, and there is one.
pub fn rule_matches(when: &[RuleCondition], subject: &RuleSubject, relative: &dyn Fn(&str) -> String) -> bool {
    !when.is_empty() && when.iter().all(|condition| condition_matches(condition, subject, relative))
}

pub fn status_row_of<'a>(group: Option<&'a StatusGroup>, subject: &RuleSubject, relative: &dyn Fn(&str) -> String) -> Option<&'a TagRule> {
    let group = group.filter(|group| group.on)?;
    if !group.repos.is_empty() && !group.repos.iter().any(|entry| repo_matches(entry, subject.repo.as_ref(), relative)) {
        return None;
    }
    group.rows.iter().find(|row| row.on && rule_matches(&row.when, subject, relative))
}

fn added_by_hand(subject: &RuleSubject) -> &[String] {
    subject.manual.as_ref().and_then(|manual| manual.added.as_deref()).unwrap_or_default()
}

fn held_by_hand(action: &RuleAction, subject: &RuleSubject) -> bool {
    let removed = subject.manual.as_ref().and_then(|manual| manual.removed.as_deref()).unwrap_or_default();
    (action.kind == RuleActionKind::Add && has_tag(removed, &action.value)) || (action.kind == RuleActionKind::Remove && has_tag(added_by_hand(subject), &action.value))
}

fn apply(actions: &[RuleAction], subject: &RuleSubject, outcome: &mut RuleOutcome) {
    for action in actions.iter().filter(|action| !held_by_hand(action, subject)) {
        match action.kind {
            RuleActionKind::Add => outcome.tags = with_tags(&outcome.tags, &action.value),
            RuleActionKind::Remove => outcome.tags = without_tag(&outcome.tags, &action.value),
            _ => {
                outcome.section.get_or_insert_with(|| action.value.clone());
            }
        }
    }
}

pub fn rule_outcome(rules: &TagRules, subject: &RuleSubject, tags: &[String], relative: &dyn Fn(&str) -> String) -> RuleOutcome {
    let mut outcome = RuleOutcome { tags: tags.to_vec(), section: None };
    if let Some(status) = &rules.status
        && let Some(row) = status_row_of(Some(status), subject, relative)
    {
        let added = |rule: &TagRule| rule.actions.iter().filter(|action| action.kind == RuleActionKind::Add).map(|action| action.value.clone()).collect::<Vec<_>>();
        let kept: HashSet<String> = added(row).iter().map(|value| fold_tag(value)).collect();
        for value in status.rows.iter().flat_map(added) {
            if !kept.contains(&fold_tag(&value)) && !has_tag(added_by_hand(subject), &value) {
                outcome.tags = without_tag(&outcome.tags, &value);
            }
        }
        apply(&row.actions, subject, &mut outcome);
    }
    for rule in rules.rules.iter().filter(|rule| rule.on && rule_matches(&rule.when, subject, relative)) {
        apply(&rule.actions, subject, &mut outcome);
    }
    outcome
}

/// What a rule does to a session: it applies, the user's own changes hold it back, a higher rule gives the section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Yes,
    Manual,
    Above,
    No,
}

fn gives_section(actions: &[RuleAction]) -> bool {
    actions.iter().any(|action| action.kind == RuleActionKind::Section)
}

/// `id` is absent for a rule not saved yet, which comes after the others.
pub fn rule_reach(rules: &TagRules, when: &[RuleCondition], actions: &[RuleAction], id: Option<&str>, subject: &RuleSubject, relative: &dyn Fn(&str) -> String) -> Reach {
    if !rule_matches(when, subject, relative) {
        return Reach::No;
    }
    if actions.iter().any(|action| action.kind != RuleActionKind::Section && !held_by_hand(action, subject)) {
        return Reach::Yes;
    }
    if !gives_section(actions) || subject.manual.as_ref().is_some_and(|manual| manual.section) {
        return Reach::Manual;
    }
    let at = rules.rules.iter().position(|each| Some(each.id.as_str()) == id).unwrap_or(rules.rules.len());
    let status = status_row_of(rules.status.as_ref(), subject, relative);
    let taken = status.is_some_and(|row| gives_section(&row.actions))
        || rules.rules[..at].iter().any(|each| each.on && gives_section(&each.actions) && rule_matches(&each.when, subject, relative));
    if taken { Reach::Above } else { Reach::Yes }
}

fn parent_of(folder: &str) -> &str {
    match folder.rfind('/') {
        Some(at) if at > 0 => &folder[..at],
        _ => "/",
    }
}

/// The repositories of these sessions, by folder. `compare` sorts paths as `localeCompare` does (the server's order).
pub fn seen_repos<'a>(repos: impl IntoIterator<Item = Option<&'a CodeRepo>>, compare: impl Fn(&str, &str) -> Ordering) -> Vec<SeenFolder> {
    let mut seen: HashMap<&str, (usize, HashSet<&str>)> = HashMap::new();
    for repo in repos.into_iter().flatten() {
        let (count, copies) = seen.entry(&repo.main).or_default();
        *count += 1;
        if repo.root != repo.main {
            copies.insert(&repo.root);
        }
    }
    let mut sorted: Vec<_> = seen.into_iter().collect();
    sorted.sort_by(|(a, _), (b, _)| compare(a, b));
    let mut folders: Vec<SeenFolder> = Vec::new();
    for (main, (count, copies)) in sorted {
        let repo = SeenRepo { main: main.to_owned(), count, copies: copies.len() };
        match folders.iter_mut().find(|each| each.folder == parent_of(main)) {
            Some(folder) => {
                folder.count += repo.count;
                folder.repos.push(repo);
            }
            None => folders.push(SeenFolder { folder: parent_of(main).to_owned(), count: repo.count, repos: vec![repo] }),
        }
    }
    folders.sort_by(|a, b| compare(&a.folder, &b.folder));
    folders
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const HOME: &str = "/Users/me";

    fn acme() -> CodeRepo {
        CodeRepo { root: format!("{HOME}/work/acme-api"), main: format!("{HOME}/work/acme-api"), branch: Some("PROJ-1371-export".into()) }
    }

    fn subject(changes: Value) -> RuleSubject {
        let mut raw = json!({ "name": "Ada", "title": "Export CSV", "state": "wait", "repo": acme() });
        for (key, value) in changes.as_object().expect("an object") {
            raw[key] = value.clone();
        }
        serde_json::from_value(raw).expect("a subject")
    }

    fn rules(raw: Value) -> TagRules {
        serde_json::from_value(raw).expect("rules")
    }

    fn status(with_sections: bool) -> TagRules {
        TagRules { rules: Vec::new(), status: Some(StatusGroup { on: true, repos: Vec::new(), rows: status_rows(with_sections) }) }
    }

    fn relative(folder: &str) -> String {
        home_relative_path(HOME, folder)
    }

    fn outcome(rules: &TagRules, subject: &RuleSubject, tags: &[&str]) -> Value {
        let tags: Vec<String> = tags.iter().map(|tag| (*tag).to_owned()).collect();
        serde_json::to_value(rule_outcome(rules, subject, &tags, &relative)).expect("an outcome")
    }

    /// match a repository by its path, a parent folder, its main checkout or a pattern, from the home too
    #[test]
    fn matches_a_repository() {
        let copy = CodeRepo { root: format!("{HOME}/work/acme-api-copy"), main: format!("{HOME}/work/acme-api"), branch: None };
        assert!(repo_matches("~/work", Some(&acme()), &relative));
        assert!(repo_matches(&format!("{HOME}/work/acme-api"), Some(&copy), &relative), "a worktree is covered by its repository");
        assert!(!repo_matches("~/work/acme", Some(&acme()), &relative), "a prefix of a name is not its folder");
        assert!(repo_matches("~/work/*", Some(&acme()), &relative));
        assert!(!repo_matches("~/work", None, &relative));
    }

    #[test]
    fn reads_a_pattern_as_written() {
        let repo = CodeRepo { root: "/w/a.b(1)/api".into(), main: "/w/a.b(1)/api".into(), branch: None };
        let as_is = |folder: &str| folder.to_owned();
        assert!(repo_matches("/w/a.b(1)/a*/", Some(&repo), &as_is));
        assert!(!repo_matches("/w/aXb(1)/*", Some(&repo), &as_is));
        assert!(!repo_matches("/w/*/a", Some(&repo), &as_is));
        assert!(!repo_matches("  /  ", Some(&repo), &as_is));
    }

    /// put tags and a section when every condition holds, and change nothing otherwise
    #[test]
    fn puts_tags_and_a_section() {
        let mut given = rules(json!({ "rules": [{ "id": "a", "on": true,
            "when": [{ "kind": "text", "text": "proj-", "fields": ["branch"] }, { "kind": "repo", "repos": ["~/work"] }],
            "actions": [{ "kind": "add", "value": "Acme" }, { "kind": "section", "value": "Work" }] }] }));
        assert_eq!(outcome(&given, &subject(json!({})), &["old"]), json!({ "tags": ["old", "Acme"], "section": "Work" }));
        let other = subject(json!({ "repo": CodeRepo { branch: Some("main".into()), ..acme() } }));
        assert_eq!(outcome(&given, &other, &["old"]), json!({ "tags": ["old"] }));
        given.rules[0].on = false;
        assert_eq!(outcome(&given, &subject(json!({})), &[]), json!({ "tags": [] }));
    }

    /// give one section only: the highest rule wins
    #[test]
    fn gives_one_section_only() {
        let given = rules(json!({ "rules": [
            { "id": "a", "on": true, "when": [{ "kind": "repo", "repos": ["~/work"] }], "actions": [{ "kind": "section", "value": "Work" }] },
            { "id": "b", "on": true, "when": [{ "kind": "run", "state": "waiting" }], "actions": [{ "kind": "section", "value": "Later" }, { "kind": "remove", "value": "old" }] },
        ] }));
        assert_eq!(outcome(&given, &subject(json!({})), &["old"]), json!({ "tags": [], "section": "Work" }));
    }

    /// keep one PR status at a time: the first row that holds replaces the tags of the others
    #[test]
    fn keeps_one_pr_status_at_a_time() {
        let request = |state: &str, review: &str, base: &str| subject(json!({ "pullRequests": [{ "state": state, "review": review, "base": base }] }));
        let open = request("open", "none", "main");
        assert_eq!(outcome(&status(true), &open, &["In progress", "Acme"]), json!({ "tags": ["Acme", "To MEP"], "section": "To MEP" }));
        let staging = request("draft", "none", "staging");
        assert_eq!(outcome(&status(false), &staging, &["To MEP"]), json!({ "tags": ["To staging"] }));
        let merged = request("merged", "approved", "main");
        assert_eq!(outcome(&status(true), &merged, &["To MEP"])["tags"], json!(["Done"]));
        let waiting = request("merged", "approved", "staging");
        assert_eq!(outcome(&status(true), &waiting, &["To staging"]), json!({ "tags": ["To staging"] }), "not in production yet");
        assert_eq!(outcome(&status(true), &subject(json!({})), &[])["tags"], json!(["In progress"]));
        assert_eq!(outcome(&status(true), &subject(json!({ "repo": null })), &[]), json!({ "tags": [] }), "a chat without code gets no status");
        let closed = request("closed", "none", "main");
        assert_eq!(outcome(&status(true), &closed, &["To MEP"]), json!({ "tags": ["To MEP"] }), "no row holds: nothing changes");
    }

    /// tell a merge on another branch from one that reached production, and aim at a branch by its name
    #[test]
    fn tells_merged_from_shipped() {
        let holds = |state: &str, target: &str, requests: Value| {
            let given = rules(
                json!({ "rules": [{ "id": "a", "on": true, "when": [{ "kind": "pr", "state": state, "target": target }], "actions": [{ "kind": "add", "value": "Yes" }] }] }),
            );
            outcome(&given, &subject(json!({ "pullRequests": requests })), &[])["tags"] == json!(["Yes"])
        };
        let pr = |state: &str, base: &str, shipped: bool| json!({ "state": state, "review": "none", "base": base, "shipped": shipped });
        assert!(holds("merged", "any", json!([pr("merged", "dev", false)])) && holds("merged", "dev", json!([pr("merged", "dev", false)])));
        assert!(!holds("merged", "develop", json!([pr("merged", "dev", false)])));
        assert!(!holds("shipped", "any", json!([pr("merged", "dev", false)])));
        assert!(holds("shipped", "any", json!([pr("merged", "dev", true)])) && holds("merged", "any", json!([pr("merged", "dev", true)])));
        assert!(holds("shipped", "any", json!([pr("merged", "master", false)])));
        assert!(holds("shipped", "any", json!([{ "state": "merged", "review": "none" }])), "the forge does not say the base");
    }

    /// follow the least advanced of several pull requests, whatever the order they were linked in
    #[test]
    fn follows_the_least_advanced_pull_request() {
        let row =
            |state: &str, name: &str| json!({ "id": name, "on": true, "when": [{ "kind": "pr", "state": state, "target": "any" }], "actions": [{ "kind": "add", "value": name }] });
        let given = rules(json!({ "rules": [], "status": { "on": true, "repos": [], "rows": [row("shipped", "Done"), row("merged", "Merged"), row("open", "Open")] } }));
        let pr = |state: &str, shipped: bool| json!({ "state": state, "review": "none", "base": "dev", "shipped": shipped });
        let says = |requests: [Value; 2]| {
            let [a, b] = requests;
            let tags = |list: Value| outcome(&given, &subject(json!({ "pullRequests": list })), &[])["tags"].clone();
            let said = tags(json!([a, b]));
            assert_eq!(said, tags(json!([b, a])));
            said
        };
        assert_eq!(says([pr("open", false), pr("merged", false)]), json!(["Open"]));
        assert_eq!(says([pr("merged", true), pr("merged", false)]), json!(["Merged"]));
        assert_eq!(says([pr("merged", true), pr("merged", true)]), json!(["Done"]));
        assert_eq!(says([pr("closed", false), pr("merged", true)]), json!(["Done"]), "one given up does not hold the rest back");
    }

    /// never put back a tag taken off by hand, nor take off one added by hand, and go on with the others
    #[test]
    fn leaves_what_was_done_by_hand() {
        let none = subject(json!({ "manual": { "tags": true, "removed": ["In progress"] } }));
        assert_eq!(outcome(&status(true), &none, &["Acme"])["tags"], json!(["Acme"]));
        let request = json!([{ "state": "open", "review": "none", "base": "main" }]);
        let open = subject(json!({ "manual": { "tags": true, "removed": ["In progress"] }, "pullRequests": request }));
        assert_eq!(outcome(&status(true), &open, &["Acme"])["tags"], json!(["Acme", "To MEP"]));
        let added = subject(json!({ "manual": { "tags": true, "added": ["Done"] }, "pullRequests": request }));
        assert_eq!(outcome(&status(true), &added, &["Done", "In progress"])["tags"], json!(["Done", "To MEP"]));
    }

    /// apply the PR status only on the repositories chosen
    #[test]
    fn applies_the_status_on_the_repositories_chosen() {
        let mut given = status(true);
        given.status.as_mut().expect("status").repos = vec!["~/other".into()];
        assert_eq!(outcome(&given, &subject(json!({})), &[]), json!({ "tags": [] }));
    }

    /// read a PR review, leave the sessions changed by hand to them and give the section to the highest rule
    #[test]
    fn says_what_a_rule_reaches() {
        let fix: TagRule = serde_json::from_value(
            json!({ "id": "x", "on": true, "when": [{ "kind": "pr", "state": "changes", "target": "any" }], "actions": [{ "kind": "add", "value": "Fix" }] }),
        )
        .expect("a rule");
        let no_rules = TagRules { rules: Vec::new(), status: None };
        let asked = |manual: Value| subject(json!({ "pullRequests": [{ "state": "open", "review": "changes_requested" }], "manual": manual }));
        let reach = |rules: &TagRules, rule: &TagRule, subject: &RuleSubject| rule_reach(rules, &rule.when, &rule.actions, Some(&rule.id), subject, &relative);
        assert_eq!(reach(&no_rules, &fix, &asked(json!(null))), Reach::Yes);
        assert_eq!(reach(&no_rules, &fix, &asked(json!({ "tags": true, "removed": ["fix"] }))), Reach::Manual);
        assert_eq!(reach(&no_rules, &fix, &asked(json!({ "tags": true, "removed": ["Other"] }))), Reach::Yes);
        assert_eq!(reach(&no_rules, &fix, &subject(json!({}))), Reach::No);
        let filing = json!({ "id": "b", "on": true, "when": [{ "kind": "repo", "repos": ["~/work"] }], "actions": [{ "kind": "section", "value": "Later" }] });
        let mut first = filing.clone();
        first["id"] = json!("a");
        first["actions"] = json!([{ "kind": "section", "value": "Work" }]);
        let given = rules(json!({ "rules": [first, filing] }));
        assert_eq!(reach(&given, &given.rules[1], &subject(json!({}))), Reach::Above, "a higher rule gives the section");
        assert_eq!(reach(&given, &given.rules[0], &subject(json!({}))), Reach::Yes);
    }

    /// read saved rules, leaving out what is not valid
    #[test]
    fn reads_saved_rules() {
        let parsed = parse_tag_rules(&json!({
            "rules": [
                { "id": "r1", "when": [{ "kind": "text", "text": " PROJ- " }], "actions": [{ "kind": "add", "value": "a,b" }, { "kind": "nope", "value": "x" }] },
                { "id": "r1", "when": [{ "kind": "repo", "repos": [] }], "actions": [{ "kind": "add", "value": "x" }] },
                { "when": [{ "kind": "pr", "state": "weird" }], "actions": [{ "kind": "section", "value": "  Work  " }], "on": false },
            ],
            "status": { "repos": ["~/work", 3], "rows": [{ "when": [{ "kind": "run", "state": "idle" }], "actions": [{ "kind": "add", "value": "Idle" }] }] },
        }))
        .expect("rules");
        assert_eq!(parsed.rules.len(), 2);
        assert_eq!(
            serde_json::to_value(&parsed.rules[0]).expect("a rule"),
            json!({ "id": "r1", "on": true, "when": [{ "kind": "text", "text": "PROJ-", "fields": ["title", "branch", "message"] }], "actions": [{ "kind": "add", "value": "a b" }] })
        );
        assert_eq!(serde_json::to_value(&parsed.rules[1].when).expect("when"), json!([{ "kind": "pr", "state": "open", "target": "any" }]));
        assert!(!parsed.rules[1].on);
        assert_eq!(parsed.status.map(|status| status.repos), Some(vec!["~/work".to_owned()]));
        assert_eq!(parse_tag_rules(&json!("nope")), None);
    }

    /// list the repositories seen, by folder, with their sessions and working copies
    #[test]
    fn lists_the_repositories_seen() {
        let acme = acme();
        let copy = CodeRepo { root: format!("{HOME}/work/acme-api/.claude/worktrees/x"), main: acme.main.clone(), branch: None };
        let web = CodeRepo { root: format!("{HOME}/work/acme-web"), main: format!("{HOME}/work/acme-web"), branch: None };
        let seen = seen_repos([Some(&acme), Some(&copy), Some(&web), None], |a, b| a.cmp(b));
        assert_eq!(
            serde_json::to_value(seen).expect("folders"),
            json!([{ "folder": format!("{HOME}/work"), "count": 3, "repos": [{ "main": acme.main, "count": 2, "copies": 1 }, { "main": web.main, "count": 1, "copies": 0 }] }])
        );
    }
}
