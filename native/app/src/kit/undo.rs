//! Undo and redo of what an editor changes (`src/state/history.ts`).

/// How many steps are kept.
pub const LIMIT: usize = 100;
/// What is typed in one field with less than this between two keys is one step, in seconds.
pub const MERGE: f64 = 1.0;

/// The steps of one value, which its editor keeps beside it.
pub struct Undo<T> {
    past: Vec<T>,
    /// the next one to come back last
    future: Vec<T>,
    group: Option<String>,
    at: f64,
}

impl<T> Default for Undo<T> {
    fn default() -> Self {
        Self { past: vec![], future: vec![], group: None, at: 0.0 }
    }
}

impl<T> Undo<T> {
    /// Changes `value` to `next`. `field`: the one it was typed in, none for a click; `now`: `tx.clock()`.
    pub fn change(&mut self, value: &mut T, next: T, field: Option<&str>, now: f64) {
        let merges = field.is_some() && field == self.group.as_deref() && now - self.at < MERGE && !self.past.is_empty();
        let before = std::mem::replace(value, next);
        if !merges {
            self.keep(before);
        }
        self.future.clear();
        self.group = field.map(str::to_owned);
        self.at = now;
    }

    fn keep(&mut self, step: T) {
        if self.past.len() == LIMIT {
            self.past.remove(0);
        }
        self.past.push(step);
    }

    /// False when there is nothing to undo.
    pub fn undo(&mut self, value: &mut T) -> bool {
        let Some(before) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(value, before));
        self.group = None;
        true
    }

    /// False when there is nothing to redo.
    pub fn redo(&mut self, value: &mut T) -> bool {
        let Some(after) = self.future.pop() else { return false };
        let before = std::mem::replace(value, after);
        self.keep(before);
        self.group = None;
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
}
