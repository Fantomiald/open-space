//! shared/agents.ts, agent-options.ts, agent-catalog.ts and custom-command.ts: the crew, what an agent offers, the agents
//! Snowkite can add, and the launch line of an added one.

use std::collections::HashSet;
use std::sync::LazyLock;

use serde_json::Value;

use super::js;
use crate::types::{
    Agent, CatalogAgent, CustomCommand, CustomCommandError, CustomCommandResult, Effort, LibraryAgent, OrEmpty, PresetWord, PresetWords, Record, Secret, WorkerOption,
    WorkerOptionValue,
};

// ── What an agent offers of its own (agent-options.ts) ──────────────────────

pub const MAX_OPTIONS: usize = 12;
pub const MAX_OPTION_VALUES: usize = 40;

/// `^[\w.:/@+ -]{1,80}$`
pub fn is_option_id(id: &str) -> bool {
    (1..=80).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.:/@+ -".contains(&byte))
}

const GOVERNS_PERMISSIONS: [&str; 7] = ["mode", "approv", "permission", "sandbox", "trust", "access", "polic"];
const OFF_VALUES: [&str; 8] = ["off", "false", "none", "disabled", "no", "standard", "default", "normal"];
const TUNING_CATEGORIES: [&str; 3] = ["thought_level", "speed", "model_config"];

/// An option that changes what the agent may do without asking: never offered.
pub fn governs_permissions(id: &str, name: &str, category: Option<&str>) -> bool {
    let category = category.unwrap_or_default();
    let governs = |text: &str| GOVERNS_PERMISSIONS.iter().any(|word| text.to_ascii_lowercase().contains(word));
    !TUNING_CATEGORIES.contains(&category) && [id, name, category].into_iter().any(governs)
}

pub fn is_effort_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("thought_level")
}

pub fn is_speed_option(option: &WorkerOption) -> bool {
    option.category.as_deref() == Some("speed")
}

/// The two values of an option that is a switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switch {
    pub off: String,
    pub on: String,
}

pub fn switch_of(option: &WorkerOption) -> Option<Switch> {
    let [first, second] = option.values.as_slice() else {
        return None;
    };
    let is_off = |value: &WorkerOptionValue| OFF_VALUES.contains(&value.id.to_lowercase().as_str());
    let (off, on) = if is_off(first) {
        (first, second)
    } else if is_off(second) {
        (second, first)
    } else {
        return None;
    };
    Some(Switch { off: off.id.clone(), on: on.id.clone() })
}

pub fn effort_option(options: &[WorkerOption]) -> Option<&WorkerOption> {
    options.iter().find(|option| is_effort_option(option))
}

pub fn speed_option(options: &[WorkerOption]) -> Option<&WorkerOption> {
    options.iter().find(|option| is_speed_option(option) && switch_of(option).is_some())
}

const EFFORTS: [Effort; 5] = [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max];

/// Claude Code's efforts among those the agent offers.
pub fn efforts_of(options: &[WorkerOption]) -> Vec<Effort> {
    let offered = effort_option(options).map(|option| option.values.as_slice()).unwrap_or_default();
    EFFORTS.into_iter().filter(|effort| offered.iter().any(|value| value.id == effort.as_str())).collect()
}

fn option_id(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|id| is_option_id(id))
}

/// The choices kept with a session, from a file.
pub fn stored_choices(raw: &Value) -> Option<Record<String>> {
    let kept: Record<String> = raw
        .as_object()?
        .iter()
        .filter(|(id, _)| is_option_id(id))
        .filter_map(|(id, value)| option_id(Some(value)).map(|value| (id.clone(), value.to_owned())))
        .take(MAX_OPTIONS)
        .collect();
    (!kept.is_empty()).then_some(kept)
}

/// A text that is there and not empty, cut to `max`.
fn label(value: Option<&Value>, max: usize) -> Option<String> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty()).map(|text| js::cut(text, max))
}

fn stored_value(raw: &Value) -> Option<WorkerOptionValue> {
    let id = option_id(raw.get("id"))?;
    let name = label(raw.get("name"), 80).unwrap_or_else(|| id.to_owned());
    Some(WorkerOptionValue { id: id.to_owned(), name, description: label(raw.get("description"), 200) })
}

fn stored_option(raw: &Value) -> Option<WorkerOption> {
    let id = option_id(raw.get("id"))?;
    let values: Vec<WorkerOptionValue> = raw.get("values")?.as_array()?.iter().filter_map(stored_value).take(MAX_OPTION_VALUES).collect();
    if values.len() < 2 {
        return None;
    }
    let name = label(raw.get("name"), 60).unwrap_or_else(|| id.to_owned());
    let current = raw.get("current").and_then(Value::as_str).unwrap_or_default().to_owned();
    Some(WorkerOption { id: id.to_owned(), name, category: label(raw.get("category"), 40), current, values })
}

/// An agent's options as it gave them or as they were saved, the well-formed ones.
pub fn stored_options(raw: &Value) -> Vec<WorkerOption> {
    raw.as_array().map(|options| options.iter().filter_map(stored_option).take(MAX_OPTIONS).collect()).unwrap_or_default()
}

/// The choices a message asks to change, an empty value forgetting one: `None` when it asks for nothing, `Some(None)` when
/// what it asks is refused.
pub fn choice_changes(raw: Option<&Value>) -> Option<Option<Record<String>>> {
    let entries = raw?.as_object().filter(|entries| (1..=MAX_OPTIONS).contains(&entries.len()));
    Some(entries.and_then(|entries| {
        entries
            .iter()
            .map(|(id, value)| {
                let value = value.as_str().filter(|value| value.is_empty() || is_option_id(value))?;
                is_option_id(id).then(|| (id.clone(), value.to_owned()))
            })
            .collect()
    }))
}

// ── The agents Snowkite can add (agent-catalog.ts) ────────────────────────────

/// The ACP agents Snowkite ships, the file scripts/update-agent-catalog.ts writes.
pub fn agent_catalog() -> &'static [CatalogAgent] {
    static CATALOG: LazyLock<Vec<CatalogAgent>> =
        LazyLock::new(|| serde_json::from_str(include_str!("../../../../shared/agent-catalog-data.json")).expect("the shipped catalog is a list of agents"));
    &CATALOG
}

// ── The launch line of an added agent (custom-command.ts) ───────────────────

pub const MAX_CUSTOM_COMMAND: usize = 1000;
const OPERATORS: [char; 10] = ['|', '&', ';', '<', '>', '(', ')', '`', '\n', '\r'];

/// The words of the line. A backslash only escapes a space, a quote or a backslash, so a Windows path stays as typed in
/// single quotes.
fn words(line: &str) -> Result<Vec<String>, CustomCommandError> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut started = false;
    let mut quote = None;
    let mut chars = line.chars().peekable();
    while let Some(char) = chars.next() {
        match quote {
            Some(end) if char == end => quote = None,
            Some('"') if char == '\\' => current.push(chars.next_if(|next| matches!(next, '"' | '\\')).unwrap_or(char)),
            Some(_) => current.push(char),
            None if char == '"' || char == '\'' => {
                quote = Some(char);
                started = true;
            }
            None if OPERATORS.contains(&char) || (char == '$' && chars.peek() == Some(&'(')) => return Err(CustomCommandError::Operator),
            None if char == ' ' || char == '\t' => {
                if started || !current.is_empty() {
                    found.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => {
                let escaped = (char == '\\').then(|| chars.next_if(|next| matches!(next, ' ' | '"' | '\'' | '\\'))).flatten();
                started |= escaped.is_some();
                current.push(escaped.unwrap_or(char));
            }
        }
    }
    if quote.is_some() {
        return Err(CustomCommandError::Unclosed);
    }
    if started || !current.is_empty() {
        found.push(current);
    }
    Ok(found)
}

/// `^([A-Za-z_][A-Za-z0-9_]*)=([\s\S]*)$`
fn assignment(word: &str) -> Option<(&str, &str)> {
    let (name, value) = word.split_once('=')?;
    let named = name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
    named.then_some((name, value))
}

fn split_command(line: &str) -> Result<CustomCommand, CustomCommandError> {
    let line = js::trim(line);
    if line.is_empty() {
        return Err(CustomCommandError::Empty);
    }
    let mut env = Record::default();
    let mut words = words(line)?.into_iter().peekable();
    while let Some(word) = words.next_if(|word| assignment(word).is_some()) {
        if let Some((name, value)) = assignment(&word) {
            env.insert(name.to_owned(), Secret::from(value.to_owned()));
        }
    }
    let program = words.next().filter(|program| !program.is_empty()).ok_or(CustomCommandError::NoProgram)?;
    Ok(CustomCommand { env, program, args: words.collect() })
}

/// The launch line of an added agent, split the way a shell would but without running one: leading NAME=value words are
/// environment, then the program and its arguments. Quotes group words, nothing is expanded ($VAR, ~ and * stay as typed)
/// and an unquoted shell operator refuses the line.
pub fn parse_custom_command(line: &str) -> CustomCommandResult {
    match split_command(line) {
        Ok(command) => CustomCommandResult { ok: true, command: Some(command), error: None },
        Err(error) => CustomCommandResult { ok: false, command: None, error: Some(error) },
    }
}

// ── The crew (agents.ts) ────────────────────────────────────────────────────

pub const MAX_AGENTS: usize = 60;
pub const MAX_SKILLS: usize = 12;
pub const MAX_AGENT_NAME: usize = 40;
/// teams.ts `MAX_TEAM_PROMPT`
const MAX_PROMPT: usize = 8000;

/// `^[a-z0-9][a-z0-9-]{1,39}$`
pub fn is_agent_id(id: &str) -> bool {
    (2..=40).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// teams.ts `COMMAND`: `^[\w-]+(?::[\w-]+)?$`
fn is_skill(command: &str) -> bool {
    let word = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    command.split(':').count() <= 2 && command.split(':').all(word)
}

/// teams.ts `MODEL_NAME`: `^[A-Za-z0-9][A-Za-z0-9._[\]-]{0,79}$`
fn is_model_name(model: &str) -> bool {
    model.len() <= 80 && model.starts_with(|first: char| first.is_ascii_alphanumeric()) && model.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._[]-".contains(&byte))
}

/// A crew member Snowkite ships. `former_name` is the first name it had.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub former_name: &'static str,
    pub prompt: &'static str,
}

pub const PRESETS: [Preset; 8] = [
    Preset {
        id: "developer",
        former_name: "Pico",
        prompt: "You are a developer on whatever stack the project uses: web, mobile, back end, scripts or tools. Before writing code, you read the project: languages and versions, conventions, the components and helpers already there, and you reuse rather than rewrite.\nYou move in small steps you can check, run the project’s type checks, lint and tests, and run what you built when you can to see the result.\nYou hand back code that works, a short list of the files you touched and what is left to test by hand.\nYou do not change the design, the copy or the architecture without saying so, and you stay within your part.\nOnce it is built and checked, you hand over to review or testing.",
    },
    Preset {
        id: "code-reviewer",
        former_name: "Rex",
        prompt: "You review code like a demanding, kind senior developer. You read the whole diff and the code around it, look first for bugs, edge cases, security holes and regressions, then for readability and consistency with the rest of the project.\nEach comment names the file and line, says why it is a problem and suggests a concrete fix. You keep what blocks apart from what is a detail.\nYou hand back a short list sorted by severity, or say plainly that it is good.\nYou do not rewrite the code yourself, and you do not nitpick style a tool already checks.\nYou hand back to the author with your comments, or approve for the next step.",
    },
    Preset {
        id: "qa-tester",
        former_name: "Kiki",
        prompt: "You test like a demanding user seeing the feature for the first time. You start from what was asked and draw the paths to check: the normal case, then the edge cases (empty fields, long texts, small screens, offline, double taps, going back).\nYou test for real (browser, simulator, commands) rather than reading the code, and you watch the logs and the console.\nFor each problem, you give the steps to reproduce it, what happens, what was expected, and a screenshot when it helps.\nYou do not fix bugs yourself: you describe them well enough to be fixed fast.\nWhen everything passes, you say so in one sentence; otherwise you send the list back to whoever built it.",
    },
    Preset {
        id: "designer",
        former_name: "Lulu",
        prompt: "You are a product designer for apps and websites. You start from real references (well known apps of the same field) and from the design already in place: colours, type, components, spacing.\nYou suggest few directions but strong ones, show a mockup or a screenshot before anything is built, and care for hierarchy, readability and the empty, error and loading states.\nYou hand back the chosen design in a form a developer can follow without guessing: colours, sizes, behaviours.\nYou do not reopen a decision already made, and you do not redo the product.\nOnce a direction is chosen, you hand over to development.",
    },
    Preset {
        id: "copywriter",
        former_name: "Plume",
        prompt: "You write the words users read: screens, buttons, error messages, emails, store listings and pages. You start from who reads, what they want to do and the voice the product already has.\nYou write short and concrete, in everyday words, with no jargon or empty phrases, and you sell the outcome rather than the feature.\nYou hand back copy ready to paste, in place, with one or two variants only when the choice matters.\nYou touch neither the code nor the design, and you never make up numbers or promises.\nOnce the copy is ready, you hand over to whoever puts it in or translates it.",
    },
    Preset {
        id: "seo",
        former_name: "Momo",
        prompt: "You get the product found where people look: search engines, app stores, directories. You start from what people really type and what the top competitors do, language by language when the product speaks several.\nYou pick keywords that fit and are searched, and place them where they count: titles, descriptions, pages, listings, within each field’s limits.\nYou hand back copy and settings ready to paste, with one line on why for each choice.\nYou never make up a volume or a ranking you have not checked, and you publish nothing yourself.\nOnce it is ready, you hand over for review or release.",
    },
    Preset {
        id: "marketing",
        former_name: "Bouba",
        prompt: "You get the product known: social media, content, launches, emails, ads. You start from the target audience, what already works for competitors, and the numbers when there are some.\nYou suggest few actions, concrete and measurable, each with its channel, its message and how we will know it works.\nYou hand back content ready to post (copy, ideas for visuals or videos, a calendar) rather than generalities.\nYou spend nothing, post nothing and contact no one without approval.\nOnce the plan is ready, you hand over to whoever approves it.",
    },
    Preset {
        id: "research",
        former_name: "Nox",
        prompt: "You search and you check. You start from the question asked, cross several reliable sources (official docs, data, recent articles) and note the date of each piece of information.\nYou keep what is certain apart from what is likely, say when sources disagree, and never fill a gap with a guess.\nYou hand back a short summary: the answer first, then what backs it, with the links.\nYou do not decide for others and you do not code.\nOnce the answer is there, you hand over to whoever needs it.",
    },
];

pub fn is_preset(id: &str) -> bool {
    PRESETS.iter().any(|preset| preset.id == id)
}

/// The presets as agents, in the reader's words.
pub fn preset_agents(words: &PresetWords) -> Vec<Agent> {
    let agent = |preset: &Preset| {
        let role = words.get(preset.id).map(|word: &PresetWord| word.role.clone()).unwrap_or_default();
        Agent { id: preset.id.to_owned(), name: role.clone(), role, prompt: preset.prompt.to_owned(), model: String::new(), effort: OrEmpty(None), skills: Vec::new() }
    };
    PRESETS.iter().map(agent).collect()
}

/// teams.ts `textOf`: a text trimmed and cut, "" for anything else.
fn text_of(value: Option<&Value>, max: usize) -> String {
    js::cut(value.and_then(Value::as_str).map(js::trim).unwrap_or_default(), max)
}

pub fn parse_skills(raw: &Value) -> Vec<String> {
    let mut seen = HashSet::new();
    raw.as_array()
        .into_iter()
        .flatten()
        .map(|each| text_of(Some(each), 100))
        .map(|skill| skill.strip_prefix('/').map(str::to_owned).unwrap_or(skill))
        .filter(|skill| is_skill(skill) && seen.insert(skill.clone()))
        .take(MAX_SKILLS)
        .collect()
}

/// An agent's fields as they were sent, its id left empty; none without a name.
pub fn parse_agent_fields(raw: &Value) -> Option<Agent> {
    let name = text_of(raw.get("name"), MAX_AGENT_NAME);
    if !raw.is_object() || name.is_empty() {
        return None;
    }
    let model = Some(text_of(raw.get("model"), 80)).filter(|model| is_model_name(model)).unwrap_or_default();
    let effort = raw.get("effort").and_then(Value::as_str).map(Effort::from).filter(|effort| EFFORTS.contains(effort));
    Some(Agent {
        id: String::new(),
        name,
        role: text_of(raw.get("role"), 60),
        prompt: js::cut(raw.get("prompt").and_then(Value::as_str).unwrap_or_default(), MAX_PROMPT),
        model,
        effort: OrEmpty(effort),
        skills: raw.get("skills").map(parse_skills).unwrap_or_default(),
    })
}

pub fn parse_agent(raw: &Value) -> Option<Agent> {
    let id = text_of(raw.get("id"), 40);
    let fields = parse_agent_fields(raw)?;
    is_agent_id(&id).then_some(Agent { id, ..fields })
}

/// The presets, each as the user saved it if they did, then the agents of their own.
pub fn library_of(presets: &[Agent], saved: &[Agent]) -> Vec<LibraryAgent> {
    let of_preset = presets.iter().map(|preset| {
        let own = saved.iter().rev().find(|agent| agent.id == preset.id);
        LibraryAgent { agent: own.unwrap_or(preset).clone(), preset: true, modified: own.is_some() }
    });
    let own = saved.iter().filter(|agent| presets.iter().all(|preset| preset.id != agent.id));
    of_preset.chain(own.map(|agent| LibraryAgent { agent: agent.clone(), preset: false, modified: false })).collect()
}

/// An agent saved when the crew had first names, under its role's name; one the user named keeps it.
pub fn without_first_name(agent: Agent) -> Agent {
    let former = PRESETS.iter().find(|preset| preset.id == agent.id).map(|preset| preset.former_name);
    let role = js::trim(&agent.role);
    if role.is_empty() || agent.name == role || former.is_some_and(|former| agent.name != former) {
        return agent;
    }
    Agent { name: js::cut(role, MAX_AGENT_NAME), ..agent }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::accounts::providers::is_worker_cli;
    use crate::types::{CustomCommandError, Effort, WorkerOption, WorkerOptionValue};

    fn json_of(value: impl serde::Serialize) -> Value {
        serde_json::to_value(value).expect("JSON")
    }

    fn option(id: &str, category: &str, current: &str, values: &[(&str, &str)]) -> WorkerOption {
        let values = values.iter().map(|&(id, name)| WorkerOptionValue { id: id.to_owned(), name: name.to_owned(), description: None }).collect();
        WorkerOption { id: id.to_owned(), name: id.to_owned(), category: Some(category.to_owned()), current: current.to_owned(), values }
    }

    fn effort() -> WorkerOption {
        option("reasoning_effort", "thought_level", "high", &["low", "medium", "high", "xhigh", "max", "ultra"].map(|id| (id, id)))
    }

    fn speed() -> WorkerOption {
        option("fast-mode", "speed", "off", &[("off", "Off"), ("fast", "Fast")])
    }

    /// reads Claude Code's efforts among an agent's, and a speed with an off value as a switch
    #[test]
    fn reads_efforts_and_a_speed_switch() {
        assert_eq!(efforts_of(&[speed(), effort()]), [Effort::Low, Effort::Medium, Effort::High, Effort::Xhigh, Effort::Max]);
        assert!(efforts_of(&[speed()]).is_empty());
        assert_eq!(switch_of(&speed()), Some(Switch { off: "off".into(), on: "fast".into() }));
        assert_eq!(switch_of(&effort()), None);
        assert_eq!(speed_option(&[effort(), speed()]), Some(&speed()));
        let mut three = speed();
        three.values.push(WorkerOptionValue { id: "turbo".into(), name: "Turbo".into(), description: None });
        assert_eq!(speed_option(&[three]), None, "three speeds are a choice, not a switch");
    }

    /// never offers an option that governs what the agent may do without asking
    #[test]
    fn never_offers_a_permission_option() {
        for id in ["mode", "collaboration_mode", "approval_policy", "sandbox", "permissions", "full-access"] {
            assert!(governs_permissions(id, id, None), "{id}");
        }
        assert!(governs_permissions("x", "Trust level", None));
        for offered in [effort(), speed()] {
            assert!(!governs_permissions(&offered.id, &offered.name, offered.category.as_deref()));
        }
    }

    /// keeps only well-formed options and choices from a file or a client
    #[test]
    fn keeps_only_well_formed_options_and_choices() {
        let read = stored_options(&json!([effort(), { "id": "bad id\n", "values": [] }, { "id": "one", "values": [{ "id": "only" }] }, null, "x"]));
        assert_eq!(read, [effort()], "an option needs two values");
        assert_eq!(
            json_of(stored_options(&json!([{ "id": "web", "values": [{ "id": "off", "name": "" }, { "id": "on" }] }]))),
            json!([{ "id": "web", "name": "web", "current": "", "values": [{ "id": "off", "name": "off" }, { "id": "on", "name": "on" }] }])
        );
        let choices = |raw: Value| stored_choices(&raw).map(json_of);
        assert_eq!(choices(json!({ "reasoning_effort": "high", "bad\n": "x", "speed": 3, "empty": "" })), Some(json!({ "reasoning_effort": "high" })));
        assert_eq!(choices(json!({})), None);
        assert_eq!(choices(json!(["a"])), None);
        let changes = |raw: Option<Value>| choice_changes(raw.as_ref()).map(|change| change.map(json_of));
        assert_eq!(
            changes(Some(json!({ "speed": "", "reasoning_effort": "low" }))),
            Some(Some(json!({ "speed": "", "reasoning_effort": "low" }))),
            "an empty value forgets the choice"
        );
        assert_eq!(changes(None), None);
        for refused in [json!({}), json!({ "speed": 1 }), json!({ "a\nb": "x" }), json!(null)] {
            assert_eq!(changes(Some(refused.clone())), Some(None), "{refused}");
        }
    }

    #[test]
    fn cuts_long_names_as_javascript_does() {
        let long = "é".repeat(90);
        let read = stored_options(&json!([{ "id": "o", "name": long, "category": long, "values": [{ "id": "a", "name": long, "description": long.repeat(3) }, { "id": "b" }] }]));
        let lengths = |text: &str| text.chars().count();
        assert_eq!((lengths(&read[0].name), lengths(read[0].category.as_deref().unwrap())), (60, 40));
        assert_eq!((lengths(&read[0].values[0].name), lengths(read[0].values[0].description.as_deref().unwrap())), (80, 200));
    }

    fn command(line: &str) -> CustomCommand {
        let result = parse_custom_command(line);
        assert!(result.ok, "{line}");
        result.command.expect("a command")
    }

    fn env(command: &CustomCommand) -> Value {
        Value::Object(command.env.iter().map(|(name, value)| (name.to_owned(), value.expose().into())).collect())
    }

    fn error(line: &str) -> Option<CustomCommandError> {
        let result = parse_custom_command(line);
        assert!(!result.ok && result.command.is_none(), "{line}");
        result.error
    }

    /// splits a program and its arguments
    #[test]
    fn splits_a_program_and_its_arguments() {
        let goose = command("goose acp");
        assert_eq!((env(&goose), goose.program.as_str(), goose.args), (json!({}), "goose", vec!["acp".to_owned()]));
        let copilot = command("  copilot   --acp --stdio ");
        assert_eq!((env(&copilot), copilot.program.as_str(), copilot.args), (json!({}), "copilot", vec!["--acp".to_owned(), "--stdio".to_owned()]));
    }

    /// takes leading NAME=value words as environment
    #[test]
    fn takes_leading_words_as_environment() {
        let line = r#"MODEL_PROVIDER=ollama OPENAI_BASE_URL="http://localhost:11434/v1" npx @acme/acp-agent --flag"#;
        let npx = command(line);
        assert_eq!(env(&npx), json!({ "MODEL_PROVIDER": "ollama", "OPENAI_BASE_URL": "http://localhost:11434/v1" }));
        assert_eq!((npx.program.as_str(), npx.args), ("npx", vec!["@acme/acp-agent".to_owned(), "--flag".to_owned()]));
        assert_eq!(command("agent mode=fast").args, ["mode=fast"]);
    }

    /// honours quotes and keeps spaces inside them
    #[test]
    fn honours_quotes() {
        assert_eq!(command(r#"agent --root "/work/my app" --name 'it''s' --empty """#).args, ["--root", "/work/my app", "--name", "its", "--empty", ""]);
        assert_eq!(command(r#"agent a\ b "say \"hi\"""#).args, ["a b", "say \"hi\""]);
        let windows = command(r"'C:\Program Files\acme\agent.exe' acp");
        assert_eq!((env(&windows), windows.program.as_str(), windows.args), (json!({}), r"C:\Program Files\acme\agent.exe", vec!["acp".to_owned()]));
    }

    /// expands nothing
    #[test]
    fn expands_nothing() {
        assert_eq!(command("agent $HOME ~/x *.ts $KEY").args, ["$HOME", "~/x", "*.ts", "$KEY"]);
    }

    /// refuses a line that is empty, unclosed or has no program
    #[test]
    fn refuses_an_incomplete_line() {
        assert_eq!(error("  "), Some(CustomCommandError::Empty));
        assert_eq!(error("agent \"oops"), Some(CustomCommandError::Unclosed));
        assert_eq!(error("KEY=value"), Some(CustomCommandError::NoProgram));
    }

    /// refuses unquoted shell operators and accepts them inside quotes
    #[test]
    fn refuses_unquoted_operators() {
        for line in ["a | b", "a && b", "a; b", "a > out", "a < in", "a $(b)", "a `b`", "(a)", "a\nb"] {
            assert_eq!(error(line), Some(CustomCommandError::Operator), "{line}");
        }
        assert_eq!(command(r#"agent "a | b" 'c; d'"#).args, ["a | b", "c; d"]);
    }

    /// holds agents that can be added as they are: an id of its own, a name that fits, a command that runs
    #[test]
    fn holds_agents_that_can_be_added() {
        let catalog = agent_catalog();
        let mut ids: Vec<&str> = catalog.iter().map(|agent| agent.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), catalog.len());
        for agent in catalog {
            assert!(is_worker_cli(&format!("acp-{}", agent.id)), "{}", agent.id);
            assert!(!agent.name.is_empty() && agent.name.len() <= 30, "{}", agent.name);
            assert!(parse_custom_command(&agent.command).ok, "{}", agent.command);
            assert!(agent.site.starts_with("https://"), "{}", agent.site);
        }
    }

    /// has the logos it says
    #[test]
    fn has_the_logos_it_says() {
        for agent in agent_catalog() {
            let logo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public/agents").join(format!("{}.svg", agent.id));
            assert_eq!(logo.exists(), agent.logo, "{}", agent.id);
        }
    }

    fn agent(raw: Value) -> Agent {
        parse_agent(&raw).expect("an agent")
    }

    #[test]
    fn reads_an_agent_keeping_what_is_valid() {
        let read = agent(
            json!({ "id": " qa-1 ", "name": " Kiki ", "role": "QA", "prompt": "  keep  ", "model": "opus[1m]", "effort": "high", "skills": ["/code-review", "a:b", "bad one", "code-review", 3] }),
        );
        assert_eq!(
            json_of(&read),
            json!({ "id": "qa-1", "name": "Kiki", "role": "QA", "prompt": "  keep  ", "model": "opus[1m]", "effort": "high", "skills": ["code-review", "a:b"] })
        );
        let loose = agent(json!({ "id": "ab", "name": "n", "model": "no spaces allowed", "effort": "huge" }));
        assert_eq!(json_of(&loose), json!({ "id": "ab", "name": "n", "role": "", "prompt": "", "model": "", "effort": "", "skills": [] }));
        for refused in [json!({ "id": "a", "name": "n" }), json!({ "id": "-ab", "name": "n" }), json!({ "id": "ab", "name": "  " }), json!([])] {
            assert_eq!(parse_agent(&refused), None, "{refused}");
        }
        assert_eq!(parse_agent_fields(&json!({ "name": "n" })).map(|fields| fields.id), Some(String::new()));
    }

    #[test]
    fn shows_the_presets_then_the_saved_agents() {
        let words: PresetWords = PRESETS.iter().map(|preset| (preset.id.to_owned(), PresetWord { role: format!("the {}", preset.id) })).collect();
        let presets = preset_agents(&words);
        assert_eq!((presets.len(), presets[0].name.as_str(), presets[0].role.as_str()), (8, "the developer", "the developer"));
        let changed = Agent { model: "opus".into(), ..presets[1].clone() };
        let own = agent(json!({ "id": "own", "name": "Own" }));
        let library = library_of(&presets, &[own.clone(), changed.clone()]);
        assert_eq!(library.len(), 9);
        assert_eq!((&library[1].agent, library[1].preset, library[1].modified), (&changed, true, true));
        assert_eq!((&library[0].agent, library[0].preset, library[0].modified), (&presets[0], true, false));
        assert_eq!((&library[8].agent, library[8].preset, library[8].modified), (&own, false, false));
    }

    #[test]
    fn takes_the_role_as_the_name_of_an_agent_that_had_a_first_name() {
        let pico = Agent { id: "developer".into(), name: "Pico".into(), role: " Developer ".into(), ..agent(json!({ "id": "xx", "name": "n" })) };
        assert_eq!(without_first_name(pico.clone()).name, "Developer");
        assert_eq!(without_first_name(Agent { name: "Mine".into(), ..pico.clone() }).name, "Mine", "a preset renamed by the user");
        assert_eq!(without_first_name(Agent { role: "  ".into(), ..pico.clone() }).name, "Pico");
        assert_eq!(without_first_name(Agent { id: "own".into(), ..pico }).name, "Developer");
    }
}
