//! What an agent may do through a mod (the MCP server's read_mod and act_on_mod, server/mod-actions.ts): the operations of
//! its service (services/), told in words, and what any mod's page saved. A service added there is reached here once it
//! describes its operations: nothing else is written for it.

use serde_json::{Value, json};
use shared::accounts::mods::{is_command_account, tool_of_mod};
use shared::types::{ModInfo, ModService};

pub struct ModAction {
    pub name: &'static str,
    pub writes: bool,
    pub does: &'static str,
    pub args: &'static [(&'static str, &'static str)],
}

const fn reads(name: &'static str, does: &'static str, args: &'static [(&'static str, &'static str)]) -> ModAction {
    ModAction { name, writes: false, does, args }
}

const fn writes(name: &'static str, does: &'static str, args: &'static [(&'static str, &'static str)]) -> ModAction {
    ModAction { name, writes: true, does, args }
}

const KEY: (&str, &str) = ("key", "the ticket's key, e.g. WEB-12");
const TICKETS: [ModAction; 16] = [
    reads("me", "Who the account is.", &[]),
    reads("tickets", "Lists tickets, the last changed first.", &[("mine", "true: only the user's"), ("query", "words of the title, or a key (optional)")]),
    reads("ticket", "A ticket whole: text, comments, moves (where it can go), fields (its own fields, with their name, kind, value and options).", &[KEY]),
    reads("moves", "Where a ticket can go now; needs: the fields a move asks for.", &[KEY]),
    reads("people", "Who a ticket can be given to.", &[KEY]),
    reads("projects", "Where a ticket can be created.", &[]),
    reads("kinds", "The kinds of ticket of a project.", &[("project", "its id, from projects")]),
    reads("needs", "The fields a new ticket must have.", &[("project", "its id, from projects"), ("kind", "its id, from kinds")]),
    writes(
        "set",
        "Fills or empties one of the ticket's fields, whatever it is called there.",
        &[
            KEY,
            ("field", "its name or id, e.g. \"Deliverable URL\""),
            ("value", "as its kind wants: text, number, address, date as YYYY-MM-DD, option by name, list of options; null empties it. For links, an address to add"),
        ],
    ),
    writes(
        "move",
        "Changes a ticket's status. When the service refuses, the answer names the fields to fill: ask again with set.",
        &[KEY, ("move", "the status wanted, by name, or a move's id"), ("set", "fields to fill first, {\"field name\": value} (optional)")],
    ),
    writes("assign", "Gives a ticket to someone.", &[KEY, ("person", "their id, from people or the ticket's own people; null for nobody")]),
    writes("prioritize", "Changes a ticket's priority.", &[KEY, ("priority", "its id, from the ticket's priorities")]),
    writes("label", "Adds or removes a label.", &[KEY, ("label", "the label"), ("on", "true to add, false to remove")]),
    writes("estimate", "Changes a ticket's points.", &[KEY, ("points", "a number, or null")]),
    writes("comment", "Writes a comment on a ticket, in the user's name.", &[KEY, ("text", "the comment")]),
    writes(
        "create",
        "Creates a ticket, given to the user.",
        &[
            ("project", "its id, from projects"),
            ("kind", "its id, from kinds"),
            ("title", "the title"),
            ("text", "the description (optional)"),
            ("set", "its other fields, {\"field name\": value} (optional)"),
        ],
    ),
];
const LINEAR_LACKS: [&str; 3] = ["me", "needs", "people"];

const ORGANIZATION: (&str, &str) = ("organization", "its slug, from setup");
const ERROR: (&str, &str) = ("id", "the issue's short id, e.g. WEB-1A");
const SENTRY: [ModAction; 8] = [
    reads("setup", "The organizations and projects of the account: call it first.", &[("organization", "a slug (optional)")]),
    reads(
        "issues",
        "Lists issues.",
        &[
            ORGANIZATION,
            ("project", "its slug (optional)"),
            ("status", "open, resolved or ignored"),
            ("mine", "true: only the user's"),
            ("text", "words searched (optional)"),
            ("sort", "date, new, freq or user"),
        ],
    ),
    reads("figures", "How many issues are new since yesterday, and how many are the user's.", &[ORGANIZATION, ("project", "its slug (optional)")]),
    reads("issue", "An issue and its last event: stack trace, breadcrumbs.", &[ORGANIZATION, ERROR]),
    reads("notes", "The comments on an issue.", &[ORGANIZATION, ERROR]),
    reads("members", "Who an issue can be given to.", &[ORGANIZATION, ("project", "its slug")]),
    writes(
        "change",
        "Resolves, reopens, ignores, assigns or prioritizes an issue.",
        &[
            ORGANIZATION,
            ERROR,
            ("kind", "resolve, reopen, ignore, assign or prioritize"),
            (
                "value",
                "resolve: \"next\" for the next release (optional); ignore: \"day\" or \"count\" (100 more times), else forever; assign: a key from members, \"\" for nobody; prioritize: high, medium or low",
            ),
        ],
    ),
    writes("note", "Writes a comment on an issue, in the user's name.", &[ORGANIZATION, ERROR, ("text", "the comment")]),
];

const STATE: (&str, &str) = ("state", "open (default) or closed");
const REPOS: (&str, &str) = ("repos", "a list of owner/repo (optional)");
const OWNERS: (&str, &str) = ("owners", "a list of owners (optional)");
const GITHUB: [ModAction; 4] = [
    reads("work", "What waits for the user, whatever the repository: the pull requests to review, their own, and the issues given to them or theirs.", &[]),
    reads("me", "Who the account is.", &[]),
    reads(
        "pulls",
        "Lists pull requests, with their checks and reviews.",
        &[("role", "author (default), review, assigned, involved, or all (with repos or owners)"), ("state", "open (default), closed or merged"), REPOS, OWNERS],
    ),
    reads("issues", "Lists issues.", &[("role", "author (default), assigned, involved, or all (with repos or owners)"), STATE, REPOS, OWNERS]),
];

const GITLAB: [ModAction; 1] =
    [reads("work", "What waits for the user, whatever the project: the merge requests to review, their own, and the issues given to them or theirs.", &[])];

/// The operations of a service, as told to an agent.
pub fn service_actions(service: &ModService) -> Vec<&'static ModAction> {
    match service {
        ModService::Jira => TICKETS.iter().collect(),
        ModService::Linear => TICKETS.iter().filter(|action| !LINEAR_LACKS.contains(&action.name)).collect(),
        ModService::Sentry => SENTRY.iter().collect(),
        ModService::Github => GITHUB.iter().collect(),
        ModService::Gitlab => GITLAB.iter().collect(),
        ModService::Other(_) => Vec::new(),
    }
}

/// What any mod's page saved with the kit's OpenSpace.store: a kanban's tasks, a list.
pub const SAVED: &str = "saved";
pub const SAVE: &str = "save";
const KEPT: [ModAction; 2] = [
    reads(SAVED, "What the mod's page saved: the names, or the value under one.", &[("name", "one of the names (optional)")]),
    writes(
        SAVE,
        "Replaces the value under a name, shown at once in the mod: read it first, and give it back whole in the same shape.",
        &[("name", "the name"), ("value", "the whole new value")],
    ),
];

/// Whether its service is reached from here: Jira by any connection, the others by an account of the Tools page or by the
/// command of their forge, a key being used by the mod's page alone.
pub fn is_reached(mod_: &ModInfo) -> bool {
    let Some(service) = &mod_.manifest.connection else { return false };
    let command = tool_of_mod(Some(service)).filter(|tool| is_command_account(tool));
    let given = mod_.uses.as_deref().filter(|uses| is_command_account(uses));
    mod_.connected && (*service == ModService::Jira || mod_.uses.is_some()) && command == given
}

pub fn actions_of(mod_: &ModInfo) -> Vec<&'static ModAction> {
    let mut actions = mod_.manifest.connection.as_ref().filter(|_| is_reached(mod_)).map(service_actions).unwrap_or_default();
    actions.extend(KEPT.iter());
    actions
}

/// The actions that write, or those that only read, as an agent reads them.
pub fn told_actions(actions: &[&ModAction], writing: bool) -> Vec<Value> {
    actions
        .iter()
        .filter(|action| action.writes == writing)
        .map(|action| {
            let mut told = json!({ "action": action.name, "does": action.does });
            if !action.args.is_empty() {
                told["args"] = action.args.iter().map(|&(name, means)| (name.to_owned(), Value::from(means))).collect::<serde_json::Map<_, _>>().into();
            }
            told
        })
        .collect()
}
