//! The elements of a web page a message shows to the agent (`src/state/elements.ts`): the user sees each by its name and
//! its picture, the agent gets the words and the data.

use serde_json::Value;
pub use shared::types::page_element::{PAGE_ELEMENT_EN, PAGE_ELEMENT_FR, SCREEN_ELEMENT_EN, SCREEN_ELEMENT_FR};

const OPEN: &str = "\n\n```json\n";
const CLOSE: &str = "\n```";

#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub label: String,
    /// its place among the pictures of the message
    pub picture: Option<usize>,
}

/// The words of an element with the place of its picture in the message, from 1.
pub fn with_picture(text: &str, place: usize) -> String {
    text.replacen(&format!("{OPEN}{{"), &format!("{OPEN}{{\"picture\":{place},"), 1)
}

fn read(data: &str) -> Option<Shown> {
    let data: Value = serde_json::from_str(data).ok()?;
    let tag = ["tag", "label", "value", "type"].iter().find_map(|name| data[*name].as_str())?;
    let named = |name: &str| data["attributes"][name].as_str();
    let label = match (named("id"), named("class").and_then(|classes| classes.split_whitespace().next())) {
        (Some(id), _) => format!("{tag}#{id}"),
        (None, Some(class)) => format!("{tag}.{class}"),
        _ => tag.to_owned(),
    };
    let picture = data["picture"].as_u64().and_then(|place| usize::try_from(place).ok()?.checked_sub(1));
    Some(Shown { label, picture })
}

/// The elements a message shows, and what the user wrote.
pub fn apart(text: &str) -> (Vec<Shown>, String) {
    let (mut elements, mut kept, mut rest) = (vec![], String::new(), text);
    while let Some((at, intro)) = [PAGE_ELEMENT_FR, PAGE_ELEMENT_EN, SCREEN_ELEMENT_FR, SCREEN_ELEMENT_EN].iter().filter_map(|intro| Some((rest.find(intro)?, intro))).min() {
        let after = &rest[at + intro.len()..];
        let block = after.strip_prefix(OPEN).and_then(|block| block.split_once(CLOSE));
        if let Some((shown, left)) = block.and_then(|(data, left)| Some((read(data)?, left))) {
            elements.push(shown);
            let before = rest[..at].trim_end();
            kept.push_str(before);
            rest = left.trim_start();
            if !kept.is_empty() && !rest.is_empty() {
                kept.push_str("\n\n");
            }
        } else {
            kept.push_str(&rest[..at + intro.len()]);
            rest = after;
        }
    }
    kept.push_str(rest);
    (elements, kept)
}

/// A message in few words: what the user wrote, else the names of what it shows.
pub fn brief(text: &str) -> String {
    let (elements, words) = apart(text);
    if words.is_empty() { elements.into_iter().map(|element| element.label).collect::<Vec<_>>().join(", ") } else { words }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(intro: &str, data: &str) -> String {
        format!("{intro}\n\n```json\n{data}\n```")
    }

    #[test]
    fn an_element_is_read_apart_from_what_the_user_wrote() {
        let one = with_picture(&told(PAGE_ELEMENT_FR, r#"{"tag":"button","attributes":{"id":"pay","class":"a b"}}"#), 2);
        let other = told(PAGE_ELEMENT_EN, r#"{"tag":"div","attributes":{"class":"card wide"}}"#);
        let shown = [Shown { label: "button#pay".to_owned(), picture: Some(1) }, Shown { label: "div.card".to_owned(), picture: None }];
        assert_eq!(apart(&format!("{one}\n\n{other}\n\nMake it\n\nblue")), (shown.to_vec(), "Make it\n\nblue".to_owned()));
        assert_eq!(apart(&format!("Make it blue\n\n{one}")), (shown[..1].to_vec(), "Make it blue".to_owned()));
        assert_eq!((brief(&one), brief(&format!("{one}\n\nBlue"))), ("button#pay".to_owned(), "Blue".to_owned()));
    }

    #[test]
    fn an_element_of_a_phone_is_named_by_what_it_says() {
        let named = |data: &str| apart(&told(SCREEN_ELEMENT_FR, data)).0.remove(0).label;
        assert_eq!(named(r#"{"type":"Button","label":"Pay"}"#), "Pay");
        assert_eq!(named(r#"{"type":"Image"}"#), "Image");
    }

    #[test]
    fn what_is_no_element_stays_as_written() {
        for text in ["why?", "```json\n{\"tag\":\"a\"}\n```", PAGE_ELEMENT_FR, &told(PAGE_ELEMENT_FR, "not data"), &told("Look", r#"{"tag":"a"}"#)] {
            assert_eq!(apart(text), (vec![], text.to_owned()));
        }
    }
}
