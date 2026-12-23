//! Text, JSON, files and processes as JavaScript and Node gave them.

pub mod date;
pub mod json;
pub mod lines;
pub mod order;
pub mod text;

/// A file of `server/fixtures`, for the tests of every module.
pub fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../server/fixtures")).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_fixture_of_the_old_server() {
        assert!(std::fs::read_to_string(fixture("simple-turn.jsonl")).unwrap().starts_with('{'));
    }
}
