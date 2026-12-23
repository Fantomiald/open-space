//! What the search palette finds, in which order (src/state/search.ts). The commands matching a word are found with the
//! conversation's commands: they are given (`SearchInput::commands`).

use std::collections::HashMap;

use super::queue::display_name;
use super::settings_index::SettingEntry;
use super::worktrees::shown_folder;
use crate::help::format::folder_name;
use crate::protocol::{SearchHit, Session, SlashCommand};
use crate::rules::js;
use crate::rules::search::matches_all;

/// The chips over the results: everything, or one kind (the settings count as actions).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Session,
    Message,
    Pipeline,
    Command,
    Action,
}

impl Filter {
    /// In the order of the chips.
    pub const ALL: [Self; 6] = [Self::All, Self::Session, Self::Message, Self::Pipeline, Self::Command, Self::Action];

    fn keeps(self, group: GroupId) -> bool {
        match self {
            Self::All => group != GroupId::Recent,
            Self::Session => group == GroupId::Session,
            Self::Message => group == GroupId::Message,
            Self::Pipeline => group == GroupId::Pipeline,
            Self::Command => group == GroupId::Command,
            Self::Action => matches!(group, GroupId::Action | GroupId::Setting),
        }
    }
}

/// The heading of a group of results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupId {
    Recent,
    Session,
    Message,
    Command,
    Action,
    Setting,
    Pipeline,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub id: String,
    pub label: String,
    pub words: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pipeline {
    pub id: String,
    pub name: String,
    pub agents: usize,
}

#[derive(Debug)]
pub enum Found<'a> {
    Session {
        session: &'a Session,
    },
    Message {
        session: &'a Session,
        hit: &'a SearchHit,
    },
    /// `request`: what of the query is given to the pipeline
    Pipeline {
        pipeline: &'a Pipeline,
        request: &'a str,
    },
    Command {
        command: &'a SlashCommand,
    },
    Action {
        action: &'a Action,
    },
    Setting {
        entry: &'a SettingEntry,
    },
}

#[derive(Debug)]
pub struct SearchResult<'a> {
    /// tells it apart in the list
    pub key: String,
    pub found: Found<'a>,
}

#[derive(Debug)]
pub struct Group<'a> {
    pub id: GroupId,
    pub results: Vec<SearchResult<'a>>,
}

const MAX_SESSIONS: usize = 8;
const MAX_MESSAGES: usize = 24;
const MAX_PIPELINES: usize = 8;
const MAX_COMMANDS: usize = 6;
const MAX_SLASH: usize = 60;
const MAX_ACTIONS: usize = 6;
const MAX_SETTINGS: usize = 6;
const MAX_RECENT: usize = 6;

/// The query asks for commands: it starts with "/".
pub fn is_command_query(query: &str) -> bool {
    js::trim(query).starts_with('/')
}

fn session_text(session: &Session, machine_name: Option<&str>) -> String {
    let tags = session.tags.iter().flatten().map(String::as_str);
    let parts = [Some(display_name(&session.name, session.title.as_deref())), machine_name].into_iter().flatten().chain(tags).chain([
        folder_name(shown_folder(session)),
        session.worktree.as_ref().map_or("", |worktree| &worktree.branch),
        &session.command,
        &session.last_message,
    ]);
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Sessions whose name, machine, tags, folder, last command or last words hold every word; those named so first, then
/// the latest.
pub fn find_sessions<'a, 'n>(sessions: &'a [Session], query: &str, machine_name: impl Fn(&str) -> Option<&'n str>) -> Vec<&'a Session> {
    let named = |session: &Session| {
        let tags: Vec<&str> = session.tags.iter().flatten().map(String::as_str).collect();
        matches_all(&format!("{} {}", display_name(&session.name, session.title.as_deref()), tags.join(" ")), query)
    };
    let mut found: Vec<(bool, &Session)> = sessions
        .iter()
        .filter(|session| matches_all(&session_text(session, session.machine.as_deref().and_then(&machine_name)), query))
        .map(|session| (named(session), session))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.state_since.total_cmp(&a.1.state_since)));
    found.into_iter().map(|(_, session)| session).collect()
}

fn starts_with_name(typed: &str, pipeline: &Pipeline) -> bool {
    typed.to_lowercase().starts_with(&format!("{} ", pipeline.name.to_lowercase()))
}

fn looks_like_request(typed: &str, pipelines: &[Pipeline]) -> bool {
    typed.split_whitespace().count() >= 3 || pipelines.iter().any(|pipeline| starts_with_name(typed, pipeline))
}

fn request_for<'a>(typed: &'a str, pipeline: &Pipeline) -> &'a str {
    if typed.to_lowercase() == js::trim(&pipeline.name).to_lowercase() {
        ""
    } else if starts_with_name(typed, pipeline) {
        js::trim(&typed[js::byte_at(typed, js::len(&pipeline.name))..])
    } else if looks_like_request(typed, std::slice::from_ref(pipeline)) {
        typed
    } else {
        ""
    }
}

/// Every pipeline, the one the query names first, with what would be asked of it.
pub fn launchable_pipelines<'a>(pipelines: &'a [Pipeline], query: &'a str) -> Vec<(&'a Pipeline, &'a str)> {
    let typed = js::trim(query);
    let named = |pipeline: &Pipeline| typed.to_lowercase().starts_with(&pipeline.name.to_lowercase()) || matches_all(&pipeline.name, typed);
    let (mut first, rest): (Vec<&Pipeline>, Vec<&Pipeline>) = pipelines.iter().partition(|pipeline| named(pipeline));
    first.extend(rest);
    first.into_iter().map(|pipeline| (pipeline, request_for(typed, pipeline))).collect()
}

/// `'f`: what finds the commands and names the machines is only asked while searching.
pub struct SearchInput<'a, 'f> {
    pub query: &'a str,
    pub filter: Filter,
    pub sessions: &'a [Session],
    /// the server's matches in the threads
    pub hits: &'a [SearchHit],
    /// the commands matching a word, the closest first
    pub commands: &'f dyn Fn(&str) -> Vec<&'a SlashCommand>,
    pub actions: &'a [Action],
    pub settings: &'a [SettingEntry],
    pub pipelines: &'a [Pipeline],
    pub machine_name: &'f dyn Fn(&str) -> Option<&'a str>,
}

fn session_results<'a>(sessions: impl IntoIterator<Item = &'a Session>, max: usize) -> Vec<SearchResult<'a>> {
    sessions.into_iter().take(max).map(|session| SearchResult { key: format!("s:{}", session.id), found: Found::Session { session } }).collect()
}

fn command_results<'a>(commands: Vec<&'a SlashCommand>, max: usize) -> Vec<SearchResult<'a>> {
    commands.into_iter().take(max).map(|command| SearchResult { key: format!("c:{}", command.name), found: Found::Command { command } }).collect()
}

fn action_results<'a>(actions: impl IntoIterator<Item = &'a Action>, max: usize) -> Vec<SearchResult<'a>> {
    actions.into_iter().take(max).map(|action| SearchResult { key: format!("a:{}", action.id), found: Found::Action { action } }).collect()
}

fn pipeline_results<'a>(input: &SearchInput<'a, '_>) -> Vec<SearchResult<'a>> {
    let max = if input.filter == Filter::Pipeline { MAX_PIPELINES } else { 1 };
    launchable_pipelines(input.pipelines, input.query)
        .into_iter()
        .take(max)
        .map(|(pipeline, request)| SearchResult { key: format!("t:{}", pipeline.id), found: Found::Pipeline { pipeline, request } })
        .collect()
}

/// Everything the palette shows for the query: with nothing typed, the latest sessions and the actions; with "/", the
/// commands alone; otherwise every kind, kept to the chosen filter.
pub fn search_results<'a>(input: &SearchInput<'a, '_>) -> Vec<Group<'a>> {
    let typed = js::trim(input.query);
    let group = |id, results| Group { id, results };
    if let Some(command) = typed.strip_prefix('/') {
        let name = command.split(char::is_whitespace).next().unwrap_or_default();
        return vec![group(GroupId::Command, command_results((input.commands)(name), MAX_SLASH))];
    }
    let filter = input.filter;
    if typed.is_empty() {
        let mut recent: Vec<&Session> = input.sessions.iter().collect();
        recent.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
        let mut groups = Vec::new();
        if matches!(filter, Filter::All | Filter::Session) {
            groups.push(group(GroupId::Recent, session_results(recent, MAX_RECENT)));
        }
        if filter == Filter::Pipeline {
            groups.push(group(GroupId::Pipeline, pipeline_results(input)));
        }
        if matches!(filter, Filter::All | Filter::Action) {
            groups.push(group(GroupId::Action, action_results(input.actions, usize::MAX)));
        }
        groups.retain(|group| !group.results.is_empty());
        return groups;
    }
    let by_id: HashMap<&str, &Session> = input.sessions.iter().map(|session| (session.id.as_str(), session)).collect();
    let messages = input
        .hits
        .iter()
        .filter_map(|hit| {
            by_id.get(hit.session_id.as_str()).map(|&session| SearchResult { key: format!("m:{}:{}", hit.session_id, hit.seq), found: Found::Message { session, hit } })
        })
        .take(MAX_MESSAGES)
        .collect();
    let settings = input
        .settings
        .iter()
        .filter(|entry| matches_all(&format!("{} {} {}", entry.label, entry.section_label, entry.words), typed))
        .take(MAX_SETTINGS)
        .map(|entry| SearchResult { key: format!("p:{}", entry.row), found: Found::Setting { entry } })
        .collect();
    let pipelines = if filter == Filter::Pipeline || looks_like_request(typed, input.pipelines) { pipeline_results(input) } else { Vec::new() };
    let mut groups = vec![
        group(GroupId::Session, session_results(find_sessions(input.sessions, typed, input.machine_name), MAX_SESSIONS)),
        group(GroupId::Message, messages),
        group(GroupId::Command, command_results((input.commands)(typed), MAX_COMMANDS)),
        group(GroupId::Action, action_results(input.actions.iter().filter(|action| matches_all(&format!("{} {}", action.label, action.words), typed)), MAX_ACTIONS)),
        group(GroupId::Setting, settings),
        group(GroupId::Pipeline, pipelines),
    ];
    groups.retain(|group| !group.results.is_empty() && filter.keeps(group.id));
    groups
}

/// How many results a chip would show, for the count on it (nothing typed and "/" show none).
pub fn filter_count(groups: &[Group], filter: Filter) -> usize {
    groups.iter().filter(|group| filter.keeps(group.id)).map(|group| group.results.len()).sum()
}
