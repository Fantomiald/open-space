//! What is typed in the panels: each text of a pipeline by its name, read from the draft and written back in it as the
//! page does (the `onChange` of `TeamFlow.tsx` and `ScriptFields.tsx`).

use snowkite_core::protocol::{LateAction, TeamInput, TeamLimit, TeamMember, TeamWait, TriggerRestrict};
use snowkite_core::rules::js;
use snowkite_core::rules::scripts::{DEFAULT_SCRIPT_MINUTES, MAX_SCRIPT_COMMAND, MAX_SCRIPT_MINUTES};
use snowkite_core::state::teams::graph::LEAD;

use super::draft::with_member;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Text {
    Name,
    Job,
    Prompt,
    Command,
    Role,
    Folder,
    Rules,
    Plugins,
    Servers,
    Skills,
    Tools,
    Model,
    Limit,
    ScriptCommand,
    ScriptMinutes,
    ScriptKeys,
    WaitLabel,
    WaitRepo,
    WaitMinutes,
    /// what is looked for in the panel that adds a step: not the pipeline's
    Search,
}

impl Text {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Job => "job",
            Self::Prompt => "prompt",
            Self::Command => "command",
            Self::Role => "role",
            Self::Folder => "folder",
            Self::Rules => "rules",
            Self::Plugins => "plugins",
            Self::Servers => "servers",
            Self::Skills => "skills",
            Self::Tools => "tools",
            Self::Model => "model",
            Self::Limit => "limit",
            Self::ScriptCommand => "script",
            Self::ScriptMinutes => "script-minutes",
            Self::ScriptKeys => "script-keys",
            Self::WaitLabel => "wait-label",
            Self::WaitRepo => "wait-repo",
            Self::WaitMinutes => "wait-minutes",
            Self::Search => "search",
        }
    }

    /// Typed as it is, what is saved of it being tidied: one item a line, or a number for a moment out of bounds.
    pub fn loose(self) -> bool {
        matches!(self, Self::Rules | Self::Plugins | Self::Servers | Self::Skills | Self::Tools | Self::ScriptKeys | Self::Limit | Self::ScriptMinutes | Self::Search)
    }

    /// The most it takes, in UTF-16 units.
    fn most(self) -> Option<usize> {
        Some(match self {
            Self::Name => 40,
            Self::Job | Self::WaitLabel => 60,
            Self::Command => 100,
            Self::Role => 64,
            Self::Model => 80,
            Self::WaitRepo => 200,
            Self::ScriptCommand => MAX_SCRIPT_COMMAND,
            _ => return None,
        })
    }

    pub fn number(self) -> bool {
        matches!(self, Self::Limit | Self::ScriptMinutes | Self::WaitMinutes)
    }

    pub fn read(self, team: &TeamInput, id: &str) -> String {
        let lines = |lines: &[String]| lines.join("\n");
        let off = |restrict: &Option<TriggerRestrict>, of: fn(&TriggerRestrict) -> &Vec<String>| restrict.as_ref().map(|restrict| lines(of(restrict))).unwrap_or_default();
        if id == LEAD {
            return match self {
                Self::Name => team.lead.name.clone(),
                Self::Prompt => team.lead.prompt.clone(),
                Self::Model => team.lead.model.clone(),
                Self::Plugins => off(&team.lead.restrict, |restrict| &restrict.plugins),
                Self::Servers => off(&team.lead.restrict, |restrict| &restrict.mcp_servers),
                Self::Skills => off(&team.lead.restrict, |restrict| &restrict.skills),
                Self::Tools => off(&team.lead.restrict, |restrict| &restrict.tools),
                _ => String::new(),
            };
        }
        let Some(member) = team.members.iter().find(|member| member.id == id) else { return String::new() };
        match self {
            Self::Name => member.name.clone(),
            Self::Job => member.job.clone(),
            Self::Prompt => member.prompt.clone(),
            Self::Command => member.command.clone(),
            Self::Role => member.role.clone().unwrap_or_default(),
            Self::Folder => member.cwd.clone().unwrap_or_default(),
            Self::Model => member.model.clone(),
            Self::Rules => lines(member.allowed_tools.as_deref().unwrap_or_default()),
            Self::Plugins => off(&member.restrict, |restrict| &restrict.plugins),
            Self::Servers => off(&member.restrict, |restrict| &restrict.mcp_servers),
            Self::Skills => off(&member.restrict, |restrict| &restrict.skills),
            Self::Tools => off(&member.restrict, |restrict| &restrict.tools),
            Self::Limit => member.limit.as_ref().map(|limit| limit.minutes.to_string()).unwrap_or_default(),
            Self::ScriptCommand => member.script.as_ref().map(|script| script.command.clone()).unwrap_or_default(),
            Self::ScriptMinutes => member.script.as_ref().map(|script| script.minutes.to_string()).unwrap_or_default(),
            Self::ScriptKeys => member.script.as_ref().map(|script| lines(&script.keys)).unwrap_or_default(),
            Self::WaitLabel => member.wait.as_ref().and_then(label_of).unwrap_or_default().to_owned(),
            Self::WaitRepo => match &member.wait {
                Some(TeamWait::PullRequest { repo, .. }) => repo.clone().unwrap_or_default(),
                _ => String::new(),
            },
            Self::WaitMinutes => match &member.wait {
                Some(TeamWait::Delay { minutes, .. }) => minutes.to_string(),
                _ => String::new(),
            },
            Self::Search => String::new(),
        }
    }

    pub fn write(self, team: &TeamInput, id: &str, typed: &str) -> TeamInput {
        let typed = self.most().map_or_else(|| typed.to_owned(), |most| js::head(typed, most));
        if id == LEAD {
            let mut next = team.clone();
            match self {
                Self::Name => next.lead.name = typed,
                Self::Prompt => next.lead.prompt = typed,
                Self::Model => next.lead.model = js::trim(&typed).to_owned(),
                Self::Plugins | Self::Servers | Self::Skills | Self::Tools => self.put_off(&mut next.lead.restrict, lines_of(&typed)),
                _ => {}
            }
            return next;
        }
        with_member(team, id, |member| self.put(member, typed))
    }

    fn put(self, member: &mut TeamMember, typed: String) {
        let trimmed = || Some(js::trim(&typed).to_owned()).filter(|text| !text.is_empty());
        let lines = || lines_of(&typed);
        match self {
            Self::Name => member.name = typed,
            Self::Job => member.job = typed,
            Self::Prompt => member.prompt = typed,
            Self::Command => member.command = typed.strip_prefix('/').unwrap_or(&typed).to_owned(),
            Self::Role => member.role = trimmed(),
            Self::Folder => member.cwd = trimmed(),
            Self::Model => member.model = trimmed().unwrap_or_default(),
            Self::Rules => member.allowed_tools = Some(lines()).filter(|rules| !rules.is_empty()),
            Self::Plugins | Self::Servers | Self::Skills | Self::Tools => self.put_off(&mut member.restrict, lines()),
            Self::Limit => {
                let action = member.limit.as_ref().map_or(LateAction::Notify, |limit| limit.action.clone());
                member.limit = number(&typed).filter(|minutes| *minutes > 0.0).map(|minutes| TeamLimit { minutes: minutes as u64, action });
            }
            Self::ScriptCommand | Self::ScriptMinutes | Self::ScriptKeys => {
                let Some(script) = &mut member.script else { return };
                match self {
                    Self::ScriptCommand => script.command = typed,
                    // a number field holds a number or nothing: nothing is the default, a number is brought within the bounds
                    Self::ScriptMinutes => script.minutes = number(&typed).map_or(DEFAULT_SCRIPT_MINUTES, |minutes| minutes.clamp(1.0, MAX_SCRIPT_MINUTES as f64) as u64),
                    _ => script.keys = lines(),
                }
            }
            Self::WaitLabel => {
                if let Some(TeamWait::You { label } | TeamWait::Lead { label } | TeamWait::Delay { label, .. } | TeamWait::PullRequest { label, .. }) = &mut member.wait {
                    *label = Some(typed).filter(|label| !label.is_empty());
                }
            }
            Self::WaitRepo => {
                if let Some(TeamWait::PullRequest { repo, .. }) = &mut member.wait {
                    *repo = trimmed();
                }
            }
            Self::WaitMinutes => {
                if let Some(TeamWait::Delay { minutes, .. }) = &mut member.wait {
                    *minutes = number(&typed).map_or(1, |typed| typed.max(1.0) as u64);
                }
            }
            Self::Search => {}
        }
    }

    /// One of the lists of what a session starts without, a member's or the lead's.
    fn put_off(self, restrict: &mut Option<TriggerRestrict>, lines: Vec<String>) {
        let restrict = restrict.get_or_insert_default();
        match self {
            Self::Plugins => restrict.plugins = lines,
            Self::Servers => restrict.mcp_servers = lines,
            Self::Skills => restrict.skills = lines,
            Self::Tools => restrict.tools = lines,
            _ => {}
        }
    }
}

fn lines_of(typed: &str) -> Vec<String> {
    typed.split('\n').map(js::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

/// A whole number, rounded as the page rounds it. A number field gives nothing for what is no number.
fn number(typed: &str) -> Option<f64> {
    js::trim(typed).parse::<f64>().ok().filter(|number| number.is_finite()).map(js::round)
}

pub fn label_of(wait: &TeamWait) -> Option<&str> {
    match wait {
        TeamWait::You { label } | TeamWait::Lead { label } | TeamWait::Delay { label, .. } | TeamWait::PullRequest { label, .. } => label.as_deref(),
        TeamWait::Other => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::Typing;
    use serde_json::json;

    fn team() -> TeamInput {
        serde_json::from_value(json!({ "name": "T", "cwd": "/w", "lead": { "name": "Lena" }, "members": [
            { "id": "a", "name": "A" },
            { "id": "s", "name": "S", "script": { "command": "npm test", "minutes": 10, "keys": [] } },
            { "id": "w", "name": "W", "after": ["a"], "wait": { "kind": "delay", "minutes": 60 } },
        ] }))
        .expect("a pipeline")
    }

    fn after(what: Text, id: &str, typed: &str) -> String {
        what.read(&what.write(&team(), id, typed), id)
    }

    #[test]
    fn what_is_typed_is_kept_as_the_page_keeps_it() {
        assert_eq!(after(Text::Name, "a", " Ana "), " Ana ");
        assert_eq!(after(Text::Name, LEAD, "Lea"), "Lea");
        assert_eq!(after(Text::Name, "a", &"x".repeat(50)).len(), 40);
        assert_eq!(after(Text::Command, "a", "/review"), "review");
        assert_eq!(after(Text::Role, "a", " qa "), "qa");
        assert_eq!(after(Text::Rules, "a", "Bash(ls)\n\n Edit "), "Bash(ls)\nEdit");
        assert_eq!(Text::Rules.write(&team(), "a", "\n").members[0].allowed_tools, None);
        for (typed, kept) in [("", ""), ("0", ""), ("-3", ""), ("2.6", "3"), ("x", ""), ("45", "45")] {
            assert_eq!(after(Text::Limit, "a", typed), kept, "{typed}");
        }
        for (typed, kept) in [("", "10"), ("0", "1"), ("9999", "1440"), ("30", "30")] {
            assert_eq!(after(Text::ScriptMinutes, "s", typed), kept, "{typed}");
        }
        for (typed, kept) in [("", "1"), ("0", "1"), ("90", "90")] {
            assert_eq!(after(Text::WaitMinutes, "w", typed), kept, "{typed}");
        }
        assert_eq!(after(Text::WaitLabel, "w", "Lunch"), "Lunch");
        assert_eq!(label_of(Text::WaitLabel.write(&team(), "w", "").members[2].wait.as_ref().unwrap()), None);
    }

    #[test]
    fn a_field_says_the_draft_but_never_over_what_is_being_typed() {
        let mut field = Typing::default();
        field.follow("a\nb");
        field.edit.replace_text("a\nb\n");
        // asked for again between the key and what it changes
        field.follow("a\nb");
        assert_eq!(field.edit.text, "a\nb\n");
        field.typed(Text::Rules.loose(), "a\nb");
        assert_eq!(field.edit.text, "a\nb\n", "the empty line just begun stays");
        field.follow("a");
        assert_eq!(field.edit.text, "a", "undone");
        field.edit.replace_text("/x");
        field.typed(Text::Command.loose(), "x");
        assert_eq!(field.edit.text, "x");
    }
}
