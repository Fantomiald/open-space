//! src/state/search.test.ts.

use serde_json::{Value, json};

use super::{read, with};
use crate::protocol::{SearchHit, Session, SlashCommand};
use crate::state::list::search::*;
use crate::state::list::settings_index::{SettingEntry, SettingsSection};

fn pipelines() -> Vec<Pipeline> {
    let pipeline = |id: &str, name: &str, agents| Pipeline { id: id.into(), name: name.into(), agents };
    vec![pipeline("a", "Release", 3), pipeline("b", "Ticket", 4)]
}

#[derive(Default)]
struct Given {
    sessions: Vec<Session>,
    hits: Vec<SearchHit>,
    commands: Vec<SlashCommand>,
    actions: Vec<Action>,
    settings: Vec<SettingEntry>,
    pipelines: Vec<Pipeline>,
}

impl Given {
    fn search<'a>(&'a self, query: &'a str, filter: Filter) -> Vec<Group<'a>> {
        search_results(&SearchInput {
            query,
            filter,
            sessions: &self.sessions,
            hits: &self.hits,
            // the commands matching a word are found with the conversation's commands: here, those whose name holds it
            commands: &|word| self.commands.iter().filter(|command| command.name.contains(word)).collect(),
            actions: &self.actions,
            settings: &self.settings,
            pipelines: &self.pipelines,
            machine_name: &|id| (id == "abcd1234").then_some("Studio"),
        })
    }
}

fn with_pipelines() -> Given {
    Given { pipelines: pipelines(), ..Given::default() }
}

fn shape(groups: &[Group]) -> Vec<(GroupId, usize)> {
    groups.iter().map(|group| (group.id, group.results.len())).collect()
}

fn keys<'a>(groups: &'a [Group]) -> Vec<&'a str> {
    groups.iter().flat_map(|group| &group.results).map(|result| result.key.as_str()).collect()
}

/// the pipeline the query names comes first, its name left out of the request
#[test]
fn the_pipeline_the_query_names_comes_first() {
    let all = pipelines();
    let found: Vec<(&str, &str)> = launchable_pipelines(&all, "ticket gift card email").into_iter().map(|(pipeline, request)| (pipeline.id.as_str(), request)).collect();
    assert_eq!(found, [("b", "gift card email"), ("a", "ticket gift card email")]);
}

/// everything shows one pipeline to launch, the Pipelines filter all of them
#[test]
fn everything_shows_one_pipeline_the_filter_all_of_them() {
    let given = with_pipelines();
    let all = given.search("gift card email", Filter::All);
    assert_eq!(shape(&all), [(GroupId::Pipeline, 1)]);
    assert_eq!(given.search("gift card", Filter::Pipeline)[0].results.len(), 2);
    assert_eq!(filter_count(&all, Filter::Pipeline), 1);
}

/// a short search never puts a pipeline to launch first
#[test]
fn a_short_search_never_puts_a_pipeline_first() {
    let mut given = with_pipelines();
    assert!(given.search("theme", Filter::All).is_empty());
    given.settings = vec![SettingEntry { section: SettingsSection::Office, row: "theme", label: "Theme", section_label: "Appearance", words: String::new() }];
    assert_eq!(shape(&given.search("theme", Filter::All)), [(GroupId::Setting, 1)]);
    assert_eq!(given.search("ticket fix", Filter::All)[0].results.len(), 1);
}

/// nothing typed: the pipelines only under their filter
#[test]
fn nothing_typed_shows_the_pipelines_only_under_their_filter() {
    let given = with_pipelines();
    assert!(given.search("", Filter::All).is_empty());
    assert_eq!(given.search("", Filter::Pipeline)[0].results.len(), 2);
}

/// the request is only what looks like one: a name alone or a short search leaves it empty
#[test]
fn the_request_is_only_what_looks_like_one() {
    let given = with_pipelines();
    let request = |query: &'static str, filter| match given.search(query, filter)[0].results[0].found {
        Found::Pipeline { request, .. } => request.to_owned(),
        _ => panic!("a pipeline"),
    };
    assert_eq!(request("rev", Filter::Pipeline), "");
    assert_eq!(request("Review", Filter::Pipeline), "");
    assert_eq!(request(" release ", Filter::Pipeline), "");
    assert_eq!(request("release ajoute le mail", Filter::All), "ajoute le mail");
    assert_eq!(request("gift card email", Filter::All), "gift card email");
}

fn session(id: &str, more: Value) -> Session {
    read(with(json!({ "id": id, "name": id, "cwd": "/work/app", "stateSince": 0 }), more))
}

/// the sessions of a machine are found by its name
#[test]
fn the_sessions_of_a_machine_are_found_by_its_name() {
    let given = Given { sessions: vec![session("here", json!({})), session("abcd1234_s1", json!({ "machine": "abcd1234" }))], ..Given::default() };
    assert_eq!(keys(&given.search("studio", Filter::Session)), ["s:abcd1234_s1"]);
    assert_eq!(keys(&given.search("studio app", Filter::Session)), ["s:abcd1234_s1"]);
    let named = find_sessions(&given.sessions, "studio", |_| None);
    assert!(named.is_empty());
}

fn full() -> Given {
    let hit = |session: &str, seq: u64| read(json!({ "sessionId": session, "seq": seq, "at": 0, "who": "user", "snippet": "deploy", "start": 0, "length": 6 }));
    Given {
        sessions: vec![
            session("old", json!({ "lastMessage": "deploy done", "stateSince": 1 })),
            session("new", json!({ "title": "Fix", "stateSince": 2, "worktree": { "home": "/work/shop", "branch": "os/deploy" } })),
            session("tagged", json!({ "tags": ["Déploy"], "stateSince": 0 })),
        ],
        hits: vec![hit("old", 3), hit("gone", 4)],
        commands: vec![read(json!({ "name": "deploy" }))],
        actions: vec![Action { id: "new".into(), label: "New session".into(), words: "deploy launch".into() }],
        settings: vec![SettingEntry { section: SettingsSection::General, row: "sound", label: "Sound", section_label: "General", words: "deploy".into() }],
        pipelines: pipelines(),
    }
}

#[test]
fn every_kind_is_found_those_named_so_first_and_the_filter_keeps_one() {
    let given = full();
    let all = given.search("deploy", Filter::All);
    assert_eq!(keys(&all), ["s:tagged", "s:new", "s:old", "m:old:3", "c:deploy", "a:new", "p:sound"]);
    assert_eq!(keys(&given.search("deploy", Filter::Message)), ["m:old:3"]);
    assert_eq!(keys(&given.search("deploy", Filter::Action)), ["a:new", "p:sound"], "the settings count as actions");
    assert_eq!([Filter::All, Filter::Session, Filter::Action].map(|filter| filter_count(&all, filter)), [7, 3, 2]);
}

#[test]
fn a_slash_asks_for_the_commands_alone_and_nothing_typed_the_latest() {
    let given = full();
    assert!(is_command_query("  /dep"));
    assert_eq!(keys(&given.search("/dep now", Filter::All)), ["c:deploy"]);
    let nothing = given.search("", Filter::All);
    assert_eq!(nothing.iter().map(|group| group.id).collect::<Vec<_>>(), [GroupId::Recent, GroupId::Action]);
    assert_eq!(keys(&nothing), ["s:new", "s:old", "s:tagged", "a:new"]);
}
