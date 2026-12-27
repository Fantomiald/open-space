//! The updates of the mobile app, served to the phone over the Expo Updates protocol v1: its JavaScript changes without
//! a new App Store build. They are published into OFFICE_DIR/mobile-updates by the app's own publish script on this
//! computer, already signed with a key the server never holds; the server only serves them, and the app checks each
//! manifest against the certificate it was built with. The folder:
//!   runtimes/<runtime version>/latest.json   {"id"}: the update a phone of that native build gets
//!   updates/<id>/manifest.json, signature.txt  the manifest exactly as signed, and its RSA-SHA256 signature
//!   assets/<sha-256 hex>                       the bundle and the pictures and fonts it uses
//! Any session may write in that folder, and what is served needs no cookie: a file goes out only when its own bytes
//! prove it belongs to an update, so a link to one of Snowkite's keys, hard or symbolic, gives nothing.

use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _};
use std::path::{Path, PathBuf};

use bytes::Bytes;
use futures_util::stream::{self, Stream};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncReadExt as _;

use crate::base::{json, text};

/// The key id the app's certificate is configured with (app.json updates.codeSigningMetadata).
const KEY_ID: &str = "main";

const MAX_LATEST_BYTES: u64 = 4096;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_SIGNATURE_BYTES: u64 = 4096;
pub const MAX_ASSET_BYTES: u64 = 64 * 1024 * 1024;
/// an asset is checked, then sent, this much at a time
const CHUNK_BYTES: u64 = 256 * 1024;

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

/// Opens a plain file that is where its path says, at most `max` long, to be read through that handle alone. None when
/// anything on the way to it is a link. Never waits on a named pipe. `between`: what a test does once the path is checked.
fn open_checked(file: &Path, max: u64, between: impl FnOnce()) -> Option<(File, u64)> {
    let in_place = || fs::canonicalize(file).is_ok_and(|real| real == file);
    if !in_place() {
        return None;
    }
    between();
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let handle = options.open(file).ok()?;
    let found = handle.metadata().ok()?;
    (found.is_file() && found.len() <= max && in_place()).then_some((handle, found.len()))
}

/// A file of the updates folder, which itself must be no link; what is above it may be.
fn open_plain_file(dir: &Path, segments: &[&str], max: u64) -> Option<(File, u64)> {
    let mut file = fs::canonicalize(dir.parent()?).ok()?.join(dir.file_name()?);
    file.extend(segments);
    open_checked(&file, max, || {})
}

fn read_text(dir: &Path, segments: &[&str], max: u64) -> Option<String> {
    let (file, size) = open_plain_file(dir, segments, max)?;
    let mut bytes = Vec::new();
    file.take(size).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Base64 of an RSA signature, for a key of 2048, 3072 or 4096 bits.
fn is_signature(text: &str) -> bool {
    let padding = match text.len() {
        344 => 2,
        512 => 0,
        684 => 1,
        _ => return false,
    };
    let (data, end) = text.as_bytes().split_at(text.len() - padding);
    data.iter().all(|&byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/') && end.iter().all(|&byte| byte == b'=')
}

/// The update published last for a native build (its runtime version), or None when there is none or its files are not
/// those of an update.
pub fn latest_update(dir: &Path, runtime_version: &str) -> Option<StoredUpdate> {
    if !safe(runtime_version) {
        return None;
    }
    let latest = json::parse(&read_text(dir, &["runtimes", runtime_version, "latest.json"], MAX_LATEST_BYTES)?)?;
    let id = latest.get("id")?.as_str().filter(|id| safe(id))?.to_owned();
    let body = read_text(dir, &["updates", &id, "manifest.json"], MAX_MANIFEST_BYTES)?;
    let manifest = json::parse(&body)?;
    let says = |key: &str| manifest.get(key).and_then(Value::as_str);
    if says("id") != Some(&id) || says("runtimeVersion") != Some(runtime_version) {
        return None;
    }
    let signature = text::trim(&read_text(dir, &["updates", &id, "signature.txt"], MAX_SIGNATURE_BYTES)?).to_owned();
    is_signature(&signature).then_some(StoredUpdate { id, body, signature })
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

/// An asset whose bytes were checked.
pub struct StoredAsset {
    pub size: u64,
    file: File,
    /// the digest of each chunk, as checked
    checked: Vec<[u8; 32]>,
}

impl StoredAsset {
    /// The bytes, read a second time: an error rather than any that changed since the check.
    pub fn chunks(self) -> impl Stream<Item = io::Result<Bytes>> {
        let reader = tokio::fs::File::from_std(self.file).take(self.size);
        stream::try_unfold((reader, self.checked.into_iter()), |(mut reader, mut checked)| async move {
            let Some(digest) = checked.next() else { return Ok(None) };
            let mut chunk = Vec::new();
            (&mut reader).take(CHUNK_BYTES).read_to_end(&mut chunk).await?;
            if <[u8; 32]>::from(Sha256::digest(&chunk)) != digest {
                return Err(io::Error::other("the asset changed while it was served"));
            }
            Ok(Some((Bytes::from(chunk), (reader, checked))))
        })
    }
}

/// The asset published under its SHA-256, or None when the bytes there have another one. It reads the whole file.
pub fn open_asset(dir: &Path, hex: &str) -> Option<StoredAsset> {
    if hex.len() != 64 || !hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let (mut file, size) = open_plain_file(dir, &["assets", hex], MAX_ASSET_BYTES)?;
    let mut whole = Sha256::new();
    let mut checked = Vec::new();
    let mut chunk = Vec::new();
    let mut reader = (&file).take(size);
    loop {
        chunk.clear();
        (&mut reader).take(CHUNK_BYTES).read_to_end(&mut chunk).ok()?;
        if chunk.is_empty() {
            break;
        }
        whole.update(&chunk);
        checked.push(<[u8; 32]>::from(Sha256::digest(&chunk)));
    }
    let digest: String = whole.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
    file.rewind().ok()?;
    (digest == hex).then_some(StoredAsset { size, file, checked })
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use futures_util::TryStreamExt;
    use sha2::{Digest, Sha256};

    use super::*;

    const RUNTIME: &str = "60e1940c40df6ff7c392a05102dd3982f2f1933c";

    fn bundle() -> Vec<u8> {
        "var bundle;é".bytes().cycle().take(700_001).collect()
    }

    fn hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn manifest() -> String {
        format!("{{\"id\":\"u-1\",\"runtimeVersion\":\"{RUNTIME}\",\"launchAsset\":{{\"key\":\"é\"}}}}")
    }

    /// base64 of a 256-byte RSA signature
    fn signature() -> String {
        format!("{}==", "A".repeat(342))
    }

    fn put(path: &Path, content: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        put(&dir.path().join("updates/u-1/manifest.json"), manifest());
        put(&dir.path().join("updates/u-1/signature.txt"), format!("{}\n", signature()));
        put(&dir.path().join("runtimes").join(RUNTIME).join("latest.json"), "{\"id\":\"u-1\"}");
        put(&dir.path().join("assets").join(hex(&bundle())), bundle());
        dir
    }

    fn found() -> Option<StoredUpdate> {
        Some(StoredUpdate { id: "u-1".into(), body: manifest(), signature: signature() })
    }

    async fn joined(asset: StoredAsset) -> io::Result<Vec<u8>> {
        asset
            .chunks()
            .try_fold(Vec::new(), async |mut all, chunk| {
                all.extend_from_slice(&chunk);
                Ok(all)
            })
            .await
    }

    async fn served(dir: &Path, name: &str) -> Option<Vec<u8>> {
        match open_asset(dir, name) {
            Some(asset) => Some(joined(asset).await.unwrap()),
            None => None,
        }
    }

    /// finds the latest update published for the phone's runtime, nothing for another or a forged one
    #[test]
    fn finds_the_latest_update_of_a_runtime() {
        let dir = folder();
        assert_eq!(latest_update(dir.path(), RUNTIME), found());
        for refused in [&"b".repeat(40), "../updates", "", "..", "."] {
            assert_eq!(latest_update(dir.path(), refused), None, "{refused}");
        }
        put(&dir.path().join("runtimes").join(RUNTIME).join("latest.json"), "{\"id\":\"..\"}");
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

    /// gives nothing of a file hard-linked there: its bytes must be those of an update
    #[cfg(unix)]
    #[test]
    fn gives_nothing_of_a_file_hard_linked_there() {
        let dir = folder();
        let outside = tempfile::tempdir().unwrap();
        let secret = |content: &str| {
            let file = outside.path().join("secret");
            let _ = fs::remove_file(&file);
            fs::write(&file, content).unwrap();
            file
        };
        fs::hard_link(secret("key"), dir.path().join("assets").join("b".repeat(64))).unwrap();
        assert!(open_asset(dir.path(), &"b".repeat(64)).is_none());
        let other = format!("{{\"id\":\"u-2\",\"runtimeVersion\":\"{RUNTIME}\"}}");
        let manifests = ["key", "[\"u-1\"]", "{\"token\":\"key\"}", "{\"id\":\"u-1\",\"token\":\"key\"}", &other];
        let signatures = ["key".to_owned(), "a".repeat(64), format!("{}\r\nx: y", signature()), format!("-----BEGIN PRIVATE KEY-----\n{}", signature())];
        let signatures: Vec<&str> = signatures.iter().map(String::as_str).collect();
        for (name, contents) in [("manifest.json", &manifests[..]), ("signature.txt", &signatures[..])] {
            let file = dir.path().join("updates/u-1").join(name);
            let kept = fs::read(&file).unwrap();
            for content in contents {
                fs::remove_file(&file).unwrap();
                fs::hard_link(secret(content), &file).unwrap();
                assert_eq!(latest_update(dir.path(), RUNTIME), None, "{content}");
            }
            fs::remove_file(&file).unwrap();
            fs::write(&file, kept).unwrap();
        }
        assert_eq!(latest_update(dir.path(), RUNTIME), found());
    }

    /// follows no link, for a file nor for a folder on the way to it
    #[cfg(unix)]
    #[test]
    fn follows_no_link() {
        let name = hex(&bundle());
        let latest = format!("runtimes/{RUNTIME}/latest.json");
        let runtime = format!("runtimes/{RUNTIME}");
        let asset = format!("assets/{name}");
        for part in ["", "assets", &asset, "updates", "updates/u-1", "updates/u-1/manifest.json", "updates/u-1/signature.txt", "runtimes", &runtime, &latest] {
            let dir = folder();
            let root = dir.path().join("mobile-updates");
            fs::create_dir(&root).unwrap();
            for entry in ["assets", "updates", "runtimes"] {
                fs::rename(dir.path().join(entry), root.join(entry)).unwrap();
            }
            let linked = if part.is_empty() { root.clone() } else { root.join(part) };
            let kept = dir.path().join("kept");
            fs::rename(&linked, &kept).unwrap();
            std::os::unix::fs::symlink(&kept, &linked).unwrap();
            if part.is_empty() || part.starts_with("assets") {
                assert!(open_asset(&root, &name).is_none(), "{part}");
            }
            if !part.starts_with("assets") {
                assert_eq!(latest_update(&root, RUNTIME), None, "{part}");
            }
        }
    }

    /// is not fooled by a link or a named pipe put in place once the path was checked
    #[cfg(unix)]
    #[test]
    fn is_not_fooled_once_the_path_was_checked() {
        let dir = folder();
        let file = dir.path().join("assets").join(hex(&bundle()));
        let outside = tempfile::tempdir().unwrap();
        let elsewhere = outside.path().join("copy");
        fs::write(&elsewhere, bundle()).unwrap();
        let link = |file: &Path| std::os::unix::fs::symlink(&elsewhere, file).unwrap();
        let pipe = |file: &Path| assert!(std::process::Command::new("mkfifo").arg(file).status().unwrap().success());
        for swap in [&link as &dyn Fn(&Path), &pipe] {
            let real = fs::canonicalize(&file).unwrap();
            let opened = open_checked(&real, MAX_ASSET_BYTES, || {
                fs::remove_file(&file).unwrap();
                swap(&file);
            });
            assert!(opened.is_none());
            fs::remove_file(&file).unwrap();
            fs::write(&file, bundle()).unwrap();
        }
        // a pipe is no empty asset, and nothing waits for who would write into it
        pipe(&dir.path().join("assets").join(hex(b"")));
        assert!(open_asset(dir.path(), &hex(b"")).is_none());
    }

    /// gives no byte that changed after the check
    #[tokio::test]
    async fn gives_no_byte_that_changed_after_the_check() {
        let dir = folder();
        let name = hex(&bundle());
        let file = dir.path().join("assets").join(&name);
        for changed in [vec![b'k'; bundle().len()], bundle()[..1000].to_vec()] {
            fs::write(&file, bundle()).unwrap();
            let asset = open_asset(dir.path(), &name).unwrap();
            fs::write(&file, &changed).unwrap();
            assert!(joined(asset).await.unwrap_err().to_string().contains("changed"));
        }
    }

    /// refuses a file too big, whatever it holds
    #[test]
    fn refuses_a_file_too_big() {
        let dir = folder();
        put(&dir.path().join("updates/u-1/manifest.json"), format!("{}{}", manifest(), " ".repeat(1024 * 1024)));
        assert_eq!(latest_update(dir.path(), RUNTIME), None);
        let mut zeros = io::repeat(0).take(MAX_ASSET_BYTES + 1);
        let mut digest = Sha256::new();
        let mut block = vec![0; 1 << 20];
        while let Ok(read @ 1..) = zeros.read(&mut block) {
            digest.update(&block[..read]);
        }
        let name: String = digest.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        fs::File::create(dir.path().join("assets").join(&name)).unwrap().set_len(MAX_ASSET_BYTES + 1).unwrap();
        assert!(open_asset(dir.path(), &name).is_none());
    }

    /// serves an asset by its SHA-256, byte for byte, nothing outside the folder
    #[tokio::test]
    async fn serves_an_asset_by_its_hash() {
        let dir = folder();
        let name = hex(&bundle());
        assert_eq!(open_asset(dir.path(), &name).unwrap().size, bundle().len() as u64);
        assert!(served(dir.path(), &name).await == Some(bundle()));
        put(&dir.path().join("assets").join(hex(b"")), b"");
        assert_eq!(served(dir.path(), &hex(b"")).await, Some(Vec::new()), "an empty one");
        for refused in [&"b".repeat(64), "../../etc/passwd", &name.to_uppercase()] {
            assert!(open_asset(dir.path(), refused).is_none(), "{refused}");
        }
    }
}
