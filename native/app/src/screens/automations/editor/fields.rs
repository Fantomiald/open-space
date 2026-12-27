//! What is typed in the editor: each text of an automation by its name, read from the draft and written back in it as
//! the page does (the `onChange` of `AutomataDialog.tsx` and `ScriptFields.tsx`).

use rune::{Key, TextEdit};
use snowkite_core::protocol::{TriggerInput, TriggerScript};
use snowkite_core::rules::js;
use snowkite_core::rules::scripts::{DEFAULT_SCRIPT_MINUTES, MAX_SCRIPT_COMMAND, MAX_SCRIPT_MINUTES};
use snowkite_core::rules::triggers::{MAX_RUN_COST, MAX_RUN_MINUTES, MAX_TRIGGER_NAME};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Text {
    Name,
    Prompt,
    Command,
    Minutes,
    Keys,
    Cron,
    Model,
    MaxCost,
    MaxMinutes,
    Rules,
    Plugins,
    Servers,
    ClaudeMd,
    Skills,
}

impl Text {
    pub fn key(self) -> &'static str {
        match self {
            Self::Name => "auto-name",
            Self::Prompt => "auto-prompt",
            Self::Command => "auto-script-command",
            Self::Minutes => "auto-script-minutes",
            Self::Keys => "auto-script-keys",
            Self::Cron => "auto-cron",
            Self::Model => "auto-agent-model",
            Self::MaxCost => "auto-max-cost",
            Self::MaxMinutes => "auto-max-minutes",
            Self::Rules => "auto-rules",
            Self::Plugins => "auto-plugins-off",
            Self::Servers => "auto-servers-off",
            Self::ClaudeMd => "auto-claude-md-off",
            Self::Skills => "auto-skills-off",
        }
    }

    /// Typed as it is, what is saved of it being tidied: one item a line, or a number for a moment out of bounds.
    fn loose(self) -> bool {
        self.steps().is_some() || matches!(self, Self::Keys | Self::Rules | Self::Plugins | Self::Servers | Self::ClaudeMd | Self::Skills)
    }

    /// The most it takes, in UTF-16 units.
    fn most(self) -> Option<usize> {
        match self {
            Self::Name => Some(MAX_TRIGGER_NAME),
            Self::Command => Some(MAX_SCRIPT_COMMAND),
            Self::Model => Some(80),
            _ => None,
        }
    }

    /// The least and the most of a number, and how far an arrow moves it.
    pub fn steps(self) -> Option<[f64; 3]> {
        match self {
            Self::Minutes => Some([1.0, MAX_SCRIPT_MINUTES as f64, 1.0]),
            Self::MaxCost => Some([0.0, MAX_RUN_COST, 0.5]),
            Self::MaxMinutes => Some([0.0, MAX_RUN_MINUTES, 5.0]),
            _ => None,
        }
    }

    pub fn read(self, of: &TriggerInput) -> String {
        let script = |read: fn(&TriggerScript) -> String| of.script.as_ref().map(read).unwrap_or_default();
        let set = |number: f64| if number == 0.0 { String::new() } else { number.to_string() };
        match self {
            Self::Name => of.name.clone(),
            Self::Prompt => of.prompt.clone(),
            Self::Command => script(|script| script.script.command.clone()),
            Self::Minutes => script(|script| script.script.minutes.to_string()),
            Self::Keys => script(|script| script.script.keys.join("\n")),
            Self::Cron => of.cron.clone(),
            Self::Model => of.model.clone(),
            Self::MaxCost => set(of.max_cost),
            Self::MaxMinutes => set(of.max_minutes as f64),
            Self::Rules => of.allowed_tools.join("\n"),
            Self::Plugins => of.restrict.plugins.join("\n"),
            Self::Servers => of.restrict.mcp_servers.join("\n"),
            Self::ClaudeMd => of.restrict.claude_md.join("\n"),
            Self::Skills => of.restrict.skills.join("\n"),
        }
    }

    pub fn write(self, of: &mut TriggerInput, typed: &str) {
        let typed = self.most().map_or_else(|| typed.to_owned(), |most| js::head(typed, most));
        let lines = || typed.split('\n').map(js::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect::<Vec<_>>();
        match self {
            Self::Name => of.name = typed,
            Self::Prompt => of.prompt = typed,
            Self::Cron => of.cron = typed,
            Self::Model => js::trim(&typed).clone_into(&mut of.model),
            Self::MaxCost => of.max_cost = number(&typed).unwrap_or_default().max(0.0),
            Self::MaxMinutes => of.max_minutes = js::round(number(&typed).unwrap_or_default()).max(0.0) as u64,
            Self::Rules => of.allowed_tools = lines(),
            Self::Plugins => of.restrict.plugins = lines(),
            Self::Servers => of.restrict.mcp_servers = lines(),
            Self::ClaudeMd => of.restrict.claude_md = lines(),
            Self::Skills => of.restrict.skills = lines(),
            Self::Command | Self::Minutes | Self::Keys => {
                let Some(TriggerScript { script, .. }) = &mut of.script else { return };
                match self {
                    Self::Command => script.command = typed,
                    // a number field holds a number or nothing: nothing is the default, a number is brought within the bounds
                    Self::Minutes => script.minutes = number(&typed).map_or(DEFAULT_SCRIPT_MINUTES, |minutes| js::round(minutes).clamp(1.0, MAX_SCRIPT_MINUTES as f64) as u64),
                    _ => script.keys = lines(),
                }
            }
        }
    }

    /// What an arrow makes of the number typed.
    pub fn stepped(self, typed: &str, key: &Key) -> Option<String> {
        let [least, most, step] = self.steps()?;
        let from = number(typed).unwrap_or_default();
        let to = match key {
            Key::Up => from + step,
            Key::Down => from - step,
            _ => return None,
        };
        Some(to.clamp(least, most).to_string())
    }
}

fn number(typed: &str) -> Option<f64> {
    js::trim(typed).parse::<f64>().ok().filter(|number| number.is_finite())
}

/// A field from one frame to the next: what is typed, and the value of the draft it was last made to say.
#[derive(Clone, Default)]
pub struct Typing {
    pub edit: TextEdit,
    said: Option<String>,
}

impl Typing {
    /// Says the draft's value when it is not the one it said last: changed by something else than its typing.
    pub fn follow(&mut self, value: &str) {
        if self.said.as_deref() != Some(value) {
            self.said = Some(value.to_owned());
            if self.edit.text != value {
                self.edit.replace_text(value);
            }
        }
    }

    /// What was typed made this value of it.
    pub fn typed(&mut self, what: Text, value: &str) {
        if what.loose() {
            self.said = Some(value.to_owned());
        } else {
            self.said = None;
            self.follow(value);
        }
    }

    /// The field was left: a number says what is kept of it.
    pub fn left(&mut self) {
        self.said = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(what: Text, typed: &str) -> String {
        let mut input = TriggerInput { script: Some(TriggerScript::default()), ..TriggerInput::default() };
        what.write(&mut input, typed);
        what.read(&input)
    }

    #[test]
    fn what_is_typed_is_kept_as_the_page_keeps_it() {
        assert_eq!(after(Text::Name, " Ana "), " Ana ");
        assert_eq!(after(Text::Name, &"é".repeat(70)).chars().count(), 60);
        assert_eq!(after(Text::Model, " o4 "), "o4");
        assert_eq!(after(Text::Rules, "Bash(ls)\n\n Edit "), "Bash(ls)\nEdit");
        for (typed, kept) in [("", ""), ("0", ""), ("-3", ""), ("2.5", "2.5"), ("x", "")] {
            assert_eq!(after(Text::MaxCost, typed), kept, "{typed}");
        }
        for (typed, kept) in [("", "10"), ("0", "1"), ("9999", "1440"), ("30", "30")] {
            assert_eq!(after(Text::Minutes, typed), kept, "{typed}");
        }
        assert_eq!(Text::MaxCost.stepped("", &Key::Up).as_deref(), Some("0.5"));
        assert_eq!(Text::MaxMinutes.stepped("5", &Key::Down).as_deref(), Some("0"));
        assert_eq!(Text::Name.stepped("5", &Key::Down), None);
    }

    #[test]
    fn a_field_says_the_draft_but_never_over_what_is_being_typed() {
        let mut field = Typing::default();
        field.follow("a\nb");
        field.edit.replace_text("a\nb\n");
        // asked for again between the key and what it changes
        field.follow("a\nb");
        field.typed(Text::Rules, "a\nb");
        assert_eq!(field.edit.text, "a\nb\n", "the empty line just begun stays");
        field.follow("a");
        assert_eq!(field.edit.text, "a", "a shortcut turned off");
    }
}
