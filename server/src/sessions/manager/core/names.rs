//! Who goes by which name, and the other sessions a message names with "@".

use std::collections::HashSet;
use std::rc::Rc;

use shared::lists::mentions::{Named, Names, is_named_by, mention_names};
use shared::types::{Mention, SessionInfo};

use crate::base::text;
use crate::i18n::st;
use crate::sessions::manager::{PipelineRun, SessionManager};
use crate::sessions::session::Session;
use crate::tools::catalog::{agent_runner, tools_not_sessions};

/// The longest name of a session, in UTF-16 units.
pub(crate) const MAX_NAME: i64 = 40;

fn named(info: &SessionInfo) -> Named<'_> {
    Named { name: &info.name, title: info.title.as_deref(), tags: info.tags.as_deref().unwrap_or_default() }
}

fn run_named(run: &PipelineRun) -> Named<'_> {
    Named { name: &run.name, title: None, tags: &run.tags }
}

/// `text.replace(home, '~')`.
fn shortened(folder: &str, home: &str) -> String {
    if home.is_empty() { folder.to_owned() } else { folder.replacen(home, "~", 1) }
}

impl SessionManager {
    /// What the other sessions go by, in lower case: their names, their titles and the names their processes run under.
    pub(crate) fn taken_names(&self, except: &str) -> HashSet<String> {
        let others = self.all().into_iter().filter(|session| session.id() != except);
        others
            .flat_map(|session| {
                // not a copy of it: a long list is asked at each launch
                let name = session.get().info.name.clone();
                [Some(name), Some(session.shown_name()), session.live_name()]
            })
            .flatten()
            .filter(|name| !name.is_empty())
            .map(|name| name.to_lowercase())
            .collect()
    }

    /// `wanted`, or numbered ("Margot 2") when another session than `except` goes by it, in any case.
    pub fn free_name(&self, wanted: &str, except: &str) -> String {
        let taken = self.taken_names(except);
        (1..)
            .map(|count| {
                if count == 1 {
                    return wanted.to_owned();
                }
                let number = format!(" {count}");
                format!("{}{number}", text::slice(wanted, 0, Some(MAX_NAME - number.len() as i64)))
            })
            .find(|name| !taken.contains(&name.to_lowercase()))
            .expect("a free name")
    }

    /// Who a SendMessage call writes to, for the thread: a session named by Claude Code as is, one of ours answered at
    /// its socket by its name, any other socket as "another session".
    pub(crate) fn peer_name(&self, address: &str) -> String {
        let sessions = self.all();
        if !address.starts_with("uds:") && !address.starts_with('/') {
            return sessions.iter().find(|session| session.address_name() == address).map_or_else(|| address.to_owned(), |session| session.shown_name());
        }
        sessions.iter().find(|session| session.answers_at(address)).map_or_else(|| st().normalizer.recipient_unknown.to_owned(), |session| session.shown_name())
    }

    /// The other sessions a message of `session_id` names with "@", by name or tag: each woken up (a released process
    /// cannot be reached) and introduced to Claude, with how to write to it, or as asleep when it cannot be woken ("":
    /// none named).
    pub(crate) fn introduce_mentioned(&self, session_id: &str, text: &str) -> String {
        if !text.contains('@') {
            return String::new();
        }
        let all: Vec<(Rc<Session>, SessionInfo)> = self.all().into_iter().map(|session| (session.clone(), session.snapshot())).collect();
        let run_id = all.iter().find(|(_, info)| info.id == session_id).and_then(|(_, info)| info.team.as_ref().map(|team| team.run_id.clone()));
        let mates: HashSet<String> = run_id.as_deref().map(|run| self.deps.team_names(run)).unwrap_or_default().iter().map(|name| name.to_lowercase()).collect();
        let runs: Vec<PipelineRun> = self.deps.pipelines().into_iter().filter(|run| Some(&run.id) != run_id.as_ref()).collect();
        let others: Vec<&(Rc<Session>, SessionInfo)> = all.iter().filter(|(_, info)| info.id != session_id).collect();
        let own = all.iter().find(|(_, info)| info.id == session_id).map(|(_, info)| info);
        let provider = own.and_then(|info| info.provider.as_deref());
        // a session called as a tool keeps its name: "@Linear" is then that session
        let sessions_named = others.iter().flat_map(|(_, info)| [Some(info.name.as_str()), info.title.as_deref()]).flatten();
        let runner = provider.map_or_else(|| self.account_of(session_id), agent_runner);
        let tools = tools_not_sessions(self.deps.named_tools(&runner, provider.is_none()), sessions_named.chain(runs.iter().map(|run| run.name.as_str())));
        let tool_names: Vec<String> = tools.iter().map(|tool| tool.name.clone()).collect();
        let written: HashSet<String> = Names::new(&tool_names).find(text).into_iter().map(|each| each.name).collect();
        let tools_said = tools.iter().filter(|tool| written.contains(&tool.name)).map(|tool| match &tool.server {
            Some(server) => (st().prompt.mention_tool)(&tool.name, server, provider.is_none()),
            None => (st().prompt.mention_github)(&tool.name),
        });
        let tool_names: HashSet<String> = tool_names.iter().map(|name| name.to_lowercase()).collect();
        let names = mention_names(others.iter().map(|(_, info)| named(info)).chain(runs.iter().map(run_named)));
        let kept = |name: &str| !mates.contains(&name.to_lowercase()) && !tool_names.contains(&name.to_lowercase());
        let mentions: Vec<Mention> = Names::new(&names).find(text).into_iter().filter(|each| kept(&each.name)).collect();
        let pipelines: Vec<(&PipelineRun, Rc<Session>, &str)> = runs
            .iter()
            .filter_map(|run| {
                let mention = mentions.iter().find(|each| is_named_by(&each.name, run_named(run)))?;
                let lead = all.iter().find(|(_, info)| info.id == run.lead_session_id)?;
                Some((run, lead.0.clone(), mention.name.as_str()))
            })
            .collect();
        let found: Vec<(&Rc<Session>, &SessionInfo, &str)> = others
            .iter()
            .filter_map(|(session, info)| {
                let of_a_named_run = |mention: &str| pipelines.iter().any(|(run, _, named)| Some(&run.id) == info.team.as_ref().map(|team| &team.run_id) && *named == mention);
                let mention = mentions.iter().find(|each| is_named_by(&each.name, named(info)) && !of_a_named_run(&each.name))?;
                Some((session, info, mention.name.as_str()))
            })
            .collect();
        let home = self.deps.home().to_string_lossy().into_owned();
        let words = &st().prompt;
        // SendMessage only joins two sessions of Claude Code
        let on_agent = provider.is_some();
        let introduced = pipelines.iter().map(|(run, lead, mention)| {
            if lead.wake() {
                (words.mention_pipeline)(mention, &run.name, &lead.shown_name(), &write_to(lead, on_agent || lead.snapshot().provider.is_some()))
            } else {
                (words.mention_asleep)(mention, &lead.shown_name())
            }
        });
        let sessions = found.iter().map(|(session, info, mention)| {
            if session.wake() {
                let by_tag = !is_named_by(mention, Named { tags: &[], ..named(info) });
                let through = on_agent || info.provider.is_some();
                let title = session.title_shown();
                let address = if through { title.clone() } else { session.address_name() };
                (words.mention)(mention, &title, &shortened(&info.cwd, &home), &write_to(session, through), &address, by_tag)
            } else {
                (words.mention_asleep)(mention, &session.title_shown())
            }
        });
        tools_said.chain(introduced).chain(sessions).collect::<Vec<_>>().join("\n")
    }
}

/// How a session writes to another: through Claude Code's own tool, or through Snowkite's when one of them runs on an agent.
fn write_to(to: &Session, through_snowkite: bool) -> String {
    if through_snowkite { format!("send_message (open-space), sessionId: \"{}\"", to.id()) } else { format!("SendMessage, to: \"{}\"", to.address_name()) }
}
