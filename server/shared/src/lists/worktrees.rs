//! The names of the branches and folders Snowkite makes worktrees under (shared/worktrees.ts).

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization;

use super::js;
use super::tags::unaccented;

/// Where Snowkite and Claude Code (claude --worktree) keep worktrees, from the root of the repository.
pub const WORKTREES_FOLDER: &str = ".claude/worktrees";
pub const BRANCH_PREFIX: &str = "os/";
const MAX_SLUG: usize = 24;
const SLUG_WORDS: usize = 3;

/// Words that say nothing of the work: articles, little words and the verbs a request starts with ("Ajoute Apple Pay au
/// checkout" is about "apple pay checkout"), in French and English.
const STOP_WORDS: &str = "le la les l un une des de du d au aux a et ou en dans sur sous pour par avec sans \
    ce cet cette ces mon ma mes ton ta tes son sa ses notre nos votre vos leur leurs \
    je tu il elle on nous vous ils elles me te se moi toi y qui que quoi est sont qu \
    stp svp merci peux pourrais faut veux voudrais aide aider \
    ajoute ajouter ajouterais fais faire corrige corriger mets mettre cree creer regarde regarder change changer \
    modifie modifier refais refaire ecris ecrire implemente implementer enleve enlever retire retirer supprime supprimer \
    the an and or of to in on for with without at by from into this that these those my our your its \
    i you we it is are be please can could would should let s us some new \
    add fix make create look update write implement remove delete build do help \
    fonction function fichier file";

/// Lower case ASCII words: accents taken off, everything else a separator.
pub fn ascii_words(text: &str) -> Vec<String> {
    let plain = unaccented(&text.nfd().collect::<String>());
    plain.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

/// A first name as it goes into a branch: accents off, lower case, words joined by "-"; "agent" when nothing is left.
pub fn person_slug(name: &str) -> String {
    let joined = ascii_words(name).join("-");
    // ASCII alone: a byte is a character
    let slug = joined[..joined.len().min(MAX_SLUG)].trim_end_matches('-');
    if slug.is_empty() { "agent".to_owned() } else { slug.to_owned() }
}

/// A path or a file name counts as its name alone: "src/checkout.js" is about "checkout".
fn named(token: &str) -> Cow<'_, str> {
    if !token.contains(['\\', '/', '.']) {
        return Cow::Borrowed(token);
    }
    let last = token.split(['\\', '/']).rfind(|part| !part.is_empty()).unwrap_or_default();
    Cow::Borrowed(last.split('.').find(|part| !part.is_empty()).unwrap_or_default())
}

/// What the work is about, in a few words: the first three useful words of `about` (the tag, else the first message),
/// 24 characters at most, cut between words. "" when nothing useful is left.
pub fn work_slug(about: &str) -> String {
    let text = about.split(js::is_space).map(named).collect::<Vec<_>>().join(" ");
    let stop = |word: &String| STOP_WORDS.split_ascii_whitespace().any(|each| each == word);
    let mut slug = String::new();
    for word in ascii_words(&text).into_iter().filter(|word| !stop(word)).take(SLUG_WORDS) {
        let next = if slug.is_empty() { word.clone() } else { format!("{slug}-{word}") };
        if next.len() > MAX_SLUG {
            return if slug.is_empty() { word[..MAX_SLUG].to_owned() } else { slug };
        }
        slug = next;
    }
    slug
}

/// The branch and the folder of a session.
#[derive(Debug, Clone, PartialEq)]
pub struct WorktreeNames {
    pub branch: String,
    pub folder: String,
}

/// `suffix` 2, 3… when the first ones are taken; `prefix`: what the branch starts with.
pub fn worktree_names(name: &str, about: &str, suffix: u32, prefix: &str) -> WorktreeNames {
    let mut stem = work_slug(about);
    if stem.is_empty() {
        stem = person_slug(name);
    }
    if suffix > 1 {
        stem = format!("{stem}-{suffix}");
    }
    WorktreeNames { branch: format!("{prefix}{stem}"), folder: format!("os-{stem}") }
}

/// True when `folder` is `root` or inside it (both real paths).
pub fn is_inside(folder: &str, root: &str) -> bool {
    let normalize = |value: &str| {
        let windows = value.starts_with(r"\\") || matches!(value.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
        if windows { value.replace('\\', "/").to_lowercase() } else { value.to_owned() }
    };
    let (child, parent) = (normalize(folder), normalize(root));
    let slash = if parent.ends_with('/') { "" } else { "/" };
    child == parent || child.starts_with(&format!("{parent}{slash}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the work slug keeps the first three useful words, in ASCII
    #[test]
    fn the_work_slug_keeps_three_useful_words() {
        assert_eq!(work_slug("Ajoute Apple Pay au checkout, avec le bouton natif sur iOS"), "apple-pay-checkout");
        assert_eq!(work_slug("Corrige la création des reçus"), "creation-recus");
        assert_eq!(work_slug("Please fix the dark mode toggle"), "dark-mode-toggle");
        assert_eq!(work_slug("   "), "");
        assert_eq!(work_slug("le la les"), "");
        assert_eq!(work_slug("Ajoute dans src/checkout.js une fonction applyDiscount(total, percent)"), "checkout-applydiscount");
        assert_eq!(work_slug("Corrige le bouton sur iOS."), "bouton-ios");
    }

    /// the work slug stays within 24 characters, cut between words
    #[test]
    fn the_work_slug_stays_short() {
        assert_eq!(work_slug("internationalisation authentification paiement"), "internationalisation");
        assert_eq!(work_slug("anticonstitutionnellement et plus"), "anticonstitutionnellemen");
        assert!(work_slug("apple pay checkout encore plus de mots").len() <= 24);
    }

    /// a first name goes into the branch without accents
    #[test]
    fn a_first_name_goes_without_accents() {
        assert_eq!(person_slug("Zoé"), "zoe");
        assert_eq!(person_slug("Jean Marc"), "jean-marc");
        assert_eq!(person_slug("***"), "agent");
    }

    /// the branch and the folder share one stem, with a suffix when taken
    #[test]
    fn the_branch_and_the_folder_share_one_stem() {
        let names = |branch: &str, folder: &str| WorktreeNames { branch: branch.into(), folder: folder.into() };
        assert_eq!(worktree_names("Lina", "apple pay", 1, BRANCH_PREFIX), names("os/apple-pay", "os-apple-pay"));
        assert_eq!(worktree_names("Lina", "", 1, BRANCH_PREFIX), names("os/lina", "os-lina"));
        assert_eq!(worktree_names("Lina", "apple pay", 2, BRANCH_PREFIX), names("os/apple-pay-2", "os-apple-pay-2"));
        assert_eq!(worktree_names("Lina", "apple pay", 1, "feat/"), names("feat/apple-pay", "os-apple-pay"));
        assert_eq!(worktree_names("Lina", "apple pay", 1, ""), names("apple-pay", "os-apple-pay"));
    }

    /// a folder is inside a root, not beside it
    #[test]
    fn a_folder_is_inside_a_root() {
        assert!(is_inside("/a/garden", "/a/garden"));
        assert!(is_inside("/a/garden/mobile", "/a/garden"));
        assert!(!is_inside("/a/garden-web", "/a/garden"));
        assert!(is_inside("C:\\Code\\Garden\\mobile", "c:/code/garden"));
        assert!(!is_inside("C:\\Code\\Garden-web", "C:\\Code\\Garden"));
        assert!(!is_inside("D:\\Code\\Garden", "C:\\Code\\Garden"));
    }
}
