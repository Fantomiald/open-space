use super::{Item, Kind};
use crate::rules::js;

pub fn sent_messages(items: &[Item]) -> Vec<String> {
    let mut sent: Vec<String> = vec![];
    for item in items.iter().rev() {
        let said = match &item.kind {
            Kind::User { text, .. } => js::trim(text).to_owned(),
            Kind::Shell(shell) => format!("!{}", shell.command),
            _ => continue,
        };
        if !said.is_empty() && sent.last() != Some(&said) {
            sent.push(said);
        }
    }
    sent
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recall {
    Message(usize, String),
    Empty,
}

pub fn recall(sent: &[String], at: Option<usize>, text: &str, caret: usize, back: bool) -> Option<Recall> {
    let held = at.filter(|&at| sent.get(at).is_some_and(|shown| shown == text));
    if held.is_none() && (!text.is_empty() || !back) {
        return None;
    }
    let (before, after) = text.split_at_checked(caret)?;
    if if back { before } else { after }.contains('\n') {
        return None;
    }
    let next = match (held, back) {
        (None, _) => 0,
        (Some(held), true) => held + 1,
        (Some(0), false) => return Some(Recall::Empty),
        (Some(held), false) => held - 1,
    };
    sent.get(next).map(|text| Recall::Message(next, text.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|text| (*text).to_owned()).collect()
    }

    fn end(sent: &[String], at: Option<usize>, text: &str, back: bool) -> Option<Recall> {
        recall(sent, at, text, text.len(), back)
    }

    #[test]
    fn up_goes_back_from_an_empty_field_and_down_comes_back_to_it() {
        let sent = sent(&["two", "one"]);
        assert_eq!(end(&sent, None, "", true), Some(Recall::Message(0, "two".into())));
        assert_eq!(end(&sent, Some(0), "two", true), Some(Recall::Message(1, "one".into())));
        assert_eq!(end(&sent, Some(1), "one", true), None);
        assert_eq!(end(&sent, Some(1), "one", false), Some(Recall::Message(0, "two".into())));
        assert_eq!(end(&sent, Some(0), "two", false), Some(Recall::Empty));
    }

    #[test]
    fn what_the_user_writes_or_changes_is_never_replaced() {
        let sent = sent(&["two", "one"]);
        assert_eq!(end(&sent, None, "draft", true), None);
        assert_eq!(end(&sent, Some(0), "two!", true), None);
        assert_eq!(end(&sent, None, "", false), None);
        assert_eq!(end(&[], None, "", true), None);
    }

    #[test]
    fn in_a_message_of_several_lines_the_arrows_move_the_caret_until_its_edge() {
        let sent = sent(&["a\nb", "one"]);
        assert_eq!(end(&sent, Some(0), "a\nb", true), None);
        assert_eq!(recall(&sent, Some(0), "a\nb", 0, true), Some(Recall::Message(1, "one".into())));
        assert_eq!(recall(&sent, Some(0), "a\nb", 0, false), None);
        assert_eq!(end(&sent, Some(0), "a\nb", false), Some(Recall::Empty));
    }
}
