//! Images the user sends with a message (pasted or dropped screenshots), and the files a session's Claude sends the user
//! (its SendUserFile tool): stored once in OFFICE_DIR/attachments, named by their content, so the thread can show them
//! again even once the original changed. Served under /attachments/ to paired browsers only.

use crate::base::stored_file::make_private;
use crate::base::text::hex;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use base64::Engine;
use base64::alphabet;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use fancy_regex::Regex;
use sha2::{Digest, Sha256};
use shared::types::{ImageType, ImageUpload};

use super::paths::resolve_inside;
use super::uploads::{age_ms, set_modified};
use super::{Half, is_kept, keep_once, read_regular};
use crate::base::json::{self, Json};
#[cfg(test)]
use crate::base::now_ms;

/// None for a type that is no picture of a message.
pub fn image_extension(kind: &ImageType) -> Option<&'static str> {
    match kind {
        ImageType::Png => Some("png"),
        ImageType::Jpeg => Some("jpg"),
        ImageType::Gif => Some("gif"),
        ImageType::Webp => Some("webp"),
        ImageType::Other(_) => None,
    }
}

/// Shown in the page as pictures (an SVG under a sandbox); anything else but a page is only offered for download.
pub const SHOWN_EXTENSIONS: [&str; 5] = ["png", "jpg", "gif", "webp", "svg"];
/// Played in the page, from the thread (anything the browser cannot play is still offered for download).
pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "webm", "mov"];
/// A file a session sends is kept up to this size (a video is often tens of MB); a bigger one is only named in the thread.
const MAX_SENT_BYTES: u64 = 200 * 1024 * 1024;
/// A file stored this recently is kept even when no log names it yet: its message may be on its way.
pub const SWEEP_GRACE_MS: i64 = 60 * 60 * 1000;
pub static ATTACHMENT_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9a-f]{64}\.[a-z0-9]{1,8}").expect("a fixed pattern"));
const BUNDLE_EXTENSION: &str = "bundle";

fn is_extension(extension: &str) -> bool {
    (1..=8).contains(&extension.len()) && extension.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// A stored file's name: its SHA-256 and its extension (a file without one gets "bin").
pub fn is_attachment_name(name: &str) -> bool {
    name.split_once('.').is_some_and(|(hash, extension)| hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) && is_extension(extension))
}

pub fn attachments_folder(data_dir: &Path) -> PathBuf {
    data_dir.join("attachments")
}

pub(super) fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// `Buffer.from(data, 'base64')`: both alphabets, what is in neither skipped, the end at the first "=", padded or not.
fn decode_base64(data: &str) -> Vec<u8> {
    let engine =
        GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::RequireNone).with_decode_allow_trailing_bits(true));
    let mut kept: Vec<u8> = data
        .bytes()
        .take_while(|byte| *byte != b'=')
        .filter_map(|byte| match byte {
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            byte => (byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/').then_some(byte),
        })
        .collect();
    // a last lone character gives no byte
    if kept.len() % 4 == 1 {
        kept.pop();
    }
    engine.decode(kept).expect("only the characters of base64 are left")
}

/// Writes an image (once: the same picture sent twice is the same file) and returns its name.
pub fn save_attachment(folder: &Path, image: &ImageUpload) -> io::Result<String> {
    let bytes = decode_base64(&image.data);
    let extension = image_extension(&image.media_type).ok_or_else(|| io::Error::other("this is no picture"))?;
    let name = format!("{}.{extension}", sha256_hex(&bytes));
    if keep_once(folder, &name, &bytes)? {
        set_modified(&folder.join(&name), SystemTime::now())?;
    }
    Ok(name)
}

/// A picture kept under `name`, as it was sent; None when the name is not one of ours or the file is gone.
pub fn kept_image(folder: &Path, name: &str) -> Option<ImageUpload> {
    let extension = name.rsplit('.').next()?;
    let kind = [ImageType::Png, ImageType::Jpeg, ImageType::Gif, ImageType::Webp].into_iter().find(|kind| image_extension(kind) == Some(extension))?;
    if !is_attachment_name(name) {
        return None;
    }
    let data = base64::engine::general_purpose::STANDARD.encode(fs::read(folder.join(name)).ok()?);
    Some(ImageUpload { media_type: kind, data })
}

fn store_copy(folder: &Path, source: &Path) -> io::Result<Option<String>> {
    let info = fs::metadata(source)?;
    if !info.is_file() || info.len() > MAX_SENT_BYTES {
        return Ok(None);
    }
    let said = source.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    let extension = match said.as_str() {
        "jpeg" => "jpg",
        "htm" => "html",
        other if is_extension(other) => other,
        _ => "bin",
    };
    make_private(folder)?;
    let (half, mut copy) = Half::new(folder)?;
    let mut read = File::open(source)?;
    let mut hash = Sha256::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let count = read.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        hash.update(&chunk[..count]);
        copy.write_all(&chunk[..count])?;
    }
    drop(copy);
    let name = format!("{}.{extension}", hex(&hash.finalize()));
    let file = folder.join(&name);
    if !is_kept(&file) {
        fs::rename(&half.path, file)?;
    }
    Ok(Some(name))
}

/// Keeps a copy of a file a session sent; returns its stored name, or None when it cannot be read or is too big.
pub async fn copy_attachment(folder: &Path, source: &Path) -> Option<String> {
    let (folder, source) = (folder.to_owned(), source.to_owned());
    tokio::task::spawn_blocking(move || store_copy(&folder, &source).ok().flatten()).await.ok().flatten()
}

/// A published page with the files it loads (its own files and uploaded assets, by the path the page names them with,
/// "_blob/<id>" for an asset), all stored. Served under /pages/<bundle>/.
#[derive(Debug, Clone, PartialEq)]
pub struct PageBundle {
    pub page: String,
    pub files: Json,
}

/// Stores a page's files and the bundle naming them; returns the bundle's stored name, or None when no file could be read
/// or the bundle could not be written.
pub async fn bundle_page(folder: &Path, page: &str, sources: &[(String, PathBuf)]) -> Option<String> {
    let mut files = Json::new();
    for (published, source) in sources {
        if let Some(stored) = copy_attachment(folder, source).await {
            files.insert(published.clone(), stored.into());
        }
    }
    if files.is_empty() {
        return None;
    }
    // written as the old server writes it, so that the same page has the same name
    let bytes = format!("{{\"page\":{},\"files\":{}}}", json::stringify(&page), json::stringify(&files));
    let name = format!("{}.{BUNDLE_EXTENSION}", sha256_hex(bytes.as_bytes()));
    keep_once(folder, &name, bytes.as_bytes()).ok()?;
    Some(name)
}

pub fn read_bundle(folder: &Path, hash: &str) -> Option<PageBundle> {
    let file = resolve_inside(folder, &format!("{hash}.{BUNDLE_EXTENSION}"))?;
    let bundle = json::parse(&read_regular(&file)?)?;
    Some(PageBundle { page: bundle["page"].as_str()?.to_owned(), files: bundle["files"].as_object()?.clone() })
}

/// What is not there holds nothing; any other failure stops the sweep, which would otherwise take for unnamed what it
/// could not read.
fn unless_missing<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn scan_log(file: File, patterns: &[&Regex], named: &mut [HashSet<String>]) -> io::Result<()> {
    let mut log = BufReader::new(file);
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line)? > 0 {
        let text = String::from_utf8_lossy(&line);
        for (pattern, found) in patterns.iter().zip(named.iter_mut()) {
            for captures in pattern.captures_iter(&*text) {
                let captures = captures.map_err(io::Error::other)?;
                // the name is the first group when there is one
                found.extend(captures.get(1).or_else(|| captures.get(0)).map(|name| name.as_str().to_owned()));
            }
        }
        line.clear();
    }
    Ok(())
}

/// Everything the session logs hold that matches each of `patterns`. The logs are read as text: a stored name is
/// distinctive enough to be found wherever an event holds it.
pub async fn named_in_logs(logs_dir: &Path, patterns: &[&'static Regex]) -> io::Result<Vec<HashSet<String>>> {
    named_in_logs_and(logs_dir, patterns, &[]).await
}

/// `named_in_logs`, and what the files `beside` the logs name too (what waits in a pipeline for an agent not started).
pub async fn named_in_logs_and(logs_dir: &Path, patterns: &[&'static Regex], beside: &[PathBuf]) -> io::Result<Vec<HashSet<String>>> {
    let (logs_dir, patterns, beside) = (logs_dir.to_owned(), patterns.to_vec(), beside.to_vec());
    tokio::task::spawn_blocking(move || {
        let mut named = vec![HashSet::new(); patterns.len()];
        // "off": where the thread of a switched off session waits
        for folder in [logs_dir.clone(), logs_dir.join("off")] {
            let Some(logs) = unless_missing(fs::read_dir(&folder))? else { continue };
            for log in logs {
                let log = log?.path();
                if !log.to_string_lossy().ends_with(".jsonl") {
                    continue;
                }
                if let Some(file) = unless_missing(File::open(&log))? {
                    scan_log(file, &patterns, &mut named)?;
                }
            }
        }
        for other in beside {
            if let Some(file) = unless_missing(File::open(&other))? {
                scan_log(file, &patterns, &mut named)?;
            }
        }
        Ok(named)
    })
    .await
    .map_err(io::Error::other)?
}

/// Removes the stored files no session log names any more (their sessions were forgotten), nor `shown`; returns how many.
pub async fn sweep_attachments(folder: &Path, named: &HashSet<String>, now: i64, shown: &HashSet<String>) -> io::Result<usize> {
    let folder = folder.to_owned();
    let mut kept: HashSet<String> = named.union(shown).cloned().collect();
    tokio::task::spawn_blocking(move || {
        let Ok(entries) = fs::read_dir(&folder) else { return Ok(0) };
        let stored: Vec<String> = entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).filter(|name| is_attachment_name(name)).collect();
        // a page's files are named by its bundle only
        let bundles: Vec<String> = kept.iter().filter(|name| name.ends_with(".bundle") && is_attachment_name(name)).cloned().collect();
        for bundle in bundles {
            let Some(content) = unless_missing(fs::read(folder.join(bundle)))? else { continue };
            for found in ATTACHMENT_PATTERN.find_iter(&*String::from_utf8_lossy(&content)) {
                kept.insert(found.map_err(io::Error::other)?.as_str().to_owned());
            }
        }
        let mut removed = 0;
        for name in stored.iter().filter(|name| !kept.contains(*name)) {
            let file = folder.join(name);
            if age_ms(&file, now)? < SWEEP_GRACE_MS {
                continue;
            }
            fs::remove_file(&file)?;
            removed += 1;
        }
        Ok(removed)
    })
    .await
    .map_err(io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::guard::paths::tests::{link, put, temporary};
    use crate::files::guard::uploads::UPLOAD_PATTERN;
    use crate::files::guard::uploads::tests::age;
    use std::fs;

    const HOUR: i64 = 60 * 60 * 1000;

    async fn named(logs: &Path) -> HashSet<String> {
        named_in_logs(logs, &[&ATTACHMENT_PATTERN]).await.unwrap().remove(0)
    }

    fn names(folder: &Path) -> Vec<String> {
        fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    }

    fn png(letter: &str) -> String {
        format!("{}.png", letter.repeat(64))
    }

    /// keeps a copy of a file a session sent, named by its content, once
    #[tokio::test]
    async fn keeps_a_copy_named_by_its_content() {
        let (_base, base) = temporary();
        let (source, folder) = (base.join("Shot.JPEG"), base.join("kept"));
        put(&source, "picture");
        let name = copy_attachment(&folder, &source).await.unwrap();
        assert!(is_attachment_name(&name) && name.ends_with(".jpg"), "{name}");
        assert_eq!(copy_attachment(&folder, &source).await.as_ref(), Some(&name), "the same file twice is the same copy");
        put(&source, "changed");
        assert_eq!(fs::read_to_string(folder.join(&name)).unwrap(), "picture", "the copy stays as it was sent");
        for (file, extension) in [("notes", ".bin"), ("page.HTM", ".html"), ("x.tar-gz", ".bin"), (".env", ".bin")] {
            put(base.join(file), file);
            assert!(copy_attachment(&folder, &base.join(file)).await.unwrap().ends_with(extension), "{file}");
        }
        assert_eq!(copy_attachment(&folder, &base.join("missing.png")).await, None);
        assert_eq!(copy_attachment(&folder, &base).await, None, "not a folder");
        assert!(names(&folder).iter().all(|name| is_attachment_name(name)), "no copy left half-way");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode(&folder), mode(&folder.join(&name))), (0o700, 0o600));
        }
    }

    /// names a large file by the hash of its whole content
    #[tokio::test]
    async fn names_a_large_file_by_its_whole_content() {
        let (_base, base) = temporary();
        let bytes = vec![1u8; 3 * 1024 * 1024 + 7];
        fs::write(base.join("clip.mp4"), &bytes).unwrap();
        let name = copy_attachment(&base.join("large"), &base.join("clip.mp4")).await.unwrap();
        assert_eq!(name, format!("{}.mp4", sha256_hex(&bytes)));
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn keeps_a_picture_sent_in_base64_once() {
        let (_base, folder) = temporary();
        let upload = |data: &str| ImageUpload { media_type: ImageType::Jpeg, data: data.to_owned() };
        let name = save_attachment(&folder, &upload("cGljdHVyZQ==")).unwrap();
        assert_eq!(name, format!("{}.jpg", sha256_hex(b"picture")));
        // as Buffer.from reads it: no padding, white space, the alphabet of addresses
        for data in ["cGljdHVyZQ", "cGlj\ndHVy ZQ==", "cGljdHVyZQ=="] {
            assert_eq!(save_attachment(&folder, &upload(data)).unwrap(), name, "{data:?}");
        }
        assert_eq!(decode_base64("-_8"), [0xfb, 0xff]);
        assert_eq!(decode_base64("QUJD="), b"ABC");
        assert_eq!(decode_base64("Q"), b"");
        assert_eq!(names(&folder), [name]);
    }

    /// bundles a page with the files it loads, by the path the page names them with
    #[tokio::test]
    async fn bundles_a_page_with_its_files() {
        let (_base, base) = temporary();
        let folder = base.join("bundled");
        put(base.join("cover.png"), "cover");
        let page = format!("{}.html", "d".repeat(64));
        let sources = [("img/cover.png".to_owned(), base.join("cover.png")), ("_blob/0a1b".to_owned(), base.join("missing.jpg"))];
        let bundle = bundle_page(&folder, &page, &sources).await.unwrap();
        assert!(bundle.ends_with(".bundle") && is_attachment_name(&bundle), "{bundle}");
        let read = read_bundle(&folder, &bundle[..64]).unwrap();
        assert_eq!(read.page, page);
        assert_eq!(read.files.keys().collect::<Vec<_>>(), ["img/cover.png"], "a file that cannot be read is left out");
        let cover = read.files["img/cover.png"].as_str().unwrap();
        assert_eq!(fs::read_to_string(folder.join(cover)).unwrap(), "cover");
        // the same bytes as the old server writes, so the same name
        assert_eq!(fs::read_to_string(folder.join(&bundle)).unwrap(), format!("{{\"page\":\"{page}\",\"files\":{{\"img/cover.png\":\"{cover}\"}}}}"));
        assert_eq!(bundle_page(&folder, "page.html", &sources[1..]).await, None, "no file, no bundle");
        assert_eq!(read_bundle(&folder, &"e".repeat(64)), None);
    }

    #[test]
    fn refuses_a_bundle_that_is_none_or_leads_outside() {
        let (_base, base) = temporary();
        let folder = base.join("attachments");
        let good = r#"{"page":"p.html","files":{}}"#;
        put(folder.join("real.bundle"), good);
        put(folder.join("bad.bundle"), r#"{"page":1,"files":{}}"#);
        put(base.join("outside.bundle"), good);
        link(base.join("outside.bundle"), folder.join("leak.bundle"));
        assert!(read_bundle(&folder, "real").is_some());
        for hash in ["bad", "leak", "../outside"] {
            assert_eq!(read_bundle(&folder, hash), None, "{hash}");
        }
    }

    /// removes the stored files no log names any more, but not the ones just stored
    #[tokio::test]
    async fn removes_the_stored_files_no_log_names() {
        let (_base, base) = temporary();
        let (folder, logs) = (base.join("swept"), base.join("logs"));
        let [kept, forgotten, fresh] = ["a", "b", "c"].map(png);
        for name in [&kept, &forgotten, &fresh] {
            put(folder.join(name), name);
        }
        put(folder.join("notes.txt"), "not ours");
        for name in [&kept, &forgotten, &"notes.txt".to_owned()] {
            age(&folder.join(name), 2 * HOUR);
        }
        put(logs.join("s1.jsonl"), &format!("{}\n", serde_json::json!({ "seq": 1, "at": 1, "ev": { "k": "start", "text": "look", "images": [kept] } })));
        let none = HashSet::new();
        assert_eq!(sweep_attachments(&folder, &named(&logs).await, now_ms(), &none).await.unwrap(), 1);
        assert_eq!([&kept, &forgotten, &fresh, &"notes.txt".to_owned()].map(|name| folder.join(name).exists()), [true, false, true, true]);
        put(base.join("shot.png"), "shot");
        let bundle = bundle_page(&folder, &kept, &[("shot.png".to_owned(), base.join("shot.png"))]).await.unwrap();
        let shot = read_bundle(&folder, &bundle[..64]).unwrap().files["shot.png"].as_str().unwrap().to_owned();
        for name in [&bundle, &shot] {
            age(&folder.join(name), 2 * HOUR);
        }
        put(logs.join("s2.jsonl"), &format!("{}\n", serde_json::json!({ "seq": 1, "at": 1, "ev": { "k": "artifact", "bundle": bundle } })));
        assert_eq!(sweep_attachments(&folder, &named(&logs).await, now_ms(), &none).await.unwrap(), 0, "the files a kept bundle names are kept");
        assert_eq!(sweep_attachments(&base.join("none"), &named(&logs).await, now_ms(), &none).await.unwrap(), 0, "no folder yet");
    }

    /// keeps the pictures still shown, which no log names (the last screenshot in the user’s Chrome)
    #[tokio::test]
    async fn keeps_the_pictures_still_shown() {
        let (_base, base) = temporary();
        let (folder, logs) = (base.join("shown"), base.join("logs-shown"));
        let shown = format!("{}.jpg", "d".repeat(64));
        put(folder.join(&shown), "shot");
        fs::create_dir(&logs).unwrap();
        age(&folder.join(&shown), 2 * HOUR);
        let kept = HashSet::from([shown]);
        assert_eq!(sweep_attachments(&folder, &named(&logs).await, now_ms(), &kept).await.unwrap(), 0);
        assert_eq!(sweep_attachments(&folder, &named(&logs).await, now_ms(), &HashSet::new()).await.unwrap(), 1, "gone once nothing shows it");
    }

    /// finds the names of every kind in one pass over the logs, the switched off ones included, line by line
    #[tokio::test]
    async fn finds_the_names_of_every_kind() {
        let (_base, logs) = temporary();
        let picture = png("e");
        let upload = format!("{}/report.pdf", "f".repeat(16));
        let long = "x".repeat(300 * 1024);
        // a byte that is no UTF-8 does not hide the rest
        fs::write(logs.join("s1.jsonl"), [b"\xff ".as_slice(), format!("{long} {picture}\n").as_bytes()].concat()).unwrap();
        put(logs.join("off/c1.jsonl"), &format!("{}\n", serde_json::json!({ "seq": 1, "at": 1, "ev": { "k": "start", "text": "", "files": [{ "id": upload }] } })));
        put(logs.join("notes.txt"), &png("9"));
        let found = named_in_logs(&logs, &[&ATTACHMENT_PATTERN, &UPLOAD_PATTERN]).await.unwrap();
        assert_eq!(found, [HashSet::from([picture]), HashSet::from(["f".repeat(16)])]);
    }

    /// A sweep that cannot read a log would take every file it names: it must stop instead.
    #[tokio::test]
    async fn stops_on_a_log_it_cannot_read() {
        let (_base, base) = temporary();
        assert_eq!(named(&base.join("gone")).await, HashSet::new());
        fs::create_dir_all(base.join("logs/s1.jsonl")).unwrap();
        assert!(named_in_logs(&base.join("logs"), &[&ATTACHMENT_PATTERN]).await.is_err());
        put(base.join("file"), "not a folder of logs");
        assert!(named_in_logs(&base.join("file"), &[&ATTACHMENT_PATTERN]).await.is_err());
    }

    /// finds the names a file beside the logs holds too: what waits in a pipeline for an agent not started
    #[tokio::test]
    async fn finds_the_names_a_file_beside_the_logs_holds_too() {
        let base = tempfile::tempdir().unwrap();
        let (logs, teams) = (base.path().join("logs"), base.path().join("teams.json"));
        fs::create_dir(&logs).unwrap();
        let (picture, upload) = ("1".repeat(64), "2".repeat(16));
        fs::write(&teams, format!(r#"{{"images":["{picture}.png"],"uploads":[{{"id":"{upload}/a.csv"}}]}}"#)).unwrap();
        let named = named_in_logs_and(&logs, &[&ATTACHMENT_PATTERN, &UPLOAD_PATTERN], &[teams, base.path().join("missing.json")]).await.unwrap();
        assert_eq!(named[0].iter().collect::<Vec<_>>(), [&format!("{picture}.png")]);
        assert!(named[1].contains(&upload));
    }

    /// gives a kept picture back as it was sent, and nothing for another name
    #[test]
    fn gives_a_kept_picture_back() {
        let folder = tempfile::tempdir().unwrap();
        let image = ImageUpload { media_type: ImageType::from("image/png"), data: "aGVsbG8=".to_owned() };
        let name = save_attachment(folder.path(), &image).unwrap();
        assert_eq!(kept_image(folder.path(), &name), Some(image));
        assert_eq!(kept_image(folder.path(), "../secret.png"), None);
        assert_eq!(kept_image(folder.path(), &format!("{}.png", "0".repeat(64))), None);
    }
}
