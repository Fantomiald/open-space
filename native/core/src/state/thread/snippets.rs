//! The saved prompts offered where one writes (src/state/snippets.ts).

use crate::protocol::Snippet;
use crate::rules::js;
use crate::rules::search::matches_all;

const MAX_SHOWN: usize = 5;

/// Those with a name and a text (`usableSnippets`).
pub fn usable_snippets(snippets: &[Snippet]) -> Vec<&Snippet> {
    snippets.iter().filter(|snippet| !js::trim(&snippet.name).is_empty() && !js::trim(&snippet.text).is_empty()).collect()
}

/// The prompts offered for what is typed after "/": by their name; a terminal command ("!…") only at the very start,
/// where it runs, and in a field that runs one (`snippetsFor`).
pub fn snippets_for<'a>(snippets: &'a [Snippet], typed: &str, at_start: bool, shell: bool) -> Vec<&'a Snippet> {
    let word = typed.strip_prefix('/').unwrap_or(typed);
    let mut found = usable_snippets(snippets);
    found.retain(|snippet| (!snippet.text.starts_with('!') || (at_start && shell)) && (word.is_empty() || matches_all(&snippet.name, word)));
    found.truncate(MAX_SHOWN);
    found
}

/// The first line of a prompt, for the lists.
pub fn first_line(snippet: &Snippet) -> String {
    js::slice(snippet.text.split('\n').next().unwrap_or_default(), 0, 160)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(id: &str, name: &str, text: &str) -> Snippet {
        Snippet { id: id.into(), name: name.into(), text: text.into() }
    }

    fn offered(all: &[Snippet], typed: &str, at_start: bool, shell: bool) -> Vec<String> {
        snippets_for(all, typed, at_start, shell).into_iter().map(|each| each.id.clone()).collect()
    }

    /// offers the prompts by name, a command only where it can run
    #[test]
    fn offers_the_prompts_by_name_a_command_only_where_it_can_run() {
        let all = [saved("aaaa", "relecture", "Relis"), saved("bbbb", "tests", "!npm test"), saved("cccc", "", "x")];
        assert_eq!(offered(&all, "/", true, true), ["aaaa", "bbbb"]);
        assert_eq!(offered(&all, "/", false, true), ["aaaa"]);
        assert!(offered(&all, "/tes", true, false).is_empty());
        assert_eq!(offered(&all, "/rel", true, true), ["aaaa"]);
    }

    #[test]
    fn one_of_spaces_alone_is_not_offered_and_five_are_at_most() {
        let mut all = vec![saved("name", " ", "x"), saved("text", "x", " \n")];
        assert!(usable_snippets(&all).is_empty());
        all.extend((0..7).map(|at| saved(&format!("id{at}"), &format!("Prompt {at}"), "Look")));
        assert_eq!(usable_snippets(&all).len(), 7);
        assert_eq!(offered(&all, "/", true, true), ["id0", "id1", "id2", "id3", "id4"]);
        assert_eq!(offered(&all, "/6", true, true), ["id6"]);
    }
}
