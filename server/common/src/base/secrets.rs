//! Random ids and secrets, how one is compared, and the keys derived from the server's secret.

use std::net::SocketAddr;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as BASE64URL;
use ring::hmac::{self, HMAC_SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use shared::accounts::proof::proof_message;
use shared::types::Secret;

/// `crypto.randomUUID()`.
pub fn random_id() -> String {
    let mut bytes = [0u8; 16];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    // a UUID of version 4
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// 32 random bytes, in base64url.
pub fn create_secret() -> Secret {
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    Secret::from(BASE64URL.encode(bytes))
}

/// Constant-time comparison: ring compares the two HMACs without stopping at the first difference.
pub fn secrets_match(expected: &str, provided: Option<&str>) -> bool {
    let Some(provided) = provided.filter(|provided| !provided.is_empty()) else { return false };
    let key = hmac::Key::new(HMAC_SHA256, expected.as_bytes());
    hmac::verify(&key, provided.as_bytes(), hmac::sign(&key, expected.as_bytes()).as_ref()).is_ok()
}

/// A key of one thing (a session, a bot, a mod), derived from the secret: nothing to store, and it gives nothing else away.
fn derive(secret: &Secret, purpose: &str, id: &str) -> hmac::Tag {
    hmac::sign(&hmac::Key::new(HMAC_SHA256, secret.expose().as_bytes()), format!("{purpose}:{id}").as_bytes())
}

/// The first 32 hex digits, for the keys that go in an address.
fn short_key(secret: &Secret, purpose: &str, id: &str) -> Secret {
    Secret::from(derive(secret, purpose, id).as_ref()[..16].iter().map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// All of it, in base64url.
fn long_key(secret: &Secret, purpose: &str, id: &str) -> Secret {
    Secret::from(BASE64URL.encode(derive(secret, purpose, id)))
}

pub fn browser_key(secret: &Secret, session_id: &str) -> Secret {
    short_key(secret, "browser", session_id)
}

pub fn computer_key(secret: &Secret, session_id: &str) -> Secret {
    long_key(secret, "computer", session_id)
}

pub fn session_mcp_key(secret: &Secret, session_id: &str) -> Secret {
    long_key(secret, "mcp", session_id)
}

/// What a session's agent reaches one connected tool by (/relay/<session>/<connection>/<key>).
pub fn relay_key(secret: &Secret, session_id: &str, connection: &str) -> Secret {
    long_key(secret, "tool", &format!("{session_id}:{connection}"))
}

pub fn messenger_mcp_key(secret: &Secret, bot_id: &str) -> Secret {
    long_key(secret, "mcp-messenger", bot_id)
}

pub fn mod_key(secret: &Secret, id: &str) -> Secret {
    short_key(secret, "mod", id)
}

pub fn secrets_key(secret: &Secret, session_id: &str) -> Secret {
    short_key(secret, "secrets", session_id)
}

pub fn proof(secret: &Secret, nonce: &str, client: SocketAddr, server: SocketAddr) -> String {
    let key = hmac::Key::new(HMAC_SHA256, secret.expose().as_bytes());
    BASE64URL.encode(hmac::sign(&key, proof_message(nonce, client, server).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_ids_that_are_uuids() {
        let (first, second) = (random_id(), random_id());
        assert_ne!(first, second);
        let groups: Vec<&str> = first.split('-').collect();
        assert_eq!(groups.iter().map(|group| group.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
        assert!(groups.concat().bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()));
        assert!(groups[2].starts_with('4') && groups[3].starts_with(['8', '9', 'a', 'b']));
    }

    /// creates distinct, long secrets
    #[test]
    fn creates_distinct_long_secrets() {
        let (a, b) = (create_secret(), create_secret());
        assert_ne!(a.expose(), b.expose());
        assert_eq!(a.expose().len(), 43);
        assert!(a.expose().chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    }

    /// matches only the exact secret
    #[test]
    fn matches_only_the_exact_secret() {
        assert!(secrets_match("secret-value", Some("secret-value")));
        assert!(!secrets_match("secret-value", Some("secret-value ")));
        assert!(!secrets_match("secret-value", Some("")));
        assert!(!secrets_match("secret-value", None));
        // an empty secret matches nothing, not even the empty text
        assert!(!secrets_match("", Some("")));
    }

    #[test]
    fn the_proof_is_the_one_the_window_expects() {
        let secret = Secret::from("made-up-secret-of-43-characters-for-a-test_".to_owned());
        let nonce = "made-up-nonce-of-43-characters-for-a-test__";
        assert_eq!(proof(&secret, nonce, "127.0.0.1:5001".parse().unwrap(), "127.0.0.1:4848".parse().unwrap()), "XWVVNduponocHC86a2-EZKDlR_j1rmWNWuuo_0LgOis");
    }

    /// The keys node derives from this made-up secret.
    #[test]
    fn derives_the_keys_node_derives() {
        let secret = Secret::from("made-up-secret-of-43-characters-for-a-test_".to_owned());
        let keys = |id: &str| [browser_key, computer_key, session_mcp_key, messenger_mcp_key, mod_key, secrets_key].map(|derive| derive(&secret, id).expose().to_owned());
        assert_eq!(
            keys("s1"),
            [
                "73395f2dda3ad07cb21c79b8930335c7",
                "cFazHZmdWP8lc0FjyEBRPGIoqksOd8GwnrPv22RtkIY",
                "yvxkBOUGCpNQg0XDwixqdlrvZqIAIkonY7-NnxC4jWg",
                "qg7R_IPssxubrkj314csYs7DjztnM0xTFsgcd-pXX_w",
                "9b0a859957899fab938451461e523ad6",
                "26d4eb33159cbc3dcf3bf4c237bfcc30",
            ]
        );
        assert_eq!(
            keys("é 🎉"),
            [
                "91b062f4f56f7eda520b9ba74f53887b",
                "EQ1LRscqx1rSqe9OihC1UTjMPVd3evqWSN2NhnGAuFE",
                "USfFa2rE0w5YXFIsEGgV6xteB5h5bVzNnX_AuA-io-4",
                "xZTEIc-4jzGrJcRb8AT0WSiCE415s0O1gQc_KtBBH98",
                "6bb856338d567bb8a7a0f6e875c56fe0",
                "a71f564136828bd3292ac90934e0d7b9",
            ]
        );
    }
}
