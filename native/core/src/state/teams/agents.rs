//! The agents: the library's (`src/state/agents.ts`), the mark and name each is shown with, what a run of one may be
//! asked (`agent-options.ts`), and the runs of another program that take a seat (`automata.ts`).

use crate::protocol::{Agent, AgentRole, AutomataState, AutomatonAgent, AutomatonRun, Effort, LibraryAgent, Logged, Preferences, TeamInput, WorkerCli, WorkerOption, WorkerSignIn};
use crate::rules::providers::{Capability, agent_clis, new_session_provider, provider_can, provider_name};
use crate::rules::teams::is_of_claude;
use crate::state::list::queue::agent_on;
use crate::state::store::Store;
use crate::words::t;

pub fn agent_of<'a>(agents: &'a [LibraryAgent], id: Option<&str>) -> Option<&'a LibraryAgent> {
    agents.iter().find(|each| Some(each.agent.id.as_str()) == id)
}

/// Twelve hexadecimal digits, from numbers of `[0, 1)`.
pub fn new_agent_id(random: &mut impl FnMut() -> f64) -> String {
    (0..12).filter_map(|_| char::from_digit((random() * 16.0) as u32 % 16, 16)).collect()
}

/// The name wanted, numbered when one of `used` already has it, whatever the case.
pub fn free_agent_name<'a>(used: impl IntoIterator<Item = &'a str>, wanted: &str) -> String {
    let used: Vec<String> = used.into_iter().map(str::to_lowercase).collect();
    let taken = |name: &str| used.contains(&name.to_lowercase());
    if !taken(wanted) {
        return wanted.to_owned();
    }
    // one more number than there are names, so one is free
    (2..).map(|count| format!("{wanted} {count}")).find(|name| !taken(name)).unwrap_or_default()
}

pub fn blank_agent(name: &str, random: &mut impl FnMut() -> f64) -> Agent {
    Agent { id: new_agent_id(random), name: name.to_owned(), ..Agent::default() }
}

/// The agent that works when nobody says which, as the server picks it for a new session; none for Claude.
pub fn usual_agent(store: &Store) -> Option<WorkerCli> {
    let (home, none) = (store.home(None), Preferences::default());
    let preferences = store.preferences().unwrap_or(&none);
    let added = preferences.agents.as_deref().unwrap_or_default();
    let on = |cli: &String| home.worker_status.get(cli.as_str()) == Some(&WorkerSignIn::Ready) && agent_on(cli, preferences);
    let ready: Vec<String> = agent_clis(added).into_iter().filter(on).collect();
    let claude = claude_found(store);
    let order = preferences.provider_fallback_order.as_deref().unwrap_or_default();
    Some(new_session_provider(preferences.default_provider.as_deref(), added, order, &ready, claude)).filter(|agent| agent != "claude")
}

/// Whether Claude Code is on this computer, or nobody said yet.
pub fn claude_found(store: &Store) -> bool {
    store.home(None).claude.as_ref().is_none_or(|claude| claude.found)
}

/// The agent the lead or a step of a pipeline works on, as the server starts it; none for Claude.
pub fn crew_agent(store: &Store, library: &[LibraryAgent], team: &TeamInput, id: &str) -> Option<WorkerCli> {
    let (provider, of_claude) = match team.members.iter().find(|member| member.id == id) {
        Some(member) => {
            let own = agent_of(library, member.agent.as_deref()).map_or("", |agent| agent.agent.model.as_str());
            let model = if member.model.is_empty() { own } else { &member.model };
            (&member.provider, is_of_claude(None, model, member.account.as_deref(), member.restrict.as_ref(), member.ultracode))
        }
        None => (&team.lead.provider, is_of_claude(None, &team.lead.model, team.lead.account.as_deref(), team.lead.restrict.as_ref(), None)),
    };
    match provider {
        Some(named) => Some(named.clone()).filter(|agent| agent != "claude"),
        None if of_claude && claude_found(store) => None,
        None => usual_agent(store),
    }
}

/// An agent's name on screen: an added one by the name it was given, else « Agent perso » in the language shown.
pub fn agent_name(cli: &str, preferences: Option<&Preferences>) -> String {
    let added = preferences.and_then(|preferences| preferences.agents.as_deref()).unwrap_or_default();
    provider_name(cli, added, t().common.accounts.agents.custom)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKind {
    Lead,
    Code,
    Design,
    Test,
    Review,
    Deploy,
    Merge,
    Health,
    Write,
    Data,
    Store,
    Research,
    Translate,
    Money,
    Legal,
    Plan,
    Grow,
    Agent,
}

/// The words that give a mark, the first that match winning: each at the start of a word.
const WORDS: &[(MarkKind, &[&str])] = &[
    (MarkKind::Lead, &["lead", "chef", "orchestr", "coordin", "manager"]),
    (MarkKind::Deploy, &["deploy", "déploi", "release", "mep", "ship", "livr"]),
    (MarkKind::Merge, &["pr", "prs", "pull request", "pull requests", "merge", "git"]),
    (MarkKind::Test, &["qa", "test", "vérif", "verif", "check"]),
    (MarkKind::Review, &["review", "relect", "relecture", "relire", "relit", "audit", "critique"]),
    (MarkKind::Health, &["santé", "sante", "health", "monitor", "surveill", "sentry", "alert"]),
    (MarkKind::Design, &["design", "maquette", "ui", "ux", "visuel", "figma", "screenshot", "capture"]),
    (MarkKind::Translate, &["i18n", "tradu", "translat", "langue"]),
    (MarkKind::Code, &["code", "dev", "dév", "front", "back", "api", "bug", "fix", "implément", "implement", "build"]),
    (MarkKind::Store, &["aso", "store", "fiche", "app store", "play store", "référenc", "referenc", "seo"]),
    (MarkKind::Money, &["pricing", "prix", "paywall", "revenuecat", "monéti", "moneti", "achat"]),
    (MarkKind::Legal, &["legal", "légal", "juridi", "cgu", "confidentialité", "privacy"]),
    (MarkKind::Grow, &["marketing", "growth", "pub", "ads", "acquisition", "réseaux", "social"]),
    (MarkKind::Data, &["data", "chiffres", "analytics", "posthog", "stats", "sql", "tracking"]),
    (MarkKind::Research, &["recherche", "research", "veille", "explor", "search"]),
    (MarkKind::Write, &["copy", "texte", "écri", "ecri", "rédact", "redact", "writ", "content", "contenu", "doc", "post"]),
    (MarkKind::Plan, &["plan", "bilan", "ticket", "spec", "découp", "decoup", "produit", "product"]),
];

/// Whether a word starts, or ends, at this byte: as the page's `\b`, for which an accented letter is no letter.
fn boundary(text: &str, at: usize) -> bool {
    let letter = |byte: Option<&u8>| byte.is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    letter(at.checked_sub(1).and_then(|before| text.as_bytes().get(before))) != letter(text.as_bytes().get(at))
}

/// The mark of an agent, read from what is said of it, in order: its name, its role, its command.
pub fn mark_kind<'a>(about: impl IntoIterator<Item = &'a str>) -> MarkKind {
    for part in about {
        let text = part.to_lowercase().replace(['/', ':', '_', '-'], " ");
        let says = |kind: MarkKind, word: &str| text.match_indices(word).any(|(at, _)| boundary(&text, at) && (kind != MarkKind::Merge || boundary(&text, at + word.len())));
        if let Some((kind, _)) = WORDS.iter().find(|(kind, words)| words.iter().any(|word| says(*kind, word))) {
            return *kind;
        }
    }
    MarkKind::Agent
}

/// The colours of the tags, `TAG_COLORS` of the page.
const HUES: u32 = 12;

/// The colour the page gives a tag of this name (`tagHue`).
fn tag_hue(name: &str) -> usize {
    let hash = name.trim().to_lowercase().chars().fold(0x811c_9dc5_u32, |hash, c| (hash ^ u32::from(c)).wrapping_mul(0x0100_0193));
    (hash % HUES) as usize
}

/// The colour of an agent's mark, one of six.
pub fn mark_hue(name: &str) -> usize {
    tag_hue(name) % 6
}

/// The side its light comes from: the top, the right, the bottom, the left.
pub fn mark_side(name: &str) -> usize {
    tag_hue(&format!("side {name}")) % 4
}

const OFF_VALUES: [&str; 8] = ["off", "false", "none", "disabled", "no", "standard", "default", "normal"];

/// A choice of two, one of them "off": what a switch can show.
fn is_switch(option: &WorkerOption) -> bool {
    option.values.len() == 2 && option.values.iter().any(|value| OFF_VALUES.contains(&value.id.to_lowercase().as_str()))
}

/// The efforts a run of this agent may be asked, and whether it has a fast mode. Claude's when none is named.
pub fn run_options(store: &Store, provider: Option<&str>) -> (Vec<Effort>, bool) {
    let efforts = || ["low", "medium", "high", "xhigh", "max"].into_iter().map(Effort::from);
    let Some(agent) = provider.filter(|provider| !provider.is_empty() && *provider != "claude") else {
        let offered = provider_can(None, Capability::Effort);
        return (efforts().filter(|_| offered).collect(), provider_can(None, Capability::FastMode));
    };
    let details = store.home(None).worker_details.get(agent);
    let options = details.and_then(|details| details.options.as_deref()).unwrap_or_default();
    let of = |category: &'static str| options.iter().filter(move |option| option.category.as_deref() == Some(category));
    let offered = of("thought_level").next();
    let offers = |effort: &Effort| offered.is_some_and(|option| option.values.iter().any(|value| value.id == effort.as_str()));
    (efforts().filter(offers).collect(), of("speed").any(is_switch))
}

/// A run's thread as the window has it.
#[derive(Debug, Default, PartialEq)]
pub struct RunLog {
    pub events: Vec<Logged>,
    pub truncated: bool,
}

/// The events a window keeps of a run, like the server.
pub const MAX_RUN_EVENTS: usize = 600;

/// Adds what the server sent since: only events after the last one (a reconnection may repeat some), the last `max`
/// kept. False when nothing is new.
pub fn append_run_events(log: &mut RunLog, events: &[Logged], max: usize) -> bool {
    let last = log.events.last().map_or(0, |event| event.seq);
    let before = log.events.len();
    log.events.extend(events.iter().filter(|event| event.seq > last).cloned());
    if log.events.len() == before {
        return false;
    }
    if let Some(over) = log.events.len().checked_sub(max).filter(|over| *over > 0) {
        log.events.drain(..over);
        log.truncated = true;
    }
    true
}

/// Who of the external runs takes a seat: a run at work, or one of its sub-agents at work.
#[derive(Debug, Clone, Copy)]
pub struct Seat<'a> {
    pub run: &'a AutomatonRun,
    pub agent: Option<&'a AutomatonAgent>,
}

/// Oldest first: each run at work, then its sub-agents at work.
pub fn seated_runs(state: &AutomataState) -> Vec<Seat<'_>> {
    let mut seats = Vec::new();
    for run in &state.running {
        seats.push(Seat { run, agent: None });
        seats.extend(state.agents.get(&run.id).into_iter().flatten().map(|agent| Seat { run, agent: Some(agent) }));
    }
    seats
}

/// Every run the window knows, at work first.
pub fn all_runs(state: &AutomataState) -> impl Iterator<Item = &AutomatonRun> {
    state.running.iter().chain(&state.recent)
}

pub fn role_of<'a>(state: &'a AutomataState, role: &str) -> Option<&'a AgentRole> {
    state.roles.iter().find(|candidate| candidate.name == role)
}
