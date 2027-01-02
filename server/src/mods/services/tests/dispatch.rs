//! mod-services.test.ts, and that every action an agent is told of has its operation.

use std::rc::Rc;

use serde_json::{Value, json};
use shared::accounts::mods::read_manifest;
use shared::types::{Forge, ModInfo, ModRefusal, ModService, Num, Secret, WorkFailure, WorkItem};

use super::super::{Deps, Fetch, Fetched, Gh, Kept, ServiceError, Unreachable, call_service};
use super::{Fake, table};
use crate::git::changes::run::CliResult;
use crate::mods::actions::service_actions;

struct Nothing;

impl Fetch for Nothing {
    async fn send(&self, _: &str, _: &str, _: &[(&str, &str)], _: Vec<u8>) -> Result<Fetched, Unreachable> {
        Err(Unreachable)
    }
}

impl Gh for Nothing {
    async fn run(&self, _: &[String]) -> Result<CliResult, ServiceError> {
        Ok(CliResult { code: 1, stdout: String::new(), stderr: "no".to_owned(), missing: false })
    }
}

struct Made(Vec<(String, String)>);

impl Deps for Made {
    type Tool = Fake;
    type Web = Nothing;
    type Cli = Nothing;

    fn env_of(&self, _: &str) -> Vec<(String, String)> {
        self.0.clone()
    }

    fn tool(&self, _: &str) -> Fake {
        Fake::new(&[], table(json!({})))
    }

    fn web(&self) -> Nothing {
        Nothing
    }

    fn gh(&self) -> Nothing {
        Nothing
    }

    async fn work(&self, forge: &Forge) -> Option<Result<(Vec<WorkItem>, Vec<WorkFailure>), String>> {
        (*forge == Forge::Gitlab).then(|| Ok((Vec::new(), Vec::new())))
    }

    fn kept(&self) -> Rc<Kept> {
        Rc::new(Kept::default())
    }
}

fn mod_(connection: Option<&str>, uses: Option<&str>, connected: bool) -> ModInfo {
    ModInfo {
        manifest: read_manifest(&json!({ "connection": connection }), "x"),
        id: "x".to_owned(),
        folder: "/mods/x".to_owned(),
        url: Secret::from(String::new()),
        version: Num(0.0),
        unread: false,
        data_at: None,
        added_at: Num(0.0),
        opened: false,
        env_set: Vec::new(),
        uses: uses.map(str::to_owned),
        connected,
        file_states: Vec::new(),
        making: None,
        made_in: None,
    }
}

async fn reason(target: Option<&ModInfo>, operation: &str) -> Option<ModRefusal> {
    call_service(target, operation, &Default::default(), &Made(Vec::new())).await.reason
}

#[tokio::test]
async fn goes_nowhere_until_the_user_connected_the_mod() {
    assert_eq!(reason(None, "pulls").await, Some(ModRefusal::Disconnected));
    assert_eq!(reason(Some(&mod_(Some("jira"), None, false)), "pulls").await, Some(ModRefusal::Disconnected));
    assert_eq!(reason(Some(&mod_(None, None, true)), "pulls").await, Some(ModRefusal::Disconnected));
    assert_eq!(reason(Some(&mod_(Some("sentry"), None, true)), "pulls").await, Some(ModRefusal::Disconnected), "one the server does not speak to");
}

#[tokio::test]
async fn reads_github_only_for_a_mod_the_user_allowed_to_not_one_given_another_account() {
    assert_eq!(reason(Some(&mod_(Some("github"), Some("aaaaaaaaaaaaaaaa"), true)), "pulls").await, Some(ModRefusal::Disconnected));
    assert_eq!(reason(Some(&mod_(Some("github"), Some("gh"), true)), "pulls").await, Some(ModRefusal::Failed), "gh said no");
    assert_eq!(reason(Some(&mod_(Some("gitlab"), Some("gh"), true)), "work").await, Some(ModRefusal::Disconnected));
    assert_eq!(reason(Some(&mod_(Some("github"), Some("gh"), true)), "work").await, Some(ModRefusal::Disconnected), "off in the settings");
    let answer = call_service(Some(&mod_(Some("gitlab"), Some("glab"), true)), "work", &Default::default(), &Made(Vec::new())).await;
    assert_eq!(answer.value, Some(json!({ "items": [], "failed": [] })));
}

#[tokio::test]
async fn knows_only_the_named_operations() {
    for name in ["nope", "constructor", "toString", "__proto__"] {
        assert_eq!(reason(Some(&mod_(Some("jira"), None, true)), name).await, Some(ModRefusal::Failed), "{name}");
    }
}

#[tokio::test]
async fn has_an_operation_for_each_action_an_agent_is_told_of() {
    let unknown = |answer: &shared::types::ModAnswer, name: &str| answer.message.as_deref() == Some(&(crate::i18n::st().mods.services.unknown)(name));
    let services = [
        ("jira", Some("a"), ModService::Jira),
        ("jira", None, ModService::Jira),
        ("linear", Some("a"), ModService::Linear),
        ("sentry", Some("a"), ModService::Sentry),
        ("github", Some("gh"), ModService::Github),
        ("gitlab", Some("glab"), ModService::Gitlab),
    ];
    for (connection, uses, service) in services {
        for action in service_actions(&service) {
            // Jira by a key knows one more than by a connection: the same names
            let answer = call_service(Some(&mod_(Some(connection), uses, true)), action.name, &Default::default(), &Made(Vec::new())).await;
            assert!(!unknown(&answer, action.name), "{connection} {uses:?} {}", action.name);
        }
    }
    assert_eq!(
        [ModService::Jira, ModService::Linear, ModService::Sentry, ModService::Github, ModService::Gitlab].map(|service| service_actions(&service).len()),
        [16, 13, 8, 4, 1]
    );
}

#[tokio::test]
async fn answers_with_the_value_or_why_not() {
    let deps = Made(Vec::new());
    let answer = call_service(Some(&mod_(Some("jira"), Some("a"), true)), "me", &Default::default(), &deps).await;
    let said: Value = serde_json::to_value(&answer).unwrap();
    assert_eq!(said["ok"], false);
    assert!(said["message"].is_string() && said.get("value").is_none(), "{said}");
}
