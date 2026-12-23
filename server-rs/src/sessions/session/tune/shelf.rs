//! What is kept on a session for the user: the lines left pending, the tags, a result.

use serde_json::Value;
use shared::lists::pending::{MAX_DISMISSED, clean_pending};
use shared::lists::tags::{fold_tag, renamed_tags, renamed_tags_by_hand, tags_by_hand};
use shared::types::{Manual, Num, SessionResult, TagsByHand};

use crate::sessions::session::Session;

impl Session {
    /// Replaces what the session leaves pending with these lines; a line said again keeps its age. Returns the lines left out
    /// because the user removed them before.
    pub fn set_pending(&self, items: &Value) -> Vec<String> {
        let lines = clean_pending(items, self.now(), self.get().info.pending.as_deref().unwrap_or_default());
        let dismissed = self.get().info.dismissed_pending.clone().unwrap_or_default();
        let (left, kept): (Vec<_>, Vec<_>) = lines.into_iter().partition(|item| dismissed.contains(&item.text));
        self.set().info.pending = (!kept.is_empty()).then_some(kept);
        self.publish();
        left.into_iter().map(|item| item.text).collect()
    }

    /// The user removes a pending line: it goes, and does not come back when the agent sets it again.
    pub fn dismiss_pending(&self, id: &str) {
        {
            let mut inner = self.set();
            let mut kept = inner.info.pending.clone().unwrap_or_default();
            let Some(at) = kept.iter().position(|item| item.id == id) else { return };
            let line = kept.remove(at);
            inner.info.pending = (!kept.is_empty()).then_some(kept);
            let dismissed = inner.info.dismissed_pending.get_or_insert_default();
            dismissed.retain(|text| *text != line.text);
            dismissed.push(line.text);
            dismissed.drain(..dismissed.len().saturating_sub(MAX_DISMISSED));
        }
        self.publish();
    }

    /// Puts these labels on the session, or takes them all off (none). The automatic one stays last.
    pub fn set_tags(&self, tags: &[String], by_hand: bool) {
        {
            let mut inner = self.set();
            let info = &mut inner.info;
            let before = info.tags.clone().unwrap_or_default();
            let kept = info.auto_tag.as_ref().and_then(|auto| tags.iter().find(|tag| fold_tag(tag) == fold_tag(auto)));
            let ordered = match kept {
                Some(kept) => tags.iter().filter(|tag| *tag != kept).chain([kept]).cloned().collect(),
                None => {
                    info.auto_tag = None;
                    tags.to_vec()
                }
            };
            if by_hand {
                let held = info.manual.as_ref();
                let by_hand = tags_by_hand(held.map(|held| &held.by_hand), &before, &ordered);
                info.manual = Some(Manual { tags: true, section: held.is_some_and(|held| held.section), by_hand });
            }
            info.tags = (!ordered.is_empty()).then_some(ordered);
            info.suggested_tag = None;
        }
        self.publish();
    }

    pub fn section_by_hand(&self) {
        {
            let mut inner = self.set();
            let manual = inner.info.manual.get_or_insert(Manual { tags: false, section: false, by_hand: TagsByHand { added: None, removed: None } });
            if manual.section {
                return;
            }
            manual.section = true;
        }
        self.publish();
    }

    pub fn rename_tag(&self, from: &str, to: &str) {
        {
            let mut inner = self.set();
            let info = &mut inner.info;
            let is_from = |tag: &Option<String>| tag.as_ref().is_some_and(|tag| fold_tag(tag) == fold_tag(from));
            let tags = renamed_tags(info.tags.as_deref().unwrap_or_default(), from, to);
            let suggested = is_from(&info.suggested_tag);
            let held = info.manual.as_ref().and_then(|manual| renamed_tags_by_hand(&manual.by_hand, from, to));
            if tags.is_none() && !suggested && held.is_none() {
                return;
            }
            if is_from(&info.auto_tag) {
                info.auto_tag = Some(to.to_owned());
            }
            if let (Some(manual), Some(held)) = (info.manual.as_mut(), held) {
                manual.by_hand = held;
            }
            if tags.is_some() {
                info.tags = tags;
            }
            if suggested {
                info.suggested_tag = Some(to.to_owned());
            }
        }
        self.publish();
    }

    pub fn add_auto_tag(&self, tag: &str) {
        self.set().info.auto_tag = Some(tag.to_owned());
        let mut tags = self.get().info.tags.clone().unwrap_or_default();
        tags.retain(|each| fold_tag(each) != fold_tag(tag));
        tags.push(tag.to_owned());
        self.set_tags(&tags, false);
    }

    pub fn set_result(&self, text: &str, turn: f64) {
        self.set().info.result = Some(SessionResult { text: text.to_owned(), turn: Num(turn) });
        self.publish();
    }

    pub fn suggest_tag(&self, tag: Option<String>) {
        self.set().info.suggested_tag = tag;
        self.publish();
    }
}
