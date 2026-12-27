//! `src/state/commands.ts`: which slash commands the palette offers, in which order, and what a typed one asks for.
//! `provider` is the session's agent, none for Claude Code.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::protocol::{Effort, InspectView, SlashCommand};
use crate::rules::js;
use crate::rules::providers::{Capability, provider_can};
use crate::words::t;

/// Built-in commands that make no sense when Claude Code is driven from here: color changes the terminal prompt bar,
/// heapdump is memory diagnostics, fast is "not available in the Agent SDK", agents and extra-usage were removed and
/// renamed, workflow-launch-exec is internal. focus and rename are Snowkite's own.
const UNUSABLE_HERE: [&str; 6] = ["color", "heapdump", "fast", "agents", "extra-usage", "workflow-launch-exec"];

/// The view a message asks for ("/mcp" alone), which Snowkite draws instead of the text Claude Code gives: only on
/// Claude Code, which has them.
pub fn native_view(text: &str, provider: Option<&str>) -> Option<InspectView> {
    if !provider_can(provider, Capability::Views) {
        return None;
    }
    match js::trim(text) {
        "/mcp" => Some(InspectView::Mcp),
        "/context" => Some(InspectView::Context),
        "/usage" => Some(InspectView::Usage),
        _ => None,
    }
}

/// The values a command takes, offered once its name is typed: without one, Claude Code only answers "Usage: …".
fn options(command: &str) -> Option<&'static [&'static str]> {
    Some(match command {
        "effort" => &["low", "medium", "high", "xhigh", "max", "auto"],
        "model" => &["default", "opus", "sonnet", "haiku", "fable", "opusplan", "opus[1m]", "sonnet[1m]", "fable[1m]"],
        "advisor" => &["fable", "opus", "sonnet", "off"],
        "output-style" => &["default", "Proactive", "Concise", "Explanatory", "Learning"],
        _ => return None,
    })
}

fn option_words(command: &str, value: &str) -> Option<&'static str> {
    let words = &t().common.command_options;
    match command {
        "effort" => words.effort.get(value),
        "model" => words.model.get(value),
        "advisor" => words.advisor.get(value),
        "output-style" => words.output_style.get(value),
        _ => None,
    }
}

/// The values an argument hint lists, when its first group offers several: "[shape · audit|polish] [target]" gives
/// shape, audit, polish. A hint naming one thing ("<model>", "[target]") gives none.
pub fn hint_values(hint: &str) -> Vec<&str> {
    let Some(group) = js::trim(hint).strip_prefix(['[', '<']) else { return vec![] };
    let group = group.split([']', '>']).next().unwrap_or_default();
    let word = |value: &str| !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:-".contains(&byte));
    let values: Vec<&str> = group.split(['|', '·']).map(js::trim).filter(|value| word(value)).collect();
    if values.len() > 1 { values } else { vec![] }
}

/// The name to type: a plugin's skill by its short alias when it has one ("impeccable", not "impeccable:impeccable").
pub fn typed_name(command: &SlashCommand) -> &str {
    command.aliases.iter().flatten().find(|alias| !alias.contains(':')).unwrap_or(&command.name)
}

fn answers_to(command: &SlashCommand, name: &str) -> bool {
    command.name == name || command.aliases.iter().flatten().any(|alias| alias == name)
}

/// While `text` is a command with options and its value being typed ("/effort h"): the values to suggest, else none.
fn option_suggestions(commands: &[SlashCommand], text: &str) -> Vec<SlashCommand> {
    let Some((name, value)) = text.strip_prefix('/').and_then(|typed| typed.split_once(' ')) else { return vec![] };
    if name.is_empty() || name.contains(js::is_space) || value.contains(js::is_space) {
        return vec![];
    }
    let hint = commands.iter().find(|command| answers_to(command, name)).and_then(|command| command.argument_hint.as_deref());
    let values = options(name).map_or_else(|| hint.map(hint_values).unwrap_or_default(), <[&str]>::to_vec);
    let typed = value.to_lowercase();
    values
        .into_iter()
        .filter(|value| value.to_lowercase().starts_with(&typed))
        .map(|value| SlashCommand { name: format!("{name} {value}"), description: option_words(name, value).map(str::to_owned), ..SlashCommand::default() })
        .collect()
}

/// Internal commands (`__name`) and MCP prompts (`mcp__server__prompt`) are not meant to be typed.
pub fn is_offered(command: &SlashCommand) -> bool {
    !command.name.starts_with("__") && !command.name.starts_with("mcp__") && !UNUSABLE_HERE.contains(&command.name.as_str())
}

/// How well a command's name fits what is typed: the name itself, then a name (or a plugin command's own part, after
/// "plugin:") starting with it, then one containing it, then a match in the description only.
fn closeness(command: &SlashCommand, word: &str) -> u8 {
    let name = command.name.to_lowercase();
    if word.is_empty() || name == word {
        0
    } else if name.starts_with(word) || name.rsplit(':').next().is_some_and(|own| own.starts_with(word)) {
        1
    } else if name.contains(word) {
        2
    } else {
        3
    }
}

/// The offered commands matching `query` (every word, in the name or the description): the closest names first, the
/// plugins' ("plugin:command", the user's own tools) first among equals.
pub fn find_commands<'a>(commands: &'a [SlashCommand], query: &str) -> Vec<&'a SlashCommand> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split(js::is_space).filter(|word| !word.is_empty()).collect();
    let mut found: Vec<&SlashCommand> = commands
        .iter()
        .filter(|command| {
            let text = format!("{} {}", command.name, command.description.as_deref().unwrap_or_default()).to_lowercase();
            is_offered(command) && words.iter().all(|word| text.contains(word))
        })
        .collect();
    // stable: among equals, the order given
    found.sort_by_cached_key(|command| (closeness(command, words.first().copied().unwrap_or_default()), !command.name.contains(':')));
    found
}

/// Snowkite's own commands, done by the window instead of Claude Code: those it only takes in a terminal, and those
/// Snowkite has a button for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnName {
    Btw,
    Tag,
    SessionTag,
    Rename,
    Plan,
    Review,
    Copy,
    Export,
    Diff,
    Cost,
    Fork,
    RemoteControl,
    Stop,
    Secret,
    Resume,
    Stats,
    Status,
    Help,
    ReleaseNotes,
    Login,
    Logout,
}

/// What follows the name.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Takes {
    Nothing,
    Optional,
    Required,
}

struct Own {
    name: OwnName,
    typed: &'static str,
    takes: Takes,
    /// it acts on a session, so the search palette offers it only for one
    session: bool,
    aliases: &'static [&'static str],
    needs: Option<Capability>,
}

/// In the order they are offered.
const OWN_COMMANDS: [Own; 21] = {
    const fn own(name: OwnName, typed: &'static str, takes: Takes, session: bool) -> Own {
        Own { name, typed, takes, session, aliases: &[], needs: None }
    }
    use Takes::{Nothing, Optional, Required};
    [
        Own { needs: Some(Capability::Aside), ..own(OwnName::Btw, "btw", Required, true) },
        own(OwnName::Tag, "tag", Optional, true),
        own(OwnName::SessionTag, "session-tag", Nothing, true),
        own(OwnName::Rename, "rename", Optional, true),
        own(OwnName::Plan, "plan", Optional, true),
        Own { needs: Some(Capability::SlashCommands), ..own(OwnName::Review, "review", Optional, true) },
        own(OwnName::Copy, "copy", Optional, true),
        own(OwnName::Export, "export", Nothing, true),
        own(OwnName::Diff, "diff", Nothing, true),
        Own { needs: Some(Capability::Views), ..own(OwnName::Cost, "cost", Nothing, true) },
        Own { needs: Some(Capability::Duplicate), aliases: &["branch"], ..own(OwnName::Fork, "fork", Nothing, true) },
        Own { needs: Some(Capability::Remote), aliases: &["rc"], ..own(OwnName::RemoteControl, "remote-control", Nothing, true) },
        own(OwnName::Stop, "stop", Nothing, true),
        Own { aliases: &["secrets", "key", "cle"], ..own(OwnName::Secret, "secret", Optional, true) },
        own(OwnName::Resume, "resume", Nothing, false),
        own(OwnName::Stats, "stats", Nothing, false),
        own(OwnName::Status, "status", Nothing, false),
        own(OwnName::Help, "help", Nothing, false),
        own(OwnName::ReleaseNotes, "release-notes", Nothing, false),
        own(OwnName::Login, "login", Nothing, false),
        own(OwnName::Logout, "logout", Nothing, false),
    ]
};

fn offered_to(command: &Own, provider: Option<&str>) -> bool {
    command.needs.is_none_or(|needs| provider_can(provider, needs))
}

/// What it does and what it takes, in words. `search_keys`: the search's shortcut as shown, which /help tells.
fn own_words(name: OwnName, search_keys: &str) -> (String, Option<&'static str>) {
    let words = &t().common.own_commands;
    let (description, hint) = match name {
        OwnName::Btw => (words.btw.description, Some(words.btw.argument_hint)),
        OwnName::Tag => (words.tag.description, Some(words.tag.argument_hint)),
        OwnName::SessionTag => (words.session_tag.description, None),
        OwnName::Rename => (words.rename.description, Some(words.rename.argument_hint)),
        OwnName::Plan => (words.plan.description, Some(words.plan.argument_hint)),
        OwnName::Review => (words.review.description, Some(words.review.argument_hint)),
        OwnName::Copy => (words.copy.description, Some(words.copy.argument_hint)),
        OwnName::Export => (words.export.description, None),
        OwnName::Diff => (words.diff.description, None),
        OwnName::Cost => (words.cost.description, None),
        OwnName::Fork => (words.fork.description, None),
        OwnName::RemoteControl => (words.remote_control.description, None),
        OwnName::Stop => (words.stop.description, None),
        OwnName::Secret => (words.secret.description, Some(words.secret.argument_hint)),
        OwnName::Resume => (words.resume.description, None),
        OwnName::Stats => (words.stats.description, None),
        OwnName::Status => (words.status.description, None),
        OwnName::Help => return ((words.help.description)(search_keys), None),
        OwnName::ReleaseNotes => (words.release_notes.description, None),
        OwnName::Login => (words.login.description, None),
        OwnName::Logout => (words.logout.description, None),
    };
    (description.to_owned(), hint)
}

/// Snowkite's commands (only those that need none when there is no session) before Claude Code's, which they replace.
pub fn with_own_commands(commands: &[SlashCommand], in_session: bool, search_keys: &str, provider: Option<&str>) -> Vec<SlashCommand> {
    let own = OWN_COMMANDS.iter().filter(|command| (in_session || !command.session) && offered_to(command, provider)).map(|command| {
        let (description, hint) = own_words(command.name, search_keys);
        SlashCommand {
            name: command.typed.to_owned(),
            description: Some(description),
            argument_hint: hint.map(str::to_owned),
            aliases: (!command.aliases.is_empty()).then(|| command.aliases.iter().map(|&alias| alias.to_owned()).collect()),
        }
    });
    let theirs = if provider_can(provider, Capability::SlashCommands) { commands } else { &[] };
    own.chain(theirs.iter().filter(|command| OWN_COMMANDS.iter().all(|own| own.typed != command.name)).cloned()).collect()
}

/// The commands of a session on an agent: the agent's own first, as a plugin's come first under Claude Code (else
/// Snowkite's own fill the suggestions and push them out), those named like one of `base` hidden by it.
pub fn session_commands(base: &[SlashCommand], agent: &[SlashCommand]) -> Vec<SlashCommand> {
    agent.iter().filter(|command| base.iter().all(|each| each.name != command.name)).chain(base).cloned().collect()
}

#[derive(Debug, PartialEq)]
pub struct OwnCommand {
    pub name: OwnName,
    pub argument: String,
}

/// A Snowkite command typed alone or with what it takes ("/tag front", "/focus"), else none: the text goes to Claude Code.
pub fn own_command(text: &str, provider: Option<&str>) -> Option<OwnCommand> {
    let typed = js::trim(text).strip_prefix('/')?;
    let (name, argument) = typed.split_once(js::is_space).unwrap_or((typed, ""));
    let argument = js::trim(argument);
    let own = OWN_COMMANDS.iter().find(|own| own.typed == name || own.aliases.contains(&name))?;
    let refused = match own.takes {
        Takes::Nothing => !argument.is_empty(),
        Takes::Required => argument.is_empty(),
        Takes::Optional => false,
    };
    (!refused && offered_to(own, provider)).then(|| OwnCommand { name: own.name, argument: argument.to_owned() })
}

/// While `text` is a command name being typed ("/ki", before any space): the commands to suggest, else the values of
/// the command typed.
pub fn command_suggestions(commands: &[SlashCommand], text: &str) -> Vec<SlashCommand> {
    match text.strip_prefix('/').filter(|typed| !typed.contains(js::is_space)) {
        Some(typed) => find_commands(commands, typed).into_iter().cloned().collect(),
        None => option_suggestions(commands, text),
    }
}

/// What "/model <name>" or "/effort <level>" asks for: Snowkite changes the session itself, so that it keeps the choice
/// when its process is launched again.
#[derive(Debug, PartialEq)]
pub enum Tuning {
    /// '' : the default
    Model(String),
    /// none: the default, which "/effort auto" asks for
    Effort(Option<Effort>),
}

pub fn tuning(text: &str, provider: Option<&str>) -> Option<Tuning> {
    let (command, value) = js::trim(text).strip_prefix('/')?.split_once(js::is_space)?;
    let value = js::trim(value);
    if value.contains(js::is_space) {
        return None;
    }
    match command {
        "model" => Some(Tuning::Model(if value == "default" { String::new() } else { value.to_owned() })),
        "effort" if provider_can(provider, Capability::Effort) => match Effort::from(value) {
            _ if value == "auto" => Some(Tuning::Effort(None)),
            Effort::Other(_) => None,
            effort => Some(Tuning::Effort(Some(effort))),
        },
        _ => None,
    }
}

/// The command being typed where the caret is (`caret` in UTF-16 units), at the start of the message or after a space
/// in the middle of it ("do it with /impec", "/impeccable po"): where it starts, in the same units, and its text.
pub fn command_at(text: &str, caret: usize) -> Option<(usize, &str)> {
    // "/a b" mid-sentence is a value only when "/a" is the whole first word (see option_suggestions)
    static TYPED: LazyLock<Regex> = LazyLock::new(|| {
        let spaces = js::SPACES;
        js::regex(&format!("(?:^|[{spaces}])(/[^{spaces}]*(?: [^{spaces}]*)?)$"))
    });
    let head = &text[..js::byte_at(text, caret)];
    let typed = TYPED.captures(head).ok()??.get(1)?;
    Some((js::len(&head[..typed.start()]), typed.as_str()))
}

/// The question of a "/btw <question>" message (empty when there is none yet), or none for any other message.
pub fn aside_question(text: &str) -> Option<&str> {
    let rest = js::trim(text).strip_prefix("/btw")?;
    (rest.is_empty() || rest.starts_with(js::is_space)).then(|| js::trim(rest))
}

#[cfg(test)]
mod tests;
