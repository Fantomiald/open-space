//! Keys of a session and the vault.

pub mod app_port;
pub mod key_file;
pub mod secrets;
pub mod vault;

use shared::accounts::secrets::{MAX_SECRET_LENGTH, is_secret_name};

use crate::base::text;

/// Whether this can be kept: a name an environment variable may have, and a value neither empty nor too long.
fn is_key(name: &str, value: &str) -> bool {
    is_secret_name(name) && !value.is_empty() && text::len(value) <= MAX_SECRET_LENGTH
}
