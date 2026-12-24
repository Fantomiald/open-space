//! The tags of conversations whose session left Atrium (server/conversation-tags.ts): kept under the conversation's id,
//! so that "Resume" can find a conversation by its tags, and the session gets them back when it is resumed.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::path::PathBuf;

use shared::lists::tags::{renamed_tags, stored_tags};

use crate::base::json::{self, Value, as_json};
use crate::base::stored_file::{read_stored_json, write_whole};
use crate::base::text;

pub struct ConversationTags {
    tags: BTreeMap<String, Vec<String>>,
    titles: BTreeMap<String, String>,
    file: PathBuf,
}

impl ConversationTags {
    pub fn new(file: PathBuf) -> Self {
        Self { tags: BTreeMap::new(), titles: BTreeMap::new(), file }
    }

    /// Nothing from a file that is not there, or that does not read: that one is moved aside.
    pub fn load(&mut self) {
        let Some(raw) = read_stored_json(&self.file, Value::is_object, |message| eprintln!("Atrium: {message}")) else { return };
        for (id, entry) in as_json(&raw["conversations"]) {
            let tags = stored_tags(entry);
            if !tags.is_empty() {
                self.tags.insert(id.clone(), tags);
            }
            let title = entry.get("title").and_then(Value::as_str).map_or("", text::trim);
            if !title.is_empty() {
                self.titles.insert(id.clone(), text::slice(title, 0, Some(120)));
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&Vec<String>> {
        self.tags.get(id)
    }

    pub fn title(&self, id: &str) -> Option<&str> {
        self.titles.get(id).map(String::as_str)
    }

    /// All of them, for a search: a copy that does not change after.
    pub fn all(&self) -> HashMap<String, Vec<String>> {
        self.tags.iter().map(|(id, tags)| (id.clone(), tags.clone())).collect()
    }

    pub fn rename_tag(&mut self, from: &str, to: &str) -> io::Result<()> {
        let mut changed = false;
        for tags in self.tags.values_mut() {
            if let Some(next) = renamed_tags(tags, from, to) {
                *tags = next;
                changed = true;
            }
        }
        if changed { self.write() } else { Ok(()) }
    }

    /// Keeps `tags` and `title` for the conversation, or forgets them when there are none.
    pub fn set(&mut self, id: &str, tags: &[String], title: Option<&str>) -> io::Result<()> {
        let title = title.filter(|title| !title.is_empty());
        let changed = !tags.is_empty() || title.is_some() || self.tags.contains_key(id) || self.titles.contains_key(id);
        if tags.is_empty() {
            self.tags.remove(id);
        } else {
            self.tags.insert(id.to_owned(), tags.to_vec());
        }
        match title {
            Some(title) => self.titles.insert(id.to_owned(), title.to_owned()),
            None => self.titles.remove(id),
        };
        if changed { self.write() } else { Ok(()) }
    }

    fn write(&self) -> io::Result<()> {
        let ids: BTreeSet<&String> = self.tags.keys().chain(self.titles.keys()).collect();
        let conversations: json::Json = ids
            .into_iter()
            .map(|id| {
                let mut entry = json::Json::new();
                entry.insert("tags".to_owned(), self.tags.get(id).cloned().unwrap_or_default().into());
                if let Some(title) = self.titles.get(id) {
                    entry.insert("title".to_owned(), title.clone().into());
                }
                (id.clone(), Value::Object(entry))
            })
            .collect();
        write_whole(&self.file, &json::stringify_pretty(&serde_json::json!({ "conversations": conversations })))
    }
}
