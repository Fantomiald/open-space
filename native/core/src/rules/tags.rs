//! The tags of a session: a few short labels the user puts on it to recognize it at a glance (shared/tags.ts).

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use super::js;
use crate::protocol::SavedTag;

/// The tags a user put or took off by hand (`Manual` of a session).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct TagsByHand {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<String>>,
}

/// How long a tag may be, and how many a session may have.
pub const MAX_TAG: usize = 24;
pub const MAX_TAGS: usize = 5;
/// The tags a name tag of the room shows before "+N".
const ROOM_TAGS: usize = 2;
const MAX_TAGS_BY_HAND: usize = 50;
pub const MAX_SAVED_TAGS: usize = 30;
pub const MAX_TAG_HINT: usize = 140;

fn same_tag(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Lowercase without accents.
pub(crate) fn unaccented(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

/// A tag as compared with another one: trimmed, without case nor accents ("Pérso" and "perso" are one tag).
pub fn fold_tag(tag: &str) -> String {
    unaccented(js::trim(tag))
}

pub fn has_tag(tags: &[String], tag: &str) -> bool {
    let wanted = fold_tag(tag);
    tags.iter().any(|each| fold_tag(each) == wanted)
}

fn last(mut tags: Vec<String>) -> Option<Vec<String>> {
    tags.drain(..tags.len().saturating_sub(MAX_TAGS_BY_HAND));
    (!tags.is_empty()).then_some(tags)
}

/// What is done by hand once the tags went from `before` to `after`: a tag put or taken off by hand is remembered.
pub fn tags_by_hand(held: Option<&TagsByHand>, before: &[String], after: &[String]) -> TagsByHand {
    let held_added = held.and_then(|held| held.added.as_deref()).unwrap_or_default();
    let held_removed = held.and_then(|held| held.removed.as_deref()).unwrap_or_default();
    let added =
        held_added.iter().filter(|tag| has_tag(after, tag)).chain(after.iter().filter(|tag| !has_tag(before, tag) && !has_tag(held_added, tag) && !has_tag(held_removed, tag)));
    let removed = held_removed.iter().filter(|tag| !has_tag(after, tag)).chain(before.iter().filter(|tag| !has_tag(after, tag) && !has_tag(held_removed, tag)));
    TagsByHand { added: last(added.cloned().collect()), removed: last(removed.cloned().collect()) }
}

pub fn parse_tags_by_hand(raw: &Value) -> TagsByHand {
    let list = |key: &str| last(strings(&raw[key]).map(js::trim).filter(|tag| !tag.is_empty()).map(|tag| js::head(tag, MAX_TAG)).collect());
    TagsByHand { added: list("added"), removed: list("removed") }
}

/// The texts of a list; anything else holds none.
pub(crate) fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// `tags` tidied: trimmed, cut to MAX_TAG, the empty ones and the doubles (whatever their case) left out, MAX_TAGS at most.
fn tidy<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        if kept.len() == MAX_TAGS {
            break;
        }
        let tag = js::head(js::trim(tag), MAX_TAG);
        if !tag.is_empty() && !kept.iter().any(|other| same_tag(other, &tag)) {
            kept.push(tag);
        }
    }
    kept
}

/// The tags written in a field or after /tag, separated by commas ("Pro, PDF").
pub fn parse_tags(text: &str) -> Vec<String> {
    tidy(text.split(','))
}

/// `current` with the tags written in `text` added after it.
pub fn with_tags(current: &[String], text: &str) -> Vec<String> {
    tidy(current.iter().map(String::as_str).chain(text.split(',')))
}

/// `current` without `tag`, whatever its case.
pub fn without_tag(current: &[String], tag: &str) -> Vec<String> {
    current.iter().filter(|each| !same_tag(each, tag)).cloned().collect()
}

/// The tags of untrusted JSON (a stored session, a message of the page): its `tags`, or the single `tag` of older versions.
pub fn stored_tags(raw: &Value) -> Vec<String> {
    if raw["tags"].is_array() { tidy(strings(&raw["tags"])) } else { tidy(raw["tag"].as_str()) }
}

/// What a name tag of the room shows of the tags: the first ones, and how many are left out.
pub fn room_tags(tags: &[String]) -> (&[String], usize) {
    (&tags[..tags.len().min(ROOM_TAGS)], tags.len().saturating_sub(ROOM_TAGS))
}

/// The colours a saved tag may be given.
pub const TAG_HUES: u64 = 12;

fn saved_tags<'a>(entries: impl Iterator<Item = (&'a str, &'a str, Option<u8>)>) -> Vec<SavedTag> {
    let mut kept: Vec<SavedTag> = Vec::new();
    for (name, hint, hue) in entries {
        if kept.len() == MAX_SAVED_TAGS {
            break;
        }
        let name = js::head(js::trim(name), MAX_TAG);
        if !name.is_empty() && !kept.iter().any(|other| same_tag(&other.name, &name)) {
            kept.push(SavedTag { name, hint: js::head(js::trim(hint), MAX_TAG_HINT), hue });
        }
    }
    kept
}

pub fn parse_saved_tags(raw: &Value) -> Option<Vec<SavedTag>> {
    let entries = raw.as_array()?.iter();
    let hue = |entry: &Value| entry["hue"].as_u64().filter(|hue| *hue < TAG_HUES).and_then(|hue| u8::try_from(hue).ok());
    Some(saved_tags(entries.map(|entry| (entry["name"].as_str().unwrap_or_default(), entry["hint"].as_str().unwrap_or_default(), hue(entry)))))
}

pub fn renamed_tags_by_hand(held: &TagsByHand, from: &str, to: &str) -> Option<TagsByHand> {
    let added = renamed_tags(held.added.as_deref().unwrap_or_default(), from, to);
    let removed = renamed_tags(held.removed.as_deref().unwrap_or_default(), from, to);
    if added.is_none() && removed.is_none() {
        return None;
    }
    Some(TagsByHand { added: added.or_else(|| held.added.clone()), removed: removed.or_else(|| held.removed.clone()) })
}

pub fn is_saved_tag(saved: &[SavedTag], tag: &str) -> bool {
    let wanted = fold_tag(tag);
    saved.iter().any(|each| fold_tag(&each.name) == wanted)
}

/// The tags in use that are not saved ones, the most used first, each under the first spelling met.
pub fn usual_tags<'a>(tag_lists: impl IntoIterator<Item = &'a [String]>, saved: &[SavedTag]) -> Vec<(String, usize)> {
    let mut counts: Vec<(String, String, usize)> = Vec::new();
    for tag in tag_lists.into_iter().flatten() {
        if is_saved_tag(saved, tag) {
            continue;
        }
        let folded = fold_tag(tag);
        match counts.iter_mut().find(|(known, ..)| *known == folded) {
            Some((.., count)) => *count += 1,
            None => counts.push((folded, tag.clone(), 1)),
        }
    }
    counts.sort_by_key(|(.., count)| std::cmp::Reverse(*count));
    counts.into_iter().map(|(_, name, count)| (name, count)).collect()
}

/// `tags` with `from` renamed to `to`; `None` when `from` is not among them.
pub fn renamed_tags(tags: &[String], from: &str, to: &str) -> Option<Vec<String>> {
    let wanted = fold_tag(from);
    if !tags.iter().any(|tag| fold_tag(tag) == wanted) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let renamed = tags.iter().map(|tag| if fold_tag(tag) == wanted { to } else { tag });
    Some(tidy(renamed.filter(|tag| seen.insert(fold_tag(tag)))))
}

pub fn renamed_saved_tags(saved: &[SavedTag], from: &str, to: &str) -> Vec<SavedTag> {
    let wanted = fold_tag(from);
    saved_tags(saved.iter().map(|tag| (if fold_tag(&tag.name) == wanted { to } else { &tag.name }, tag.hint.as_str(), tag.hue)))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|each| (*each).to_owned()).collect()
    }

    fn saved(name: &str, hint: &str) -> SavedTag {
        SavedTag { name: name.into(), hint: hint.into(), hue: None }
    }

    /// is kept when it is one of the twelve, dropped otherwise
    #[test]
    fn keeps_a_colour_of_the_twelve() {
        let found = parse_saved_tags(&json!([{ "name": "a", "hue": 11 }, { "name": "b", "hue": 12 }, { "name": "c", "hue": "3" }, { "name": "d", "hue": 1.5 }]));
        assert_eq!(found, Some(vec![SavedTag { hue: Some(11), ..saved("a", "") }, saved("b", ""), saved("c", ""), saved("d", "")]));
    }

    /// follows a tag that is renamed
    #[test]
    fn a_colour_follows_a_rename() {
        let chosen = SavedTag { hue: Some(0), ..saved("shop", "") };
        assert_eq!(renamed_saved_tags(&[chosen], "shop", "store"), [SavedTag { hue: Some(0), ..saved("store", "") }]);
    }

    /// reads several tags separated by commas, trimmed, without doubles whatever their case
    #[test]
    fn reads_several_tags() {
        assert_eq!(parse_tags(" Pro , PDF,,pro, Facturation "), words(&["Pro", "PDF", "Facturation"]));
        assert_eq!(parse_tags("   "), words(&[]));
    }

    /// keeps tags short and few
    #[test]
    fn keeps_tags_short_and_few() {
        assert_eq!(parse_tags(&"x".repeat(40))[0].len(), MAX_TAG);
        assert_eq!(parse_tags("a, b, c, d, e, f, g"), words(&["a", "b", "c", "d", "e"]));
    }

    /// adds after the ones already there, and takes one away whatever its case
    #[test]
    fn adds_and_takes_away() {
        assert_eq!(with_tags(&words(&["Pro"]), "PDF, pro"), words(&["Pro", "PDF"]));
        assert_eq!(with_tags(&words(&["a", "b", "c", "d", "e"]), "f"), words(&["a", "b", "c", "d", "e"]), "full: nothing more goes in");
        assert_eq!(without_tag(&words(&["Pro", "PDF"]), "pdf"), words(&["Pro"]));
    }

    /// renames a tag in place whatever its case, without a double when the new name is already there
    #[test]
    fn renames_a_tag_in_place() {
        assert_eq!(renamed_tags(&words(&["Pro", "PDF"]), "pro", "Work"), Some(words(&["Work", "PDF"])));
        assert_eq!(renamed_tags(&words(&["Pro", "Équipe", "PDF"]), "PDF", "equipe"), Some(words(&["Pro", "Équipe"])));
        assert_eq!(renamed_tags(&words(&["PDF"]), "Pro", "Work"), None, "a session without the tag is left as it is");
        assert_eq!(renamed_saved_tags(&[saved("Pro", "le taf"), saved("Perso", "")], "pro", "Work"), vec![saved("Work", "le taf"), saved("Perso", "")]);
        assert_eq!(renamed_saved_tags(&[saved("Pro", ""), saved("Work", "x")], "Pro", "work"), vec![saved("work", "")]);
    }

    /// reads the tags stored by this version, or the single tag of an older one
    #[test]
    fn reads_stored_tags() {
        assert_eq!(stored_tags(&json!({ "tags": ["Pro", "PDF", 3] })), words(&["Pro", "PDF"]));
        assert_eq!(stored_tags(&json!({ "tag": "front" })), words(&["front"]), "a session saved with one tag keeps it");
        assert_eq!(stored_tags(&json!({ "tags": ["Pro"], "tag": "old" })), words(&["Pro"]));
        assert_eq!(stored_tags(&json!({})), words(&[]));
    }

    /// shows two tags on a name tag of the room, then how many more
    #[test]
    fn shows_two_tags_then_how_many_more() {
        let many = words(&["Pro", "PDF", "Facturation", "Urgent"]);
        assert_eq!(room_tags(&many), (&many[..2], 2));
        let one = words(&["Pro"]);
        assert_eq!(room_tags(&one), (&one[..], 0));
    }

    #[test]
    fn remembers_what_was_added_and_taken_off_by_hand() {
        let held = tags_by_hand(None, &words(&["a", "b"]), &words(&["b", "c"]));
        assert_eq!(held, TagsByHand { added: Some(words(&["c"])), removed: Some(words(&["a"])) });
        let back = tags_by_hand(Some(&held), &words(&["b", "c"]), &words(&["a", "b", "c"]));
        assert_eq!(back, TagsByHand { added: Some(words(&["c"])), removed: None }, "put back: neither added nor taken off");
        assert_eq!(tags_by_hand(None, &[], &[]), TagsByHand { added: None, removed: None });
        assert_eq!(parse_tags_by_hand(&json!({ "added": [" x ", 3, "  "], "removed": "y" })), TagsByHand { added: Some(words(&["x"])), removed: None });
    }

    #[test]
    fn counts_the_tags_in_use_that_are_not_saved() {
        let lists = [words(&["Pro", "Zeta"]), words(&["zéta", "Bug"]), words(&["bug", "Zeta"])];
        let usual = usual_tags(lists.iter().map(Vec::as_slice), &[saved("PRO", "")]);
        assert_eq!(usual, vec![("Zeta".to_owned(), 3), ("Bug".to_owned(), 2)]);
    }

    #[test]
    fn reads_the_saved_tags_of_the_settings() {
        assert_eq!(parse_saved_tags(&json!("x")), None);
        assert_eq!(parse_saved_tags(&json!([{ "name": " Pro ", "hint": 3 }, { "name": "pro" }, null, { "name": "" }, []])), Some(vec![saved("Pro", "")]));
        assert_eq!(
            renamed_tags_by_hand(&TagsByHand { added: Some(words(&["a"])), removed: Some(words(&["b"])) }, "B", "c"),
            Some(TagsByHand { added: Some(words(&["a"])), removed: Some(words(&["c"])) })
        );
        assert_eq!(renamed_tags_by_hand(&TagsByHand { added: None, removed: None }, "B", "c"), None);
    }
}
