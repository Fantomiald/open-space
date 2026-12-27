//! Whether a call of an agent names one of Snowkite's key files.

use std::path::Path;

use agent_client_protocol_schema::v1::ToolCallUpdateFields;
use serde_json::Value;
use shared::lists::js;

use crate::agents::acp::calls::call_paths;
use crate::base::config::resolve;
use crate::files::guard::hidden::is_hidden_path;

/// what a call's input writes into a file rather than names: never read as a path
const WRITTEN_KEYS: [&str; 10] = ["content", "newText", "oldText", "newString", "oldString", "new_string", "old_string", "diff", "patch", "edits"];

/// what separates the words of a title or an input that may name a file
fn parts_words(c: char) -> bool {
    js::is_space(c) || "'\"`<>|;&()=,{}[]".contains(c)
}

/// The texts of a call's raw input that may name a file, whatever its nesting (codex's `arguments.code`, agy's
/// `CommandLine`).
fn input_texts<'a>(value: &'a Value, texts: &mut Vec<&'a str>) {
    match value {
        Value::String(said) => texts.push(said),
        Value::Array(values) => values.iter().for_each(|each| input_texts(each, texts)),
        Value::Object(fields) => fields.iter().filter(|(name, _)| !WRITTEN_KEYS.contains(&name.as_str())).for_each(|(_, each)| input_texts(each, texts)),
        _ => {}
    }
}

/// A text with its home folder written out: `~`, `$HOME` and `${HOME}`, and without a `file://` prefix.
fn home_expanded(said: &str, home: &str) -> String {
    let braced = said.replace("${HOME}", home);
    let mut variable = String::with_capacity(braced.len());
    for (at, part) in braced.split("$HOME").enumerate() {
        if at > 0 {
            // `$HOMER` is another variable
            variable.push_str(if part.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') { "$HOME" } else { home });
        }
        variable.push_str(part);
    }
    let mut out = String::with_capacity(variable.len());
    let mut before = None;
    let mut chars = variable.chars().peekable();
    while let Some(c) = chars.next() {
        let starts = before.is_none_or(|c: char| js::is_space(c) || "'\"=:(`".contains(c));
        let ends = chars.peek().is_none_or(|&c| js::is_space(c) || "/\\'\"`;|&)".contains(c));
        if c == '~' && starts && ends {
            out.push_str(home);
        } else {
            out.push(c);
        }
        before = Some(c);
    }
    out.replace("file://", "")
}

/// Whether a call names one of Snowkite's key files (LaunchOptions::hidden, a folder's path standing for all it holds): by
/// its paths, or by a word of its title or its input that resolves to one from the folder, `~` and `$HOME` written out,
/// case aside. A heuristic: a file reached without being named (a glob, a variable, a script) is not seen, see
/// docs/ARCHITECTURE.md.
pub fn touches_key_file(call: &ToolCallUpdateFields, key_files: &[String], cwd: &Path, home: &Path) -> bool {
    if key_files.is_empty() {
        return false;
    }
    let home = home.to_string_lossy();
    let mut texts: Vec<&str> = [&call.title, &call.name].into_iter().flatten().map(String::as_str).collect();
    if let Some(input) = &call.raw_input {
        input_texts(input, &mut texts);
    }
    let words = texts.iter().flat_map(|said| home_expanded(said, &home).split(parts_words).filter(|word| !word.is_empty()).map(str::to_owned).collect::<Vec<_>>());
    let paths = call_paths(call).into_iter().map(|file| home_expanded(&file, &home));
    paths.chain(words).any(|word| is_hidden_path(&resolve(&cwd.join(word).to_string_lossy()), key_files))
}
