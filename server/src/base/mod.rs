//! Text, JSON, files and processes as JavaScript and Node gave them.

pub mod claude_folders;
pub mod config;
pub mod date;
pub mod environment;
pub mod json;
pub mod lines;
pub mod net;
pub mod once;
pub mod order;
pub mod process_tree;
pub mod secrets;
pub mod server_log;
pub mod stored_file;
#[cfg(test)]
pub mod testing;
pub mod text;
pub mod windows;

/// `Date.now()`.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// A file of `server/fixtures`, for the tests of every module.
pub fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures")).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_fixture_of_the_old_server() {
        assert!(std::fs::read_to_string(fixture("simple-turn.jsonl")).unwrap().starts_with('{'));
    }
}
