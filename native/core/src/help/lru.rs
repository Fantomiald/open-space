//! A cache that keeps the entries used last (`src/lib/lru.ts`).

use std::{collections::HashMap, hash::Hash};

pub struct Lru<K, V> {
    limit: usize,
    used: u64,
    entries: HashMap<K, (u64, V)>,
}

impl<K: Eq + Hash + Clone, V> Lru<K, V> {
    pub fn new(limit: usize) -> Self {
        Self { limit, used: 0, entries: HashMap::new() }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.used += 1;
        let entry = self.entries.get_mut(key)?;
        entry.0 = self.used;
        Some(&entry.1)
    }

    pub fn set(&mut self, key: K, value: V) {
        self.used += 1;
        self.entries.insert(key, (self.used, value));
        // ponytail: looks at every entry to drop one; a linked list if a cache ever holds many thousands
        if self.entries.len() > self.limit
            && let Some(oldest) = self.entries.iter().min_by_key(|(_, entry)| entry.0).map(|(key, _)| key.clone())
        {
            self.entries.remove(&oldest);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
