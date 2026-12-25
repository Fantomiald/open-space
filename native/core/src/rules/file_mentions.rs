//! "@path" in a message: a file or a folder of the session's folder, written the way Claude Code reads it
//! (shared/file-mentions.ts). The server lists the folder and ranks its paths here.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::js;
use super::search::fold;
use crate::protocol::PathEntry;

/// How many paths the server answers a query with.
pub const MAX_PATH_MATCHES: usize = 50;

/// Lowercase without accents; most paths are plain ASCII and skip the slow way.
fn folded(text: &str) -> String {
    if text.bytes().all(|b| (b' '..=b'~').contains(&b)) { text.to_ascii_lowercase() } else { fold(text).folded }
}

/// The folder a path is in, from the session's folder ("": the folder itself).
pub fn folder_of_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The paths that fit what follows the "@", accents and case aside, best first: the path typed in full, then the names in
/// the folder typed ("src/co": what is in src starting with "co"; without a "/", at the top of the session's folder),
/// then those names deeper or in a folder of that name anywhere, then the paths that hold the text. The shallowest first
/// in each.
pub fn rank_paths<'a>(entries: &'a [PathEntry], query: &str, limit: usize) -> Vec<&'a PathEntry> {
    let wanted = folded(js::trim(query));
    let (folder, start) = wanted.split_at(wanted.rfind('/').map_or(0, |at| at + 1));
    let below = format!("/{folder}");
    let mut tiers: [Vec<(&PathEntry, String)>; 4] = Default::default();
    for entry in entries {
        let key = folded(&entry.path);
        let parent = &key[..key.rfind('/').map_or(0, |at| at + 1)];
        let starts = key[parent.len()..].starts_with(start);
        let named = if entry.folder { format!("{key}/") } else { key.clone() };
        let tier = if named == wanted {
            0
        } else if starts && parent == folder {
            1
        } else if starts && (folder.is_empty() || parent.ends_with(&below)) {
            2
        } else if named.contains(&wanted) {
            3
        } else {
            continue;
        };
        tiers[tier].push((entry, key));
    }
    let mut ranked = Vec::new();
    for mut tier in tiers {
        if ranked.len() >= limit {
            break;
        }
        // as the page compares two strings, unit by unit
        tier.sort_by_cached_key(|(_, key)| (key.matches('/').count(), key.encode_utf16().collect::<Vec<_>>()));
        let room = limit - ranked.len();
        ranked.extend(tier.into_iter().take(room).map(|(entry, _)| entry));
    }
    ranked
}

/// A file or a folder written after an "@", its place in UTF-16 units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WrittenPath {
    pub start: usize,
    pub end: usize,
    pub folder: bool,
}

/// The files and folders written after an "@", as [`path_mention`] writes them: a folder ends with "/", a file's name has
/// its extension.
pub fn find_path_mentions(text: &str) -> Vec<WrittenPath> {
    static WRITTEN: LazyLock<Regex> = LazyLock::new(|| js::regex(&format!(r#"(?<=^|[{0}(])@(?:"([^"\n]+)"|([^{0}"@]+))"#, js::SPACES)));
    static FILE_NAME: LazyLock<Regex> = LazyLock::new(|| js::regex(r"(?:^|/)[^/]*\.[A-Za-z0-9]{1,8}$"));
    let (mut found, mut counted, mut units) = (Vec::new(), 0, 0);
    for written in WRITTEN.captures_iter(text).map_while(Result::ok) {
        let quoted = written.get(1);
        let path = quoted.map_or_else(|| written.get(2).map_or("", |path| path.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']'])), |path| path.as_str());
        let folder = path.len() > 1 && path.ends_with('/');
        if folder || FILE_NAME.is_match(path).unwrap_or(false) {
            let at = written.get(0).map_or(0, |all| all.start());
            units += js::len(&text[counted..at]);
            counted = at;
            found.push(WrittenPath { start: units, end: units + js::len(path) + if quoted.is_some() { 3 } else { 1 }, folder });
        }
    }
    found
}

/// What completing a path writes in the message: `caret`, where the caret goes in it; `whole`, what is typed once it is
/// all there.
#[derive(Debug, Clone, PartialEq)]
pub struct PathMention {
    pub insert: String,
    pub caret: usize,
    pub whole: String,
}

/// A folder ends with "/" and no space, to type on into it; a path with a space goes in quotes, as Claude Code writes it
/// (`@"my notes.txt"`), the caret before the closing quote for a folder.
pub fn path_mention(entry: &PathEntry) -> PathMention {
    let shown = if entry.folder { format!("{}/", entry.path) } else { entry.path.clone() };
    let spaced = shown.contains(js::is_space);
    let (insert, whole) = match (spaced, entry.folder) {
        (false, true) => (format!("@{shown}"), format!("@{shown}")),
        (false, false) => (format!("@{shown} "), format!("@{shown}")),
        (true, true) => (format!("@\"{shown}\""), format!("@\"{shown}")),
        (true, false) => (format!("@\"{shown}\" "), format!("@\"{shown}\"")),
    };
    // inside the quotes of a folder, to type on into it
    let caret = js::len(&insert) - usize::from(spaced && entry.folder);
    PathMention { insert, caret, whole }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn file(path: &str) -> PathEntry {
        PathEntry { path: path.into(), folder: false }
    }

    fn folder(path: &str) -> PathEntry {
        PathEntry { path: path.into(), folder: true }
    }

    fn entries() -> Vec<PathEntry> {
        let folders = ["src", "src/command", "src/components", "docs", "app", "app/src", "app/src/components"];
        let files = [
            "README.md",
            "src/compute.ts",
            "src/command/CommandField.tsx",
            "src/command/Composer.tsx",
            "src/components/Button.tsx",
            "app/src/components/Card.tsx",
            "docs/Été.md",
            "docs/my notes.txt",
        ];
        folders.into_iter().map(folder).chain(files.into_iter().map(file)).collect()
    }

    fn paths(query: &str, limit: usize) -> Vec<String> {
        rank_paths(&entries(), query, limit).into_iter().map(|entry| entry.path.clone()).collect()
    }

    fn written(entry: PathEntry) -> serde_json::Value {
        let mention = path_mention(&entry);
        json!({ "insert": mention.insert, "caret": mention.caret, "whole": mention.whole })
    }

    /// offers the names starting with what is typed first, the shallowest first, then the paths that hold it
    #[test]
    fn offers_the_names_starting_with_what_is_typed() {
        assert_eq!(
            paths("comp", MAX_PATH_MATCHES),
            ["src/components", "src/compute.ts", "app/src/components", "src/command/Composer.tsx", "src/components/Button.tsx", "app/src/components/Card.tsx"]
        );
        assert_eq!(paths("field", MAX_PATH_MATCHES), ["src/command/CommandField.tsx"]);
    }

    /// finds a name whatever its case and accents
    #[test]
    fn finds_a_name_whatever_its_case_and_accents() {
        assert_eq!(paths("ete", MAX_PATH_MATCHES), ["docs/Été.md"]);
        assert_eq!(paths("readme", MAX_PATH_MATCHES), ["README.md"]);
    }

    /// lists the folder itself then what is in it once its name is typed with a "/"
    #[test]
    fn lists_the_folder_then_what_is_in_it() {
        assert_eq!(paths("src/", 4), ["src", "src/command", "src/components", "src/compute.ts"]);
        assert_eq!(paths("src/comp", MAX_PATH_MATCHES), ["src/components", "src/compute.ts", "app/src/components", "src/components/Button.tsx", "app/src/components/Card.tsx"]);
    }

    /// starts with the folder’s own entries when nothing is typed yet, and stops at the limit
    #[test]
    fn starts_with_the_folder_own_entries() {
        assert_eq!(paths("", 5), ["app", "docs", "README.md", "src", "app/src"]);
        assert_eq!(rank_paths(&entries(), "zzz", MAX_PATH_MATCHES).len(), 0);
    }

    /// writes a mention Claude Code reads: a folder open to go on typing, a name with a space in quotes
    #[test]
    fn writes_a_mention() {
        assert_eq!(written(file("src/compute.ts")), json!({ "insert": "@src/compute.ts ", "caret": 16, "whole": "@src/compute.ts" }));
        assert_eq!(written(folder("src/command")), json!({ "insert": "@src/command/", "caret": 13, "whole": "@src/command/" }));
        assert_eq!(written(file("docs/my notes.txt")), json!({ "insert": "@\"docs/my notes.txt\" ", "caret": 21, "whole": "@\"docs/my notes.txt\"" }));
        // the caret stays inside the quotes, before the closing one, to type on into the folder
        assert_eq!(written(folder("my docs")), json!({ "insert": "@\"my docs/\"", "caret": 10, "whole": "@\"my docs/" }));
    }

    fn found(text: &str) -> Vec<(String, bool)> {
        find_path_mentions(text).into_iter().map(|one| (js::slice(text, one.start, one.end), one.folder)).collect()
    }

    /// finds files and folders, quoted or not, without the punctuation after them
    #[test]
    fn finds_files_and_folders_written() {
        let said = found("lis @src/app.ts, @README.md et (@docs/) puis @\"mes notes/le plan.md\".");
        let wanted = [("@src/app.ts", false), ("@README.md", false), ("@docs/", true), ("@\"mes notes/le plan.md\"", false)];
        assert_eq!(said, wanted.map(|(text, folder)| (text.to_owned(), folder)));
    }

    /// takes neither a name, a package nor an email for one
    #[test]
    fn takes_neither_a_name_nor_an_email() {
        assert!(found("@Ana @types/node lou@example.com @ @/ @...").is_empty());
    }

    /// tells the folder an entry is in, the root as ""
    #[test]
    fn tells_the_folder_of_an_entry() {
        assert_eq!(folder_of_path("src/command/Composer.tsx"), "src/command");
        assert_eq!(folder_of_path("README.md"), "");
    }
}
