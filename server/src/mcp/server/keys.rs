//! The keys that let a caller in (server/mcp.ts). Those of a session and of a messenger's agent are derived from the
//! secret (web::security); the external program's is random, kept in OFFICE_DIR/mcp-key.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use shared::automation::triggers::MCP_SERVER_NAME;
use shared::types::Secret;

use crate::base::stored_file::write_whole;
use crate::base::text::trim;
use crate::web::security::create_secret;

/// The external key: read, made anew, or removed (the access is then off).
pub struct ExternalKey {
    file: PathBuf,
    key: Option<Secret>,
}

impl ExternalKey {
    pub fn new(file: &Path) -> Self {
        let is_key = |stored: &&str| stored.len() >= 43 && stored.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
        let key = fs::read_to_string(file).ok().and_then(|stored| Some(trim(&stored)).filter(is_key).map(|stored| Secret::from(stored.to_owned())));
        Self { file: file.to_owned(), key }
    }

    pub fn current(&self) -> Option<&Secret> {
        self.key.as_ref()
    }

    /// A new key; the one before stops working, even when the new one cannot be written.
    pub fn renew(&mut self) -> io::Result<Secret> {
        let key = create_secret();
        self.key = Some(key.clone());
        write_whole(&self.file, &format!("{}\n", key.expose()))?;
        Ok(key)
    }

    pub fn disable(&mut self) -> io::Result<()> {
        self.key = None;
        match fs::remove_file(&self.file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// The --mcp-config that gives a session the open-space server: it holds the session's key.
pub fn open_space_mcp_config(url: &str) -> String {
    json!({ "mcpServers": { MCP_SERVER_NAME: { "type": "http", "url": url } } }).to_string()
}
