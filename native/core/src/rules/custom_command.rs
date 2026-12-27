//! shared/custom-command.ts: the launch line of an added agent (`Preferences.agents`), split the way a shell would but
//! without running one: leading NAME=value words are environment, then the program and its arguments. Quotes group words,
//! nothing is expanded ($VAR, ~ and * stay as typed) and an unquoted shell operator refuses the line.

use std::collections::BTreeMap;

use super::js;
use crate::protocol::Secret;

/// What a launch line says.
#[derive(Debug, Clone, PartialEq)]
pub struct CustomCommand {
    /// what it sets before the program: keys, at times
    pub env: BTreeMap<String, Secret>,
    pub program: String,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomCommandError {
    Empty,
    Operator,
    Unclosed,
    NoProgram,
}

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

pub fn parse_custom_command(line: &str) -> Result<CustomCommand, CustomCommandError> {
    let line = js::trim(line);
    if line.is_empty() {
        return Err(CustomCommandError::Empty);
    }
    let mut env = BTreeMap::new();
    let mut words = words(line)?.into_iter().peekable();
    while let Some(word) = words.next_if(|word| assignment(word).is_some()) {
        if let Some((name, value)) = assignment(&word) {
            env.insert(name.to_owned(), Secret::from(value.to_owned()));
        }
    }
    let program = words.next().filter(|program| !program.is_empty()).ok_or(CustomCommandError::NoProgram)?;
    Ok(CustomCommand { env, program, args: words.collect() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(line: &str) -> CustomCommand {
        parse_custom_command(line).unwrap_or_else(|error| panic!("{line}: {error:?}"))
    }

    fn env(command: &CustomCommand) -> Vec<(&str, &str)> {
        command.env.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect()
    }

    /// splits a program and its arguments
    #[test]
    fn splits_a_program_and_its_arguments() {
        assert_eq!((ok("goose acp").program.as_str(), ok("goose acp").args, ok("goose acp").env.len()), ("goose", vec!["acp".to_owned()], 0));
        assert_eq!(ok("  copilot   --acp --stdio ").args, ["--acp", "--stdio"]);
    }

    /// takes leading NAME=value words as environment
    #[test]
    fn takes_leading_assignments_as_environment() {
        let read = ok(r#"MODEL_PROVIDER=ollama OPENAI_BASE_URL="http://localhost:11434/v1" npx @acme/acp-agent --flag"#);
        assert_eq!(env(&read), [("MODEL_PROVIDER", "ollama"), ("OPENAI_BASE_URL", "http://localhost:11434/v1")]);
        assert_eq!((read.program.as_str(), read.args.as_slice()), ("npx", &["@acme/acp-agent".to_owned(), "--flag".to_owned()][..]));
        assert_eq!(ok("agent mode=fast").args, ["mode=fast"]);
        assert!(!format!("{:?}", ok("KEY=sesame agent")).contains("sesame"), "a value may be a key");
    }

    /// honours quotes and keeps spaces inside them
    #[test]
    fn honours_quotes() {
        assert_eq!(ok(r#"agent --root "/work/my app" --name 'it''s' --empty """#).args, ["--root", "/work/my app", "--name", "its", "--empty", ""]);
        assert_eq!(ok(r#"agent a\ b "say \"hi\"""#).args, ["a b", "say \"hi\""]);
        let windows = ok(r"'C:\Program Files\acme\agent.exe' acp");
        assert_eq!((windows.program.as_str(), windows.args.as_slice()), (r"C:\Program Files\acme\agent.exe", &["acp".to_owned()][..]));
    }

    /// expands nothing
    #[test]
    fn expands_nothing() {
        assert_eq!(ok("agent $HOME ~/x *.ts $KEY").args, ["$HOME", "~/x", "*.ts", "$KEY"]);
    }

    /// refuses a line that is empty, unclosed or has no program
    #[test]
    fn refuses_a_line_without_a_program() {
        assert_eq!(parse_custom_command("  "), Err(CustomCommandError::Empty));
        assert_eq!(parse_custom_command("agent \"oops"), Err(CustomCommandError::Unclosed));
        assert_eq!(parse_custom_command("KEY=value"), Err(CustomCommandError::NoProgram));
    }

    /// refuses unquoted shell operators and accepts them inside quotes
    #[test]
    fn refuses_unquoted_operators() {
        for line in ["a | b", "a && b", "a; b", "a > out", "a < in", "a $(b)", "a `b`", "(a)", "a\nb"] {
            assert_eq!(parse_custom_command(line), Err(CustomCommandError::Operator), "{line:?}");
        }
        assert_eq!(ok(r#"agent "a | b" 'c; d'"#).args, ["a | b", "c; d"]);
    }
}
