//! The saved prompts offered where one writes (src/state/snippets.ts). Part "Main: saved prompts where one writes"
//! fills it.

use crate::protocol::Snippet;

/// Those with a name and a text (`usableSnippets`).
pub fn usable_snippets(snippets: &[Snippet]) -> Vec<&Snippet> {
    let _ = snippets;
    Vec::new()
}

/// The prompts offered for what is typed after "/": by their name; a terminal command ("!…") only at the very start,
/// where it runs, and in a field that runs one (`snippetsFor`).
pub fn snippets_for<'a>(snippets: &'a [Snippet], typed: &str, at_start: bool, shell: bool) -> Vec<&'a Snippet> {
    let _ = (snippets, typed, at_start, shell);
    Vec::new()
}
