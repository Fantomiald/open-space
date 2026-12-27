//! The code blocks of a conversation that are commands for a shell: they can be run in the session's terminal
//! (`src/lib/shell-code.ts`).

use std::sync::LazyLock;

use fancy_regex::Regex;

/// How a shell writes its commands (`shared/terminal.ts`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Family {
    Posix,
    PowerShell,
    Cmd,
}

/// Whether a code block's language (what follows its ```) is a shell's.
pub fn is_shell_language(language: &str) -> bool {
    const SHELLS: [&str; 12] = ["bash", "sh", "shell", "zsh", "fish", "console", "terminal", "powershell", "ps1", "pwsh", "cmd", "bat"];
    SHELLS.contains(&language.trim().to_lowercase().as_str())
}

fn prompted(line: &str) -> Option<&str> {
    line.strip_prefix("$ ").or_else(|| line.strip_prefix("> "))
}

/// What a shell block gives the terminal: its text without control characters, which could leave the bracketed paste,
/// nor the line break at its end (pasted, it would run the command). A `console` block shows a session: only the
/// commands after a prompt are kept, without it; one without any prompt is all command.
pub fn command_of(code: &str, language: &str) -> String {
    let typed: String = code.chars().filter(|&c| c == '\t' || c == '\n' || !c.is_control()).collect();
    let text = typed.trim_end();
    if !language.trim().eq_ignore_ascii_case("console") || !text.split('\n').any(|line| prompted(line).is_some()) {
        return text.into();
    }
    text.split('\n').filter_map(prompted).collect::<Vec<_>>().join("\n")
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a fixed pattern")
}

fn is(pattern: &Regex, text: &str) -> bool {
    pattern.is_match(text).unwrap_or(false)
}

impl Family {
    fn separator(self) -> &'static str {
        match self {
            Self::Posix | Self::PowerShell => "; ",
            Self::Cmd => " & ",
        }
    }

    fn continuation(self) -> char {
        match self {
            Self::Posix => '\\',
            Self::PowerShell => '`',
            Self::Cmd => '^',
        }
    }

    /// Whether the command of this line is not over: no separator may follow it.
    fn goes_on(self, line: &str, in_case: bool) -> bool {
        // the keywords that open a body, an opened group, an operator waiting for its right side, a line already
        // ending its command
        static POSIX: LazyLock<Regex> =
            LazyLock::new(|| pattern(r"^(?:then|do|else)$|;\s*(?:then|do|else)$|^(?:if|elif|while|until|for|select)\b.*\s(?:then|do)$|^(?:case|for|select)\b.*\sin$|[{(|&;]$"));
        // a case pattern on its own line: `a)`, `(a | b)`, `*)`; not a command that ends with a `)`
        static CASE_PATTERN: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\(?\s*[^\s()]+(?:\s*\|\s*[^\s()]+)*\)$"));
        static POWERSHELL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)(?:[|{(,=;]|-and|-or)$"));
        match self {
            Self::Posix => is(&POSIX, line) || (in_case && is(&CASE_PATTERN, line)),
            Self::PowerShell => is(&POWERSHELL, line),
            Self::Cmd => line.ends_with(['(', '&', '|']),
        }
    }

    /// Whether no separator may come before this line.
    fn leads_on(self, next: &str) -> bool {
        static POWERSHELL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(?:\||(?:else|elseif|catch|finally)\b)"));
        static CMD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(?:\)|else\b)"));
        match self {
            Self::Posix => next.starts_with(";;"),
            Self::PowerShell => is(&POWERSHELL, next),
            Self::Cmd => is(&CMD, next),
        }
    }

    /// Whether the block cannot be put on one line at all.
    fn verbatim(self, text: &str) -> bool {
        // a here-document and a here-string read the lines that follow as they are, and a block comment ends on its own
        static POSIX: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?:^|[^<])<<-?\s*['"]?[A-Za-z_]"#));
        static POWERSHELL: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?m)@["']\s*$|<#"#));
        match self {
            Self::Posix => is(&POSIX, text),
            Self::PowerShell => is(&POWERSHELL, text),
            Self::Cmd => false,
        }
    }

    fn is_comment(self, line: &str) -> bool {
        static CMD: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(?:rem(?:\s|$)|::)"));
        match self {
            Self::Posix | Self::PowerShell => line.starts_with('#'),
            Self::Cmd => is(&CMD, line),
        }
    }

    /// Whether a line ends with a quote still open, or carries a comment after its command: joined, they would change
    /// meaning.
    fn unsafe_to_join(self, line: &str) -> bool {
        static REM: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^&\s*rem(?:\s|$)"));
        let mut quote = None;
        let mut before = ' ';
        let mut skipped = false;
        for (at, c) in line.char_indices() {
            if skipped {
                skipped = false;
            } else if let Some(open) = quote {
                if c == open {
                    quote = None;
                } else {
                    skipped = c == self.continuation() && open == '"';
                }
            } else if c == self.continuation() {
                skipped = true;
            } else if c == '"' || (c == '\'' && self != Self::Cmd) {
                quote = Some(c);
            } else if match self {
                Self::Cmd => is(&REM, &line[at..]),
                _ => c == '#' && before.is_whitespace(),
            } {
                return true;
            }
            before = c;
        }
        quote.is_some()
    }
}

/// Several lines as one command line, for a shell that would run each pasted line at once: commands are separated as
/// their shell separates them, but a line whose command goes on joins the next with a space; blank lines and lines
/// that are only a comment are dropped. What cannot be one line is given as it is, only without its last line break.
pub fn one_line(text: &str, family: Family) -> String {
    let lines: Vec<&str> = text.split('\n').map(str::trim).filter(|line| !line.is_empty() && !family.is_comment(line)).collect();
    if family.verbatim(text) || lines.iter().any(|line| family.unsafe_to_join(line)) {
        return text.trim_end().into();
    }
    static CASE: LazyLock<Regex> = LazyLock::new(|| pattern(r"^case\b.*\sin$"));
    static ESAC: LazyLock<Regex> = LazyLock::new(|| pattern(r"^esac\b"));
    let mut joined = String::new();
    let mut cases = 0_u32;
    for (at, line) in lines.iter().enumerate() {
        let continued = line.strip_suffix(family.continuation());
        joined.push_str(continued.map_or(line, str::trim_end));
        if family == Family::Posix {
            cases += u32::from(is(&CASE, line));
            if is(&ESAC, line) {
                cases = cases.saturating_sub(1);
            }
        }
        let Some(next) = lines.get(at + 1) else { break };
        let goes_on = continued.is_some() || family.goes_on(line, cases > 0) || family.leads_on(next);
        joined.push_str(if goes_on { " " } else { family.separator() });
    }
    joined
}
