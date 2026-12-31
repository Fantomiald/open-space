//! What a session is told of itself, and the notes written at the head of its next message.

use shared::accounts::providers::provider_name;
use shared::types::{AddedAgent, WorkerCli, WorktreeInfo};

use crate::base::text;
use crate::i18n::{Place, st};

/// The ways of an agent: its prompt and its skills.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ways {
    pub prompt: String,
    pub skills: Vec<String>,
}

/// What the identity of a session is made of. `user`: their first name; `note`: what they want every agent to know.
#[derive(Default, Clone, Copy)]
pub struct Identity<'a> {
    pub name: &'a str,
    pub user: &'a str,
    pub note: &'a str,
    pub worktree: Option<&'a WorktreeInfo>,
    pub browser: bool,
    pub shared: bool,
    pub chrome: bool,
    pub run: bool,
    pub pending: bool,
    pub workers: &'a [WorkerCli],
    pub ways: Option<&'a Ways>,
    /// the rules the user wrote for the other agents
    pub rules: &'a str,
    pub image_workers: &'a [WorkerCli],
    pub added_agents: &'a [AddedAgent],
}

/// Each session is told its own name, so that it answers to it instead of calling itself Claude, and to keep its messages
/// short.
pub fn identity_prompt(identity: &Identity<'_>) -> String {
    let prompt = &st().prompt;
    let user = text::trim(identity.user);
    let mut parts = vec![(prompt.identity)(identity.name, user, text::trim(identity.note), identity.browser, identity.shared, identity.chrome)];
    if identity.pending {
        parts.extend([(prompt.pending)(user), prompt.show_result.to_owned(), (prompt.mods)(user), prompt.pull_requests.to_owned()]);
    }
    if !identity.workers.is_empty() {
        let (names, gemini, images) = worker_words(identity.workers, identity.image_workers, identity.added_agents);
        parts.push((prompt.workers)(&names, gemini, &images));
    }
    if let Some(worktree) = identity.worktree {
        parts.push((prompt.worktree)(place(worktree)));
    }
    if identity.run {
        parts.push(prompt.run.to_owned());
    }
    if let Some(ways) = identity.ways.filter(|ways| !text::trim(&ways.prompt).is_empty()) {
        parts.push((prompt.ways)(text::trim(&ways.prompt), &ways.skills));
    }
    if !identity.rules.is_empty() {
        parts.push(identity.rules.to_owned());
    }
    parts.join("\n\n")
}

/// What a session on another agent is told of itself.
#[derive(Default, Clone, Copy)]
pub struct AcpIdentity<'a> {
    pub name: &'a str,
    pub provider: &'a str,
    pub user: &'a str,
    pub note: &'a str,
    pub pending: bool,
    pub ways: Option<&'a Ways>,
    pub role: &'a str,
    /// the rules the user wrote for the other agents, and the notes they all take
    pub memory: &'a str,
    pub worktree: Option<&'a WorktreeInfo>,
    pub run: bool,
    pub browser: bool,
    pub shared: bool,
    pub added_agents: &'a [AddedAgent],
}

pub fn acp_identity_prompt(identity: &AcpIdentity<'_>) -> String {
    let prompt = &st().prompt;
    let user = text::trim(identity.user);
    let label = provider_name(identity.provider, identity.added_agents, st().workers.custom_agent);
    let mut parts = Vec::new();
    if !text::trim(identity.role).is_empty() {
        parts.push(text::trim(identity.role).to_owned());
    }
    parts.push((prompt.acp_identity)(identity.name, &label, user, text::trim(identity.note)));
    if identity.browser {
        parts.push((prompt.acp_browser)(user, identity.shared));
    }
    if identity.pending {
        parts.extend([(prompt.pending)(user), prompt.show_result.to_owned(), prompt.pull_requests.to_owned()]);
    }
    if let Some(worktree) = identity.worktree {
        parts.push((prompt.worktree)(place(worktree)));
    }
    if identity.run && identity.pending {
        parts.push(prompt.run.to_owned());
    }
    if let Some(ways) = identity.ways.filter(|ways| !text::trim(&ways.prompt).is_empty()) {
        parts.push((prompt.ways)(text::trim(&ways.prompt), &[]));
    }
    if !identity.memory.is_empty() {
        parts.push(identity.memory.to_owned());
    }
    parts.join("\n\n")
}

/// Told once to a conversation started before it had workers to delegate to.
pub fn workers_note(workers: &[WorkerCli], image_workers: &[WorkerCli], added_agents: &[AddedAgent]) -> String {
    let (names, gemini, images) = worker_words(workers, image_workers, added_agents);
    (st().prompt.workers_note)(&names, gemini, &images)
}

/// Told once to a conversation started before it heard of Snowkite's mods, with the Claude Code mods it made (`found`).
pub fn mods_note(user: &str, found: &[String]) -> String {
    (st().prompt.mods_note)(text::trim(user), &found.join(", "))
}

/// Told in the next message when a session moved since its conversation started: into its worktree, or back to the main
/// checkout `cwd`.
pub fn place_note(cwd: &str, worktree: Option<&WorktreeInfo>) -> String {
    match worktree {
        Some(worktree) => (st().prompt.into_worktree)(place(worktree)),
        None => (st().prompt.back_home)(cwd),
    }
}

/// Told in the next message when a session was renamed, or started before sessions had names.
pub fn rename_note(name: &str) -> String {
    (st().prompt.rename)(name)
}

/// Told once to a conversation started before it had the shared browser.
pub fn shared_browser_note(user: &str) -> String {
    (st().prompt.shared_browser_note)(text::trim(user))
}

/// Told once to a conversation whose process now has the user's own Chrome instead.
pub fn chrome_note(user: &str) -> String {
    (st().prompt.chrome_note)(text::trim(user))
}

/// Told once to a conversation started before Snowkite had os-secret.
pub fn secrets_note(user: &str) -> String {
    (st().prompt.secrets_note)(text::trim(user))
}

fn place(worktree: &WorktreeInfo) -> Place<'_> {
    Place { branch: &worktree.branch, base: &worktree.base, root: &worktree.root, main_root: &worktree.main_root, setting_up: worktree.setting_up }
}

/// What the text about the workers is made of: their names, whether Gemini is one, and the names of those that draw.
fn worker_words(workers: &[WorkerCli], image_workers: &[WorkerCli], added_agents: &[AddedAgent]) -> (String, bool, String) {
    let names = |clis: &[WorkerCli]| clis.iter().map(|cli| provider_name(cli, added_agents, st().workers.custom_agent)).collect::<Vec<_>>().join(", ");
    (names(workers), workers.iter().any(|cli| cli == "gemini"), names(image_workers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_server_language;

    fn worktree() -> WorktreeInfo {
        serde_json::from_value(
            serde_json::json!({ "branch": "os/lina-pay", "base": "main", "root": "/w/garden/.claude/worktrees/os-lina-pay", "mainRoot": "/w/garden", "home": "/w/garden" }),
        )
        .unwrap()
    }

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// tells a session on another agent the ways of its agent, without the Claude Code skills
    #[test]
    fn tells_another_agent_its_ways() {
        let ways = Ways { prompt: "Relis avant de pousser.".into(), skills: words(&["kit:design"]) };
        let told = acp_identity_prompt(&AcpIdentity { name: "Iris", provider: "codex", ways: Some(&ways), ..Default::default() });
        assert!(told.ends_with("Comment tu travailles:\nRelis avant de pousser."), "{told}");
        assert!(!told.contains("kit:design"));
        assert!(!acp_identity_prompt(&AcpIdentity { name: "Iris", provider: "codex", ..Default::default() }).contains("Comment tu travailles"));
    }

    /// tells a session on another agent of its browsers, never of Claude Code's own tools
    #[test]
    fn tells_another_agent_of_its_browsers() {
        let base = AcpIdentity { name: "Iris", provider: "codex", user: "Max", pending: true, ..Default::default() };
        let told = acp_identity_prompt(&AcpIdentity { browser: true, shared: true, run: true, role: "Tu relis les PR.", ..base });
        assert!(told.starts_with("Tu relis les PR.\n\n"), "{told}");
        assert!(told.find("Playwright").unwrap() < told.find("shared-browser").unwrap());
        assert!(told.contains("finish_run"));
        for claude_only in ["browser-tester", "SendUserFile", "Artifact", "claude-in-chrome", "sous-agent"] {
            assert!(!told.contains(claude_only), "{claude_only}");
        }
        assert!(!acp_identity_prompt(&base).contains("Playwright"), "no browser, no word of it");
    }

    /// tells a new conversation its branch, its folder and the main folder it must not write in
    #[test]
    fn tells_a_conversation_its_branch() {
        let worktree = worktree();
        let prompt = identity_prompt(&Identity { name: "Lina", user: "Sam", worktree: Some(&worktree), ..Default::default() });
        for said in ["« os/lina-pay »", "/w/garden/.claude/worktrees/os-lina-pay", "/w/garden, est celui des autres sessions: n’y écris jamais", "second Metro"] {
            assert!(prompt.contains(said), "{said}: {prompt}");
        }
        assert!(!identity_prompt(&Identity { name: "Lina", user: "Sam", ..Default::default() }).contains("worktree"));
    }

    /// tells a conversation where it moved: into its worktree, or back to the main folder
    #[test]
    fn tells_a_conversation_where_it_moved() {
        let worktree = worktree();
        let into = place_note(&worktree.root, Some(&worktree));
        assert!(into.find("changé de dossier").unwrap() < into.find("os/lina-pay").unwrap());
        assert!(place_note("/w/garden", None).contains("dossier principal du projet, /w/garden"));
    }

    /// gives new agents their instructions in the language of the settings
    #[test]
    fn follows_the_language_of_the_settings() {
        set_server_language("en");
        let english = identity_prompt(&Identity { name: "Iris", user: "Max", note: "call me Max", ..Default::default() });
        assert!(english.starts_with("In Max's Snowkite, you are the agent \"Iris\""), "{english}");
        assert!(english.contains("be concise") && english.ends_with("What Max asks of all their agents: call me Max"), "{english}");
        assert_eq!(rename_note("Iris"), "(Note from Snowkite: your name is now \"Iris\". Keep this name.)\n\n");
        set_server_language("fr");
        assert!(identity_prompt(&Identity { name: "Iris", ..Default::default() }).contains("sois concis"));
    }

    /// is told only when the settings have an agent draw
    #[test]
    fn tells_of_the_picture_tool_only_with_a_drawer() {
        let workers = words(&["codex", "kimi"]);
        let prompt = |images: &[String]| identity_prompt(&Identity { name: "Nova", workers: &workers, image_workers: images, ..Default::default() });
        let drawn = prompt(&words(&["codex"]));
        let sentence = &drawn[drawn.find("generate_image").expect("told of the tool")..];
        assert!(sentence[..sentence.find('.').unwrap_or(sentence.len())].contains("Codex"), "{sentence}");
        assert!(!prompt(&[]).contains("generate_image"));
    }

    /// with the open-space server, is told that a mod is a page of Snowkite, not one of Claude Code's plugins
    #[test]
    fn tells_of_the_mods_only_with_the_open_space_server() {
        let told = |pending| identity_prompt(&Identity { name: "Iris", user: "Max", pending, ..Default::default() });
        for (language, edit, unnamed) in [("en", "Edit with an agent", "the user"), ("fr", "Modifier avec un agent", "l’utilisateur")] {
            set_server_language(language);
            let mods = told(true);
            for said in ["create_mod", "install_mod", "plugin-authoring", edit, "Max"] {
                assert!(mods.contains(said), "{language} {said}: {mods}");
            }
            assert!(identity_prompt(&Identity { name: "Iris", pending: true, ..Default::default() }).contains(&(st().prompt.mods)(unnamed)));
            assert!(!told(false).contains("create_mod"), "no tool, no word of it");
            assert!(!acp_identity_prompt(&AcpIdentity { name: "Iris", provider: "codex", pending: true, ..Default::default() }).contains("create_mod"));
        }
        set_server_language("fr");
    }

    #[test]
    fn calls_an_added_agent_by_its_name() {
        let added: Vec<AddedAgent> = serde_json::from_value(serde_json::json!([{ "id": "added:q", "name": "Quill", "on": true, "model": "" }])).unwrap();
        let workers = words(&["added:q"]);
        assert!(workers_note(&workers, &[], &added).contains("Quill"));
        let told = acp_identity_prompt(&AcpIdentity { name: "Iris", provider: "added:q", added_agents: &added, ..Default::default() });
        assert!(told.contains("Quill"), "{told}");
    }

    #[test]
    fn writes_the_notes_with_the_name_of_the_user() {
        assert_eq!(shared_browser_note("  Max "), (st().prompt.shared_browser_note)("Max"));
        assert_eq!(chrome_note(" Max"), (st().prompt.chrome_note)("Max"));
        assert_eq!(secrets_note("Max "), (st().prompt.secrets_note)("Max"));
    }
}
