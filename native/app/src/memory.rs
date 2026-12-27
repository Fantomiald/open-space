//! What the window remembers between two starts, written on a thread of its own: a save waits for the disk, and the
//! window must not. Dropped, it first writes all it was told.

use std::collections::BTreeMap;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

use serde_json::Value;
use snowkite_core::help::preferences::Preferences;

use crate::desktop::old_data::say;

pub struct Memory {
    tell: Option<Sender<(String, Value)>>,
    writer: Option<JoinHandle<()>>,
}

impl Memory {
    pub fn new(mut preferences: Preferences) -> Self {
        let (tell, told) = channel::<(String, Value)>();
        let writer = std::thread::spawn(move || {
            // said once: a disk that refuses, refuses every time
            let mut told_of_failure = false;
            while let Ok(first) = told.recv() {
                // what piled up while the disk was busy: the last value of each key is enough
                let mut waiting = BTreeMap::from([first]);
                waiting.extend(told.try_iter());
                for (key, value) in waiting {
                    if let Err(error) = preferences.write(&key, &value, false)
                        && !std::mem::replace(&mut told_of_failure, true)
                    {
                        say(&format!("what is open is not saved ({key}): {error}"));
                    }
                }
            }
        });
        Self { tell: Some(tell), writer: Some(writer) }
    }

    pub fn keep(&self, key: &str, value: Value) {
        if let Some(tell) = &self.tell {
            // the writer ends only when this is dropped
            let _ = tell.send((key.to_owned(), value));
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        self.tell = None;
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}
