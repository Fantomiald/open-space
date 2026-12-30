//! `src/state/feed.ts`: the events of a session's log made into the items of its thread, one event at a time, and the
//! items into the entries a tab shows.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::Regex;

use super::super::store::MAIN;
use super::results::{ResultVersion, result_versions};
use crate::protocol::{
    BranchNews, CutReason, Event, FileDiff, GeneratedPicture, ImageFailure, Logged, PlanItem, ResultInfo, SentFile, Session, SessionState, ToolOutput, UploadedFile, WorkerCli,
};
use crate::rules::js;
use crate::rules::machines::machine_of;
use crate::words::t;

#[cfg(test)]
mod tests;

/// One thing of the thread, known by the `seq` of the event that started it.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: u64,
    pub at: f64,
    pub kind: Kind,
}

/// `author` is who said or did it when it is a sub-agent (see [`author_name`]), `agent` its id; none of both for the
/// session's own agent.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    User {
        text: String,
        images: Vec<String>,
        files: Vec<UploadedFile>,
        steered: bool,
    },
    Assistant {
        text: String,
        author: Option<String>,
        agent: Option<String>,
        provider: Option<WorkerCli>,
    },
    Tool(Box<Call>),
    Subagent(Box<Subagent>),
    Permission(Box<Permission>),
    /// a message from another session; `subagent` is its id and name when one of this session's wrote it
    Peer {
        from: String,
        text: String,
        subagent: Option<(String, String)>,
    },
    /// `start_id`: the first event of the turn, which picks its word
    Turn {
        ok: bool,
        stopped: bool,
        ms: f64,
        start_id: u64,
    },
    Notice(Notice),
    Branch {
        what: BranchNews,
        branch: String,
        base: String,
        behind: Option<u64>,
    },
    /// files sent to the user; `generated`: pictures an agent made; `result`: they are those of a result card
    Files {
        author: Option<String>,
        agent: Option<String>,
        caption: String,
        files: Vec<SentFile>,
        generated: Option<Box<GeneratedPicture>>,
        result: Option<Box<(ResultInfo, ResultVersion)>>,
    },
    Artifact {
        author: Option<String>,
        agent: Option<String>,
        title: String,
        url: String,
        stored: Option<String>,
        bundle: Option<String>,
    },
    Shell(Shell),
    /// the session went back before a message: how many exchanges it left, and how many files came back with it
    Rewound {
        exchanges: u64,
        files: Option<u64>,
    },
    /// the session goes on from a message of another one: its id on its own computer, and its name then
    Forked {
        from: String,
        name: String,
    },
}

/// A tool call. `ok` is none while it runs; `asked`: its permission line stands for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Call {
    pub tool: String,
    pub detail: String,
    pub author: Option<String>,
    pub agent: Option<String>,
    pub ok: Option<bool>,
    pub call_id: String,
    pub diff: Option<FileDiff>,
    pub output: Option<ToolOutput>,
    pub quiet: bool,
    pub asked: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SubagentStatus {
    #[default]
    Working,
    Done,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Subagent {
    pub agent_id: String,
    pub name: String,
    pub task: String,
    pub prompt: String,
    pub status: SubagentStatus,
    pub report: String,
    /// an external agent drawing a picture, shown in its place until the picture comes
    pub image: Option<ImageRun>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageRun {
    pub by: WorkerCli,
    pub drawing: bool,
    pub failures: Vec<ImageFailure>,
    pub pictures: Vec<DrawnPicture>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DrawnPicture {
    pub file: SentFile,
    pub generated: GeneratedPicture,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionStatus {
    Pending,
    Allowed,
    Denied,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Permission {
    pub request_id: String,
    pub call_id: Option<String>,
    pub tool: String,
    pub detail: String,
    pub author: Option<String>,
    pub agent: Option<String>,
    /// an AskUserQuestion call: allowed means answered
    pub question: bool,
    pub status: PermissionStatus,
    pub reason: Option<String>,
}

/// A command the user ran with "!": `code` is none while it runs, or when it was stopped.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shell {
    pub shell_id: String,
    pub command: String,
    pub output: String,
    pub code: Option<i64>,
    pub done: bool,
    pub ms: f64,
    pub by_user: bool,
}

/// A line of the thread that is nobody's message. Worded when drawn, in the language shown then.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Error(String),
    /// a note, or why the session closed or failed
    Said(String),
    Compacted {
        auto: bool,
        before: u64,
        after: u64,
        idle: bool,
    },
    Cleared,
}

impl Notice {
    pub fn text(&self) -> String {
        match self {
            Self::Error(said) | Self::Said(said) => said.clone(),
            Self::Compacted { auto, before, after, idle } => (t().session.feed.compacted)(*auto, *before as f64, *after as f64, *idle),
            Self::Cleared => t().session.feed.cleared.to_owned(),
        }
    }
}

/// How the author of an item is named: none for the session's own agent; a sub-agent never announced is "Sub-agent".
pub fn author_name(author: Option<&str>) -> Option<&str> {
    author.map(|name| if name.is_empty() { t().session.feed.subagent } else { name })
}

/// Names Snowkite gave its sub-agents before it showed their task.
static FORMER_NAME: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^(Bob|Lulu|Gaston|Nina|Momo|Kiki|Fifi|Riri|Loulou|Zazie|Titi|Coco|Renfort [0-9]+|Helper [0-9]+)$"));

/// The thread of one session, built as its events come.
#[derive(Debug, Default)]
pub struct Feed {
    items: Vec<Item>,
    plan: Vec<PlanItem>,
    // where each one is in `items`, to be updated in place
    subagents: HashMap<String, usize>,
    tools: HashMap<String, usize>,
    permissions: HashMap<String, usize>,
    shells: HashMap<String, usize>,
    /// the calls a permission request waits for or was refused for
    asking: HashSet<String>,
    /// where the running turn's items start: a message from another session is told at the end of the turn it started
    turn_start: usize,
    /// the first event of the running turn, 0 before it
    turn_first: u64,
}

impl Feed {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The latest plan, shown apart from the thread.
    pub fn plan(&self) -> &[PlanItem] {
        &self.plan
    }

    /// Adds one event of those the thread shows ([`crate::rules::cuts::visible_events`]). Gives the first item it added or changed: those before it are as they were.
    pub fn push(&mut self, logged: &Logged) -> Option<usize> {
        let Logged { seq, at, ev } = logged;
        let (id, at) = (*seq, *at);
        // a command run with "!" is the user's own, outside the turns
        if self.turn_first == 0 && !matches!(ev, Event::State { .. } | Event::Init { .. } | Event::Shell { .. } | Event::ShellDone { .. }) {
            self.turn_first = id;
        }
        match ev {
            // the thread handed to another provider: its note says so, the text is not the user's
            Event::Start { text, images, files, handoff, quiet, sender, steered } => {
                let kind = match sender {
                    Some(sender) => Kind::Peer { from: sender.name.clone(), text: text.clone(), subagent: None },
                    None => Kind::User { text: text.clone(), images: images.clone().unwrap_or_default(), files: files.clone().unwrap_or_default(), steered: *steered },
                };
                let added = (!handoff && !quiet).then(|| self.add(id, at, kind));
                self.turn_start = self.items.len();
                added
            }
            Event::Peer { from, text, subagent } => {
                // older logs hold the sub-agents' hand-backs as messages from another session: their report is in their tab
                if text.trim_start_matches(js::is_space).starts_with("[Subagent hand-back]") {
                    return None;
                }
                let subagent = subagent.as_ref().filter(|agent| !agent.is_empty()).map(|agent| {
                    let name = self.subagents.get(agent).map_or_else(|| from.clone(), |&at| self.card(at).map_or_else(|| from.clone(), |card| card.name.clone()));
                    (agent.clone(), name)
                });
                Some(self.insert(self.turn_start, Item { id, at, kind: Kind::Peer { from: from.clone(), text: text.clone(), subagent } }))
            }
            Event::Say { who, text, provider, renamed, relay } => {
                let kind = Kind::Assistant { text: text.clone(), author: self.author(who), agent: agent(who), provider: provider.clone() };
                let added = self.add(id, at, kind);
                let Some(renamed) = renamed.as_ref().filter(|name| !name.is_empty()) else { return Some(added) };
                let Some((card, speaker)) = self.speaker(who) else { return Some(added) };
                speaker.name.clone_from(renamed);
                if let (Some(run), Some(relay)) = (&mut speaker.image, relay) {
                    run.failures.push(relay.failure.clone());
                    run.by = relay.to.clone();
                    run.drawing = false;
                }
                Some(card.min(added))
            }
            Event::Plan { items } => {
                self.plan.clone_from(items);
                None
            }
            Event::Hire { id: agent_id, r#type, name, task, prompt, worker, .. } => {
                let name = if name.is_empty() || FORMER_NAME.is_match(name).unwrap_or(false) { task } else { name };
                let card = Subagent {
                    agent_id: agent_id.clone(),
                    name: name.clone(),
                    task: if task == name { String::new() } else { task.clone() },
                    prompt: prompt.clone(),
                    image: worker.as_ref().filter(|_| r#type == "image").map(|by| ImageRun { by: by.clone(), drawing: false, failures: vec![], pictures: vec![] }),
                    ..Subagent::default()
                };
                let added = self.add(id, at, Kind::Subagent(Box::new(card)));
                self.subagents.insert(agent_id.clone(), added);
                Some(added)
            }
            Event::Report { who, text, .. } => {
                let (at, card) = self.speaker(who)?;
                card.report.clone_from(text);
                Some(at)
            }
            Event::Leave { who, ok, failure, .. } => {
                let (at, card) = self.speaker(who)?;
                card.status = if *ok { SubagentStatus::Done } else { SubagentStatus::Failed };
                if let (Some(run), Some(failure)) = (&mut card.image, failure) {
                    run.failures.push(failure.clone());
                }
                Some(at)
            }
            Event::Act { who, id: call_id, tool, detail } => {
                let call = Call {
                    tool: tool.clone(),
                    detail: detail.clone(),
                    author: self.author(who),
                    agent: agent(who),
                    call_id: call_id.clone(),
                    asked: self.asking.contains(call_id),
                    ..Call::default()
                };
                let card = self.speaker(who).and_then(|(card, speaker)| speaker.image.as_mut().map(|run| (card, run))).map(|(card, run)| {
                    run.drawing = true;
                    card
                });
                let added = self.add(id, at, Kind::Tool(Box::new(call)));
                self.tools.insert(call_id.clone(), added);
                Some(card.map_or(added, |card| card.min(added)))
            }
            Event::ActDone { id: call_id, ok, output, quiet, .. } => {
                let (at, call) = self.call(call_id)?;
                call.ok = Some(*ok);
                if let Some(output) = output {
                    call.output = Some(output.clone());
                }
                call.quiet |= quiet;
                Some(at)
            }
            Event::Diff { id: call_id, diff, .. } => {
                let (at, call) = self.call(call_id)?;
                call.diff = Some(diff.clone());
                Some(at)
            }
            Event::Ask { who, request_id, tool, detail, call_id, questions, .. } => {
                let permission = Permission {
                    request_id: request_id.clone(),
                    call_id: call_id.clone(),
                    tool: tool.clone(),
                    detail: detail.clone(),
                    author: self.author(who),
                    agent: agent(who),
                    question: questions.is_some(),
                    status: PermissionStatus::Pending,
                    reason: None,
                };
                let mut waiting = None;
                if let Some(call_id) = call_id.as_ref().filter(|_| questions.is_none()) {
                    self.asking.insert(call_id.clone());
                    waiting = self.call(call_id).map(|(at, call)| {
                        call.asked = true;
                        at
                    });
                }
                let added = self.add(id, at, Kind::Permission(Box::new(permission)));
                self.permissions.insert(request_id.clone(), added);
                Some(waiting.map_or(added, |waiting| waiting.min(added)))
            }
            Event::AskDone { request_id, allow, cancelled, reason } => {
                let &at = self.permissions.get(request_id)?;
                let Kind::Permission(permission) = &mut self.items[at].kind else { return None };
                let cancelled = cancelled.unwrap_or(false);
                permission.reason.clone_from(reason);
                permission.status = if cancelled {
                    PermissionStatus::Cancelled
                } else if *allow {
                    PermissionStatus::Allowed
                } else {
                    PermissionStatus::Denied
                };
                let Some(call_id) = permission.call_id.clone().filter(|_| *allow && !cancelled) else { return Some(at) };
                self.asking.remove(&call_id);
                let called = self.call(&call_id).map(|(at, call)| {
                    call.asked = false;
                    at
                });
                Some(called.map_or(at, |called| called.min(at)))
            }
            Event::End { ok, ms, stopped, .. } => {
                let start_id = if self.turn_first == 0 { id } else { self.turn_first };
                let added = self.add(id, at, Kind::Turn { ok: *ok, stopped: stopped.unwrap_or(false), ms: *ms, start_id });
                self.turn_start = self.items.len();
                self.turn_first = 0;
                Some(added)
            }
            Event::Files { who, caption, files, generated, result } => {
                let run = generated.as_ref().and_then(|generated| generated.run.as_ref()).and_then(|run| self.subagents.get(run)).copied();
                if let (Some(at), Some(generated)) = (run, generated)
                    && let Kind::Subagent(card) = &mut self.items[at].kind
                    && let Some(run) = &mut card.image
                {
                    run.pictures.extend(files.iter().map(|file| DrawnPicture { file: file.clone(), generated: generated.clone() }));
                    return Some(at);
                }
                let kind = Kind::Files {
                    author: self.author(who),
                    agent: agent(who),
                    caption: caption.clone().unwrap_or_default(),
                    files: files.clone(),
                    generated: generated.clone().map(Box::new),
                    result: result.clone().map(|result| Box::new((*result, ResultVersion { version: 1, replaced: false }))),
                };
                let added = self.add(id, at, kind);
                Some(if result.is_some() { self.number_results().unwrap_or(added) } else { added })
            }
            Event::Artifact { who, title, url, stored, bundle } => {
                let kind = Kind::Artifact { author: self.author(who), agent: agent(who), title: title.clone(), url: url.clone(), stored: stored.clone(), bundle: bundle.clone() };
                Some(self.add(id, at, kind))
            }
            Event::Shell { id: shell_id, command } => {
                let added = self.add(id, at, Kind::Shell(Shell { shell_id: shell_id.clone(), command: command.clone(), ..Shell::default() }));
                self.shells.insert(shell_id.clone(), added);
                Some(added)
            }
            Event::ShellDone { id: shell_id, code, output, ms, by_user } => {
                let &at = self.shells.get(shell_id)?;
                let Kind::Shell(shell) = &mut self.items[at].kind else { return None };
                shell.output.clone_from(output);
                (shell.code, shell.done, shell.ms, shell.by_user) = (*code, true, *ms, by_user.unwrap_or(false));
                Some(at)
            }
            Event::Compact { auto, before, after, idle } => {
                Some(self.add(id, at, Kind::Notice(Notice::Compacted { auto: *auto, before: *before, after: *after, idle: idle.unwrap_or(false) })))
            }
            Event::Cleared {} => {
                self.items.clear();
                self.plan.clear();
                for places in [&mut self.subagents, &mut self.tools, &mut self.permissions, &mut self.shells] {
                    places.clear();
                }
                self.turn_start = 0;
                Some(self.add(id, at, Kind::Notice(Notice::Cleared)))
            }
            Event::Error { message } => Some(self.add(id, at, Kind::Notice(Notice::Error(message.clone())))),
            Event::Note { text } => Some(self.add(id, at, Kind::Notice(Notice::Said(text.clone())))),
            Event::Branch { what, branch, base, behind } => {
                Some(self.add(id, at, Kind::Branch { what: what.clone(), branch: branch.clone(), base: base.clone(), behind: behind.filter(|&behind| behind > 0) }))
            }
            Event::State { state: SessionState::Closed | SessionState::Error | SessionState::Done, reason: Some(reason) } if !reason.is_empty() => {
                Some(self.add(id, at, Kind::Notice(Notice::Said(reason.clone()))))
            }
            Event::Cut { why, exchanges, files, .. } => {
                let added = (*why == CutReason::Rewind).then(|| self.add(id, at, Kind::Rewound { exchanges: exchanges.unwrap_or(0), files: *files }));
                (self.turn_start, self.turn_first) = (self.items.len(), 0);
                added
            }
            Event::Forked { from, name } => {
                let added = self.add(id, at, Kind::Forked { from: from.clone(), name: name.clone() });
                (self.turn_start, self.turn_first) = (self.items.len(), 0);
                Some(added)
            }
            Event::State { .. } | Event::Init { .. } | Event::Think { .. } | Event::Checkpoint { .. } | Event::Uncut { .. } | Event::Other => None,
        }
    }

    /// Lets go of what started before event `seq`, as the log did.
    pub fn forget_before(&mut self, seq: u64) {
        let mut kept = 0;
        // where each item goes, and none for those that go away
        let moved: Vec<Option<usize>> = self
            .items
            .iter()
            .map(|item| {
                (item.id >= seq).then(|| {
                    kept += 1;
                    kept - 1
                })
            })
            .collect();
        self.turn_start = moved[..self.turn_start].iter().flatten().count();
        self.items.retain(|item| item.id >= seq);
        for places in [&mut self.subagents, &mut self.tools, &mut self.permissions, &mut self.shells] {
            places.retain(|_, at| moved[*at].map(|now| *at = now).is_some());
        }
    }

    fn add(&mut self, id: u64, at: f64, kind: Kind) -> usize {
        self.items.push(Item { id, at, kind });
        self.items.len() - 1
    }

    /// Numbers the result cards again: the first that changed.
    fn number_results(&mut self) -> Option<usize> {
        let mut cards: Vec<_> = (self.items.iter_mut().enumerate())
            .filter_map(|(at, item)| match &mut item.kind {
                Kind::Files { result: Some(card), .. } => Some((at, card)),
                _ => None,
            })
            .collect();
        let versions = result_versions(cards.iter().map(|(_, card)| card.0.title.as_str()));
        let mut first = None;
        for ((at, card), version) in cards.iter_mut().zip(versions) {
            if std::mem::replace(&mut card.1, version) != version {
                first = first.or(Some(*at));
            }
        }
        first
    }

    fn insert(&mut self, at: usize, item: Item) -> usize {
        if at < self.items.len() {
            for places in [&mut self.subagents, &mut self.tools, &mut self.permissions, &mut self.shells] {
                places.values_mut().filter(|place| **place >= at).for_each(|place| *place += 1);
            }
        }
        self.items.insert(at, item);
        at
    }

    fn card(&self, at: usize) -> Option<&Subagent> {
        match &self.items[at].kind {
            Kind::Subagent(card) => Some(card),
            _ => None,
        }
    }

    /// The card of a sub-agent, and where it is.
    fn speaker(&mut self, who: &str) -> Option<(usize, &mut Subagent)> {
        let &at = self.subagents.get(who)?;
        match &mut self.items[at].kind {
            Kind::Subagent(card) => Some((at, card)),
            _ => None,
        }
    }

    fn call(&mut self, call_id: &str) -> Option<(usize, &mut Call)> {
        let &at = self.tools.get(call_id)?;
        match &mut self.items[at].kind {
            Kind::Tool(call) => Some((at, call)),
            _ => None,
        }
    }

    fn author(&self, who: &str) -> Option<String> {
        agent(who).map(|who| self.subagents.get(&who).and_then(|&at| self.card(at)).map_or_else(String::new, |card| card.name.clone()))
    }
}

fn agent(who: &str) -> Option<String> {
    (who != MAIN).then(|| who.to_owned())
}

/// One entry of a tab: items by their places in the feed.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    Item(usize),
    /// a run of tool calls in a row, shown as one line that opens on the calls
    Tools(Vec<usize>),
    /// a call shown on its own (`Preferences.detailedActions`): with its diff when it changed a file
    Action(usize),
    /// image runs in a row
    Pictures(Vec<usize>),
}

impl Row {
    pub fn first(&self) -> usize {
        match self {
            Self::Item(at) | Self::Action(at) => *at,
            Self::Tools(all) | Self::Pictures(all) => all[0],
        }
    }

    fn last(&self) -> usize {
        match self {
            Self::Item(at) | Self::Action(at) => *at,
            Self::Tools(all) | Self::Pictures(all) => all[all.len() - 1],
        }
    }
}

/// A call that only asks for a picture: the run that draws it stands for it in the conversation.
fn asks_picture(call: &Call) -> bool {
    static GENERATE: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^mcp__.+__generate_image$"));
    call.ok != Some(false) && (GENERATE.is_match(&call.tool).unwrap_or(false) || (call.tool == "ToolSearch" && call.detail.contains("generate_image")))
}

/// A call that only shows what was made: its card stands for it in the conversation.
fn shows_result(call: &Call) -> bool {
    static SHOW: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^mcp__.+__show_result$"));
    SHOW.is_match(&call.tool).unwrap_or(false) || (call.tool == "ToolSearch" && call.detail == "select:mcp__open-space__show_result")
}

/// Adds item `at` to the entries, when the tab shows it.
fn enter(rows: &mut Vec<Row>, items: &[Item], at: usize, of: Option<&str>, detailed: bool) {
    let kind = &items[at].kind;
    let owner = match kind {
        Kind::Assistant { agent, .. } | Kind::Files { agent, .. } | Kind::Artifact { agent, .. } => agent.as_deref(),
        Kind::Tool(call) => call.agent.as_deref(),
        Kind::Permission(permission) => permission.agent.as_deref(),
        _ => None,
    };
    let shown = match of {
        None => matches!(kind, Kind::Permission(_)) || owner.is_none(),
        Some(of) => matches!(kind, Kind::Assistant { .. } | Kind::Tool(_) | Kind::Permission(_) | Kind::Files { .. } | Kind::Artifact { .. }) && owner == Some(of),
    };
    if !shown {
        return;
    }
    match kind {
        Kind::Subagent(card) if card.image.is_some() => match rows.last_mut() {
            Some(Row::Pictures(runs)) => runs.push(at),
            _ => rows.push(Row::Pictures(vec![at])),
        },
        Kind::Tool(call) if call.asked || (of.is_none() && (asks_picture(call) || shows_result(call))) => {}
        Kind::Tool(_) if detailed => rows.push(Row::Action(at)),
        Kind::Tool(_) => match rows.last_mut() {
            Some(Row::Tools(calls)) => calls.push(at),
            _ => rows.push(Row::Tools(vec![at])),
        },
        _ => rows.push(Row::Item(at)),
    }
}

/// What one tab of the thread shows. The conversation (`agent` none): the user, the session's own agent, the questions
/// and permissions of everyone, one card per sub-agent, the turns. A sub-agent's tab: only what it said and did.
pub fn thread_of(items: &[Item], agent: Option<&str>, detailed: bool) -> Vec<Row> {
    let mut rows = Vec::new();
    (0..items.len()).for_each(|at| enter(&mut rows, items, at, agent, detailed));
    rows
}

/// Brings the conversation's entries up to date when the items changed from `from` on, and gives the first entry that
/// is not as it was (or holds an item that changed). Their number when none is: what changed is only a sub-agent's.
pub(super) fn regroup(rows: &mut Vec<Row>, items: &[Item], from: usize, detailed: bool) -> usize {
    let mut keep = rows.partition_point(|row| row.first() < from);
    let mut start = from;
    // a run that ends before what changed may grow with what follows: it is read again
    if let Some(run @ (Row::Tools(_) | Row::Pictures(_))) = keep.checked_sub(1).map(|last| &rows[last]) {
        (keep, start) = (keep - 1, run.first());
    }
    let before = rows.split_off(keep);
    (start..items.len()).for_each(|at| enter(rows, items, at, None, detailed));
    keep + before.iter().zip(&rows[keep..]).take_while(|(before, after)| before == after && after.last() < from).count()
}

/// The "!" commands of a session still running: started, not ended yet (what Escape stops).
pub fn running_shells(events: &[Logged]) -> Vec<String> {
    let mut running: Vec<String> = Vec::new();
    for logged in events {
        match &logged.ev {
            Event::Shell { id, .. } if !running.contains(id) => running.push(id.clone()),
            Event::ShellDone { id, .. } => running.retain(|running| running != id),
            _ => {}
        }
    }
    running
}

/// The image runs of a session, which Escape stops first.
pub fn running_drawings(session: &Session) -> Vec<String> {
    session.workers.iter().flatten().filter(|worker| worker.kind.as_str() == "image").map(|worker| worker.id.clone()).collect()
}

/// The turn under way: when it started and its first item.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub start_id: u64,
    pub at: f64,
}

/// None when the thread ends on a finished turn.
pub fn current_turn(items: &[Item], busy_since: Option<f64>) -> Option<Turn> {
    let after = items.iter().rposition(|item| matches!(item.kind, Kind::Turn { .. })).map_or(0, |end| end + 1);
    items[after..].iter().find(|item| !matches!(item.kind, Kind::Shell(_))).map(|first| Turn { start_id: first.id, at: busy_since.map_or(first.at, |since| since.max(first.at)) })
}

/// The end of the last turn, while nothing was asked since (`lastTurnOf`, `src/state/message-points.ts`).
pub fn last_turn_of(items: &[Item]) -> Option<u64> {
    let last = items.iter().rev().find(|item| matches!(item.kind, Kind::User { steered: false, .. } | Kind::Turn { .. }))?;
    matches!(last.kind, Kind::Turn { .. }).then_some(last.id)
}

/// What the session's own agent is doing in the turn under way: the tool still running, else (none) thinking.
pub fn turn_phase(items: &[Item]) -> Option<&str> {
    let last = items.iter().rev().find(|item| match &item.kind {
        Kind::Tool(call) => call.agent.is_none(),
        Kind::Assistant { agent, .. } => agent.is_none(),
        _ => false,
    })?;
    match &last.kind {
        Kind::Tool(call) if call.ok.is_none() => Some(&call.tool),
        _ => None,
    }
}

/// The word of a turn, picked by its first event so it stays the same while it runs and once it is over.
pub fn turn_word<T>(start_id: u64, words: &[T]) -> Option<&T> {
    words.get((start_id % words.len().max(1) as u64) as usize)
}

/// A tool's name as Claude Code writes it: "Bash", and an MCP server's tool as "claude-in-chrome - navigate (MCP)".
pub fn action_name(tool: &str) -> String {
    static MCP: LazyLock<Regex> = LazyLock::new(|| js::regex(r"^mcp__(.+?)__(.+)$"));
    match MCP.captures(tool) {
        Ok(Some(parts)) => format!("{} - {} (MCP)", &parts[1], &parts[2]),
        _ => tool.to_owned(),
    }
}

/// The session's own answer `n` from the end (1: the last), for /copy; none when there is none that far back.
pub fn answer_from_end(items: &[Item], n: usize) -> Option<&str> {
    items
        .iter()
        .rev()
        .filter_map(|item| match &item.kind {
            Kind::Assistant { text, agent: None, .. } => Some(text.as_str()),
            _ => None,
        })
        .nth(n.max(1) - 1)
}

/// What heads an export, and how its times are written.
pub struct Heading<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub you: &'a str,
    pub clock: &'a dyn Fn(f64) -> String,
}

/// The conversation as Markdown, for /export: the user's messages and the session's answers, each with its time.
pub fn conversation_markdown(items: &[Item], heading: &Heading) -> String {
    let Heading { name, folder, you, clock } = heading;
    let mut parts = vec![format!("# {name}"), (*folder).to_owned()];
    for item in items {
        let (who, text) = match &item.kind {
            Kind::User { text, .. } => (you, text),
            Kind::Assistant { text, agent: None, .. } => (name, text),
            _ => continue,
        };
        parts.push(format!("**{who}** · {}\n\n{text}", clock(item.at)));
    }
    format!("{}\n", parts.join("\n\n"))
}

/// Where Snowkite serves its own copy of a published page: with its pictures and files when it has them.
pub fn page_copy(bundle: Option<&str>, stored: Option<&str>, session: &str) -> Option<String> {
    let machine = machine_of(session);
    // a machine's page is the single copy it stored: this computer has none of its files under /pages/
    if let Some(bundle) = bundle.filter(|bundle| !bundle.is_empty())
        && machine.is_none()
    {
        return Some(format!("/pages/{}/", bundle.split('.').next().unwrap_or_default()));
    }
    let stored = stored.filter(|stored| !stored.is_empty())?;
    Some(match machine {
        Some(machine) => format!("/machines/{machine}/attachments/{stored}"),
        None => format!("/attachments/{stored}"),
    })
}

/// The claude.ai pages a text links to, each once.
pub fn claude_page_links(text: &str) -> Vec<&str> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| js::regex(r"https://claude\.ai/(?:code/)?(?:artifact|public/artifacts)/[A-Za-z0-9_-]{1,100}"));
    let mut links: Vec<&str> = Vec::new();
    for found in LINK.find_iter(text).flatten() {
        if !links.contains(&found.as_str()) {
            links.push(found.as_str());
        }
    }
    links
}

#[derive(Debug, Clone, PartialEq)]
pub struct PublishedPage {
    pub url: String,
    pub title: String,
    pub copy: Option<String>,
}

/// The pages the session published on claude.ai, and those a message of the conversation links to (untitled), the
/// latest first: a page published again keeps its place at the top with its new title.
pub fn published_pages(items: &[Item], session: &str) -> Vec<PublishedPage> {
    let mut pages: Vec<PublishedPage> = Vec::new();
    for item in items {
        match &item.kind {
            Kind::Artifact { title, url, stored, bundle, .. } => {
                let before = pages.iter().position(|page| &page.url == url).map(|at| pages.remove(at));
                let (old_title, old_copy) = before.map_or_else(Default::default, |page| (page.title, page.copy));
                pages.push(PublishedPage {
                    url: url.clone(),
                    title: if title.is_empty() { old_title } else { title.clone() },
                    copy: page_copy(bundle.as_deref(), stored.as_deref(), session).or(old_copy),
                });
            }
            Kind::User { text, .. } | Kind::Assistant { text, .. } => {
                for url in claude_page_links(text) {
                    if !pages.iter().any(|page| page.url == url) {
                        pages.push(PublishedPage { url: url.to_owned(), title: String::new(), copy: None });
                    }
                }
            }
            _ => {}
        }
    }
    pages.reverse();
    pages
}

/// The last claude.ai page the session published or the user linked to in a message, with that item's id.
pub fn last_new_page(items: &[Item]) -> Option<(u64, String)> {
    items.iter().rev().find_map(|item| match &item.kind {
        Kind::Artifact { url, .. } => Some((item.id, url.clone())),
        Kind::User { text, .. } => claude_page_links(text).last().map(|url| (item.id, (*url).to_owned())),
        _ => None,
    })
}
