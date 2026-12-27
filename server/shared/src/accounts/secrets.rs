//! shared/secrets.ts: the keys the user hands a session through Snowkite (a token, an API key) without the agent ever
//! reading them: the agent only knows their names and uses them through the `os-secret` command.

use super::js;
use crate::types::{PasteScope, Secret, SecretEntry};

/// How long a key given to one session only is kept in memory (it also goes when the session is switched off or Snowkite
/// stops).
pub const SECRET_TTL_MS: f64 = 12.0 * 60.0 * 60.0 * 1000.0;
pub const MAX_SECRET_LENGTH: usize = 20_000;
pub const MAX_SECRETS: usize = 50;

/// A name usable as an environment variable: what the agent and `.env` files call the key. `^[A-Za-z_][A-Za-z0-9_]{0,99}$`
pub fn is_secret_name(name: &str) -> bool {
    name.len() <= 100 && name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_') && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// Where a pasted key is kept: for this session only (in memory), for its project (the main checkout of its git repository)
/// or for every session. The last two live in the vault, when there is one.
pub const PASTE_SCOPES: [PasteScope; 3] = [PasteScope::Session, PasteScope::Project, PasteScope::All];

pub fn is_paste_scope(value: &str) -> bool {
    !matches!(PasteScope::from(value), PasteScope::Other(_))
}

/// What ends a line for JavaScript.
const LINE_ENDS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

/// A value pasted whole: several lines that are not all `NAME=value` (a .p8 or .pem key) stay one value. Lines read as a
/// `.env` block only when every one of them is a `NAME=value` line.
pub fn is_multiline(text: &str) -> bool {
    js::trim(text).split('\n').skip(1).any(|line| line.starts_with(|first| !LINE_ENDS.contains(&first)))
}

/// A `NAME=value` line, `export NAME=value` too; quotes around the value are taken off.
fn env_line(line: &str) -> Option<SecretEntry> {
    let (left, value) = line.split_once('=')?;
    let left = left.trim_end_matches(js::is_space);
    let exported = left.strip_prefix("export").filter(|rest| rest.starts_with(js::is_space));
    let name = exported.map_or(left, |rest| rest.trim_start_matches(js::is_space));
    let value = value.trim_start_matches(js::is_space);
    if !is_secret_name(name) || value.contains(LINE_ENDS) {
        return None;
    }
    let quoted = ['"', '\''].into_iter().find_map(|quote| value.strip_prefix(quote)?.strip_suffix(quote));
    Some(SecretEntry { name: name.to_owned(), value: Secret::from(quoted.unwrap_or(value).to_owned()), scope: None })
}

/// `NAME=value` lines pasted at once (a block copied from a `.env`): the entries they hold, or none when the text is not
/// such a block (a lone value). Comments and blanks are skipped.
pub fn parse_env_block(text: &str) -> Option<Vec<SecretEntry>> {
    let lines = text.split('\n').map(js::trim).filter(|line| !line.is_empty() && !line.starts_with('#'));
    let entries: Vec<SecretEntry> = lines.map(env_line).collect::<Option<_>>()?;
    (!entries.is_empty()).then_some(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str) -> Option<Vec<(String, String)>> {
        parse_env_block(text).map(|entries| entries.iter().map(|entry| (entry.name.clone(), entry.value.expose().to_owned())).collect())
    }

    #[test]
    fn reads_a_block_of_name_value_lines() {
        let read = block("# keys\r\nexport A_1 = \"x y\"\n\n  B='z'\nC=\"half\nD=");
        let expected = [("A_1", "x y"), ("B", "z"), ("C", "\"half"), ("D", "")].map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(read, Some(expected.to_vec()));
        for refused in ["sk-lone-value", "A=1\nnot one", "1A=2", "# only a comment", "", &format!("{}=1", "A".repeat(101))] {
            assert_eq!(block(refused), None, "{refused}");
        }
        assert!(!format!("{:?}", parse_env_block("A=hidden")).contains("hidden"));
    }

    #[test]
    fn tells_a_value_of_several_lines() {
        assert!(is_multiline("-----BEGIN\r\nabc"));
        assert!(!is_multiline("one line\n"));
        assert!(!is_multiline("  one  "));
    }

    #[test]
    fn takes_an_environment_name() {
        assert!(is_secret_name("_A1") && !is_secret_name("1A") && !is_secret_name("a-b") && !is_secret_name(""));
        assert!(is_paste_scope("project") && !is_paste_scope("account"));
    }
}
