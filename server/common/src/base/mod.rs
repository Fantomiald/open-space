//! Text, JSON, files and processes as JavaScript and Node gave them.

pub mod claude_folders;
pub mod config;
pub mod date;
pub mod environment;
pub mod json;
pub mod launched;
pub mod lines;
pub mod net;
pub mod once;
pub mod order;
pub mod peer;
pub mod process_tree;
pub mod secrets;
pub mod server_log;
pub mod stored_file;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod text;
pub mod windows;

use p256::SecretKey;
use ring::rand::{SecureRandom, SystemRandom};

/// `Date.now()`.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Random bytes of the system, for a salt, a key or an id.
pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes
}

/// `randomBytes(size).toString('hex')`.
pub fn random_hex(size: usize) -> String {
    let mut bytes = vec![0; size];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    text::hex(&bytes)
}

/// A new P-256 private key.
pub fn new_key() -> SecretKey {
    loop {
        // all but one number in 2^32 is a key
        if let Ok(key) = SecretKey::from_slice(&random::<32>()) {
            return key;
        }
    }
}

/// A file of `server/fixtures`, for the tests of every module.
pub fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures")).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_fixture_of_the_old_server() {
        assert!(std::fs::read_to_string(fixture("simple-turn.jsonl")).unwrap().starts_with('{'));
    }
}
