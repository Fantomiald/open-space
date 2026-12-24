//! The updates of the mobile app, served to the phone over the Expo Updates protocol v1: its JavaScript changes without
//! a new App Store build. They are published into OFFICE_DIR/mobile-updates by the app's own publish script on this
//! computer, already signed with a key the server never holds; the server only serves them, and the app checks each
//! manifest against the certificate it was built with. The folder:
//!   runtimes/<runtime version>/latest.json   {"id"}: the update a phone of that native build gets
//!   updates/<id>/manifest.json, signature.txt  the manifest exactly as signed, and its RSA-SHA256 signature
//!   assets/<sha-256 hex>                       the bundle and the pictures and fonts it uses

use std::fs;
use std::path::{Path, PathBuf};

use ring::rand::{SecureRandom, SystemRandom};

use crate::base::{json, text};

/// The key id the app's certificate is configured with (app.json updates.codeSigningMetadata).
const KEY_ID: &str = "main";

pub fn mobile_updates_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("mobile-updates")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredUpdate {
    pub id: String,
    pub body: String,
    pub signature: String,
}

/// One name of a path, never one that climbs.
fn safe(value: &str) -> bool {
    (1..=128).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)) && value != "." && value != ".."
}

fn read_text(file: PathBuf) -> Option<String> {
    fs::read(file).ok().map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// The update published last for a native build (its runtime version), or None.
pub fn latest_update(dir: &Path, runtime_version: &str) -> Option<StoredUpdate> {
    if !safe(runtime_version) {
        return None;
    }
    let latest = json::parse(&read_text(dir.join("runtimes").join(runtime_version).join("latest.json"))?)?;
    let id = latest.get("id")?.as_str().filter(|id| safe(id))?.to_owned();
    let update = dir.join("updates").join(&id);
    let body = read_text(update.join("manifest.json")).filter(|body| !body.is_empty())?;
    let signature = text::trim(&read_text(update.join("signature.txt"))?).to_owned();
    (!signature.is_empty()).then_some(StoredUpdate { id, body, signature })
}

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: String,
}

fn random_uuid() -> String {
    let mut bytes = [0; 16];
    SystemRandom::new().fill(&mut bytes).expect("the system gives random bytes");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// The manifest as one part of a multipart answer, signed when the app asks; 204 when it runs it already, or none is
/// published.
pub fn manifest_answer(update: Option<&StoredUpdate>, expect_signature: bool, current_update_id: Option<&str>) -> Answer {
    let mut headers = vec![("expo-protocol-version", "1".to_owned()), ("expo-sfv-version", "0".to_owned()), ("cache-control", "private, max-age=0".to_owned())];
    let Some(update) = update.filter(|update| current_update_id != Some(update.id.as_str())) else {
        return Answer { status: 204, headers, body: String::new() };
    };
    let boundary = format!("expo-{}", random_uuid());
    let mut part_headers = vec!["content-type: application/json; charset=utf-8".to_owned(), "content-disposition: form-data; name=\"manifest\"".to_owned()];
    if expect_signature {
        part_headers.push(format!("expo-signature: sig=\"{}\", keyid=\"{KEY_ID}\"", update.signature));
    }
    headers.push(("content-type", format!("multipart/mixed; boundary={boundary}")));
    Answer { status: 200, headers, body: format!("--{boundary}\r\n{}\r\n\r\n{}\r\n--{boundary}--\r\n", part_headers.join("\r\n"), update.body) }
}

/// The file of an asset published under its SHA-256, or None.
pub fn asset_file(dir: &Path, hex: &str) -> Option<PathBuf> {
    let published = hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    published.then(|| dir.join("assets").join(hex)).filter(|file| file.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNTIME: &str = "60e1940c40df6ff7c392a05102dd3982f2f1933c";

    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let put = |path: PathBuf, content: &str| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, content).unwrap();
        };
        put(dir.path().join("updates/u-1/manifest.json"), "{\"id\":\"u-1\"}");
        put(dir.path().join("updates/u-1/signature.txt"), "c2ln\n");
        put(dir.path().join("runtimes").join(RUNTIME).join("latest.json"), "{\"id\":\"u-1\"}");
        put(dir.path().join("assets").join("a".repeat(64)), "bundle");
        dir
    }

    /// finds the latest update published for the phone's runtime, nothing for another or a forged one
    #[test]
    fn finds_the_latest_update_of_a_runtime() {
        let dir = folder();
        let found = StoredUpdate { id: "u-1".into(), body: "{\"id\":\"u-1\"}".into(), signature: "c2ln".into() };
        assert_eq!(latest_update(dir.path(), RUNTIME), Some(found));
        for refused in [&"b".repeat(40), "../updates", "", "..", "."] {
            assert_eq!(latest_update(dir.path(), refused), None, "{refused}");
        }
        fs::write(dir.path().join("runtimes").join(RUNTIME).join("latest.json"), "{\"id\":\"..\"}").unwrap();
        assert_eq!(latest_update(dir.path(), RUNTIME), None);
    }

    /// answers the manifest as one signed part, or 204 when the phone runs it already or there is none
    #[test]
    fn answers_the_manifest_as_one_signed_part() {
        let update = StoredUpdate { id: "u-1".into(), body: "{\"id\":\"u-1\"}".into(), signature: "c2ln".into() };
        let answer = manifest_answer(Some(&update), true, Some("u-0"));
        assert_eq!(answer.status, 200);
        assert!(answer.headers.contains(&("expo-protocol-version", "1".into())));
        let boundary = answer.headers.iter().find(|(name, _)| *name == "content-type").unwrap().1.split_once("boundary=").unwrap().1;
        assert!(answer.body.starts_with(&format!("--{boundary}\r\n")) && answer.body.ends_with(&format!("\r\n--{boundary}--\r\n")));
        assert!(answer.body.contains("content-disposition: form-data; name=\"manifest\""));
        assert!(answer.body.contains("expo-signature: sig=\"c2ln\", keyid=\"main\""));
        assert!(answer.body.contains("\r\n\r\n{\"id\":\"u-1\"}\r\n"));
        assert!(!manifest_answer(Some(&update), false, None).body.contains("expo-signature"), "only when asked for");
        assert_eq!(manifest_answer(Some(&update), true, Some("u-1")).status, 204);
        assert_eq!(manifest_answer(None, true, None).status, 204);
    }

    /// serves an asset by its SHA-256, nothing outside the folder
    #[test]
    fn serves_an_asset_by_its_hash() {
        let dir = folder();
        let hex = "a".repeat(64);
        assert_eq!(asset_file(dir.path(), &hex), Some(dir.path().join("assets").join(&hex)));
        for refused in [&"b".repeat(64), "../../etc/passwd", &"A".repeat(64)] {
            assert_eq!(asset_file(dir.path(), refused), None, "{refused}");
        }
    }
}
