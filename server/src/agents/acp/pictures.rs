//! The pictures an agent makes: found in what a call says or in its words, then read, only from its own picture folders.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use agent_client_protocol_schema::v1::{ContentBlock, ToolCallContent, ToolCallUpdateFields, ToolKind};
use base64::Engine;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD};
use fancy_regex::{Captures, Regex};
use serde_json::Value;
use shared::types::{ImageType, ImageUpload};
use tokio::time::Instant;
use url::Url;

use super::calls::inside_folder;
use crate::agents::specs::agents::Images;
use crate::base::json::as_json;
use crate::files::guard::paths::real_path;

/// The largest picture Snowkite takes from an agent, as OpenCode caps its own inputs.
pub const PICTURE_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// The most pictures one run keeps (each call is one image for Codex and OpenCode): the rest is dropped.
pub const PICTURE_MAX_COUNT: usize = 8;

/// How long a picture an agent announced may take to land on disk (OpenCode saves it from a background job).
pub const PICTURE_WAIT: Duration = Duration::from_secs(5 * 60);

/// Where a picture an agent made is: its bytes (an ACP image block, codex-acp's `rawOutput.result`), a file it saved, or the
/// stem of a file it is still saving, whose extension follows the picture's format (OpenCode's background job).
#[derive(Debug, Clone, PartialEq)]
pub enum PictureRef {
    Data(ImageUpload),
    File(PathBuf),
    Stem(String),
}

const PICTURE_EXTENSIONS: [&str; 5] = [".png", ".jpg", ".jpeg", ".webp", ".gif"];

/// The type of a picture by its first bytes; None when it is none the thread shows.
fn picture_type(bytes: &[u8]) -> Option<ImageType> {
    if bytes.starts_with(&[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageType::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageType::Jpeg)
    } else if bytes.starts_with(b"GIF8") {
        Some(ImageType::Gif)
    } else {
        (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP")).then_some(ImageType::Webp)
    }
}

/// `length` bytes at `at`, as one number.
fn number(bytes: &[u8], at: usize, length: usize, big_endian: bool) -> Option<u32> {
    let part = bytes.get(at..at + length)?;
    let add = |sum: u32, byte: &u8| (sum << 8) | u32::from(*byte);
    Some(if big_endian { part.iter().fold(0, add) } else { part.iter().rev().fold(0, add) })
}

/// A picture's width and height in pixels from its header (PNG, JPEG, GIF, WebP); None when they cannot be read.
pub fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    match picture_type(bytes)? {
        ImageType::Png => Some((number(bytes, 16, 4, true)?, number(bytes, 20, 4, true)?)),
        ImageType::Gif => Some((number(bytes, 6, 2, false)?, number(bytes, 8, 2, false)?)),
        ImageType::Webp => webp_size(bytes),
        ImageType::Jpeg => jpeg_size(bytes),
        ImageType::Other(_) => None,
    }
}

fn webp_size(bytes: &[u8]) -> Option<(u32, u32)> {
    match bytes.get(12..16)? {
        b"VP8X" if bytes.len() >= 30 => Some((1 + number(bytes, 24, 3, false)?, 1 + number(bytes, 27, 3, false)?)),
        b"VP8 " if bytes.len() >= 30 => Some((number(bytes, 26, 2, false)? & 0x3fff, number(bytes, 28, 2, false)? & 0x3fff)),
        b"VP8L" => {
            let bits = number(bytes, 21, 4, false)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        _ => None,
    }
}

fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    while at + 9 < bytes.len() {
        if bytes[at] != 0xff {
            return None;
        }
        // the markers that start a frame: C0 to CF but for C4 (tables), C8 (reserved) and CC (arithmetic coding)
        if matches!(bytes[at + 1], 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            return Some((number(bytes, at + 7, 2, true)?, number(bytes, at + 5, 2, true)?));
        }
        at += 2 + number(bytes, at + 2, 2, true)? as usize;
    }
    None
}

/// A picture in base64, typed by its bytes rather than by what the agent says of it; None when it is none.
fn picture_of_base64(data: &str) -> Option<ImageUpload> {
    if (data.len() as u64) * 3 / 4 > PICTURE_MAX_BYTES {
        return None;
    }
    // as Node's Buffer.from: padding or none, bits left over ignored
    const LENIENT: GeneralPurpose =
        GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true));
    let head = LENIENT.decode(data.get(..16).unwrap_or(data)).ok()?;
    Some(ImageUpload { media_type: picture_type(&head)?, data: data.to_owned() })
}

/// What codex-acp 2.16.1 titles a call of Codex's image_gen, of kind `other`.
const CODEX_IMAGE_TITLE: &str = "Image generation";

/// The picture codex-acp 2.16.1 gives back for an image generation, as found on 2026-12-21: an ACP image block or
/// `rawOutput.result` in base64, else `rawOutput.savedPath` and a resource link when Codex kept only a file. Any other call
/// (a file looked at, a screenshot of an MCP tool) gives none.
pub fn codex_pictures(call: &ToolCallUpdateFields) -> Vec<PictureRef> {
    if call.kind != Some(ToolKind::Other) || call.title.as_deref() != Some(CODEX_IMAGE_TITLE) {
        return Vec::new();
    }
    let blocks = || {
        call.content.iter().flatten().filter_map(|each| match each {
            ToolCallContent::Content(content) => Some(&content.content),
            _ => None,
        })
    };
    let mut found: Vec<ImageUpload> = blocks()
        .filter_map(|block| match block {
            ContentBlock::Image(image) if ["image/png", "image/jpeg", "image/gif", "image/webp"].contains(&&*image.mime_type) => picture_of_base64(&image.data),
            _ => None,
        })
        .collect();
    let raw = as_json(call.raw_output.as_ref().unwrap_or(&Value::Null));
    let text = |name: &str| raw.get(name).and_then(Value::as_str).unwrap_or_default();
    if found.is_empty() {
        found.extend(picture_of_base64(text("result")));
    }
    if !found.is_empty() {
        return found.into_iter().map(PictureRef::Data).collect();
    }
    let saved = Some(text("savedPath").to_owned()).filter(|saved| !saved.is_empty()).or_else(|| {
        blocks()
            .filter_map(|block| match block {
                ContentBlock::ResourceLink(link) => Some(file_path(&link.uri)),
                _ => None,
            })
            .find(|file| is_picture_path(file))
    });
    saved.map(PathBuf::from).filter(|saved| saved.has_root()).map(PictureRef::File).into_iter().collect()
}

/// The picture OpenCode 2.6.6's generate_image will save: it starts a background job and names the file's stem in its output
/// ("It will be saved as <stem> with the extension of its real format").
pub fn open_code_pictures(_call: &ToolCallUpdateFields, output: &str) -> Vec<PictureRef> {
    static SAVED: LazyLock<Regex> = LazyLock::new(|| pattern(r"It will be saved as ([^\r\n]+?) with the extension of its real format"));
    let stem = SAVED.captures(output).ok().flatten().and_then(|found| found.get(1)).map(|stem| stem.as_str());
    stem.filter(|stem| Path::new(stem).has_root()).map(|stem| PictureRef::Stem(stem.to_owned())).into_iter().collect()
}

/// The pictures a finished call of an agent's own image tool made (`ofCall` of its spec): Antigravity has none, it only
/// names them in its words (`text_pictures`).
pub fn pictures_of(images: Images, call: &ToolCallUpdateFields, output: &str) -> Vec<PictureRef> {
    match images {
        Images::Codex => codex_pictures(call),
        Images::OpenCode => open_code_pictures(call, output),
        Images::Gemini => Vec::new(),
    }
}

fn pattern(source: &str) -> Regex {
    Regex::new(source).expect("a pattern of this module")
}

/// A file:// URI as the path it names; any other text as it is.
fn file_path(uri: &str) -> String {
    if !uri.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://")) {
        return uri.to_owned();
    }
    let path = Url::parse(uri).ok().and_then(|url| url.to_file_path().ok());
    path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_picture_path(file: &str) -> bool {
    let extension = Path::new(file).extension().map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()));
    extension.is_some_and(|extension| PICTURE_EXTENSIONS.contains(&extension.as_str()))
}

/// A longer path names no file: no system opens it. It also bounds what a line naming a folder again and again can give.
const MAX_PATH_SAID: usize = 4096;

/// Where the characters `break_at` picks are, to find the next one without reading the text again.
fn places(text: &str, break_at: impl Fn(char) -> bool) -> Vec<usize> {
    text.char_indices().filter(|&(_, c)| break_at(c)).map(|(at, _)| at).collect()
}

/// The first of the sorted `places` at or after `from`.
fn next_of(places: &[usize], from: usize) -> Option<usize> {
    places.get(places.partition_point(|&place| place < from)).copied()
}

/// The absolute paths of pictures an agent wrote in its words, bare or as file:// links (Antigravity's image-generator
/// answers with one). A path with spaces is only found under one of `folders`. Never a network path nor a web address.
///
/// The words may be long, and are read on the server's one thread. No pattern here looks around (`(?=`, `(?<!`): such a one
/// backtracks, on a budget a long answer runs out of. What is around a match is looked at by hand.
pub fn text_pictures(text: &str, folders: &[String]) -> Vec<PictureRef> {
    static SCHEME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i:file)://(/[A-Za-z]:|[A-Za-z]:|/)"));
    static EXTENSION: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\.(?:png|jpe?g|webp|gif)"));
    // the link's scheme goes, its path stays: `file:///C:/x` is `C:/x`, `file:///x` is `/x`
    let plain = SCHEME.replace_all(text, |link: &Captures<'_, str>| match &link[1] {
        "/" => " /".to_owned(),
        drive => format!(" {}", drive.trim_start_matches('/')),
    });
    let plain: &str = &plain;
    let in_a_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // where a picture's name ends: its extension, then no more of the word
    let names: Vec<Range<usize>> = EXTENSION.find_iter(plain).filter_map(Result::ok).map(|found| found.range()).filter(|name| !plain[name.end..].starts_with(in_a_word)).collect();
    let name_after = |from: usize| names.get(names.partition_point(|name| name.start < from)).cloned();
    // whether a path from `start` to the end of `name` holds none of `breaks` after `from`
    let whole = |breaks: &[usize], start: usize, from: usize, name: &Range<usize>| name.end - start <= MAX_PATH_SAID && next_of(breaks, from).is_none_or(|at| at >= name.start);
    let mut paths: Vec<&str> = Vec::new();

    // bare: `/…` or `C:\…` up to the first picture's name, no space nor quote nor bracket in between
    let breaks = places(plain, |c| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}') || "\"'`<>()]".contains(c));
    let mut said_until = 0;
    for (start, first) in plain.char_indices() {
        if start < said_until || !(first == '/' || first.is_ascii_alphabetic()) || plain[..start].ends_with(|c: char| in_a_word(c) || ".~/\\%".contains(c)) {
            continue;
        }
        let root = match plain.as_bytes()[start + 1..] {
            [b'/' | b'\\', ..] if first == '/' => continue,
            _ if first == '/' => 1,
            [b':', b'/' | b'\\', ..] => 3,
            _ => continue,
        };
        // at least one character between the root and the extension
        let Some(next) = plain[start + root..].chars().next() else { continue };
        if let Some(name) = name_after(start + root + next.len_utf8()).filter(|name| whole(&breaks, start, start + root, name)) {
            said_until = name.end;
            paths.push(&plain[start..name.end]);
        }
    }

    // under one of the folders, with either slash, spaces included: at each place the text names it
    let breaks = places(plain, |c| "\r\n\"'`<>".contains(c));
    for folder in folders {
        let start = folder.split(['\\', '/']).map(|part| fancy_regex::escape(part).into_owned()).collect::<Vec<_>>().join(r"[\\/]");
        let Ok(under) = Regex::new(&format!(r"(?i){start}[\\/]")) else { continue };
        let mut from = 0;
        while let Ok(Some(found)) = under.find_from_pos(plain, from) {
            from = found.start() + plain[found.start()..].chars().next().map_or(1, char::len_utf8);
            if let Some(name) = name_after(found.end()).filter(|name| whole(&breaks, found.start(), found.end(), name)) {
                paths.push(&plain[found.start()..name.end]);
            }
        }
    }

    let mut seen = HashSet::new();
    paths.into_iter().map(decoded).filter(|file| seen.insert(file.clone())).map(|file| PictureRef::File(PathBuf::from(file))).collect()
}

/// `decodeURIComponent`, the text as it is where that would throw.
fn decoded(text: &str) -> String {
    let mut parts = text.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let Some(byte) = part.get(..2).filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit())).and_then(|hex| u8::from_str_radix(hex, 16).ok()) else {
            return text.to_owned();
        };
        bytes.push(byte);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    String::from_utf8(bytes).unwrap_or_else(|_| text.to_owned())
}

/// Reads a picture file an agent named, only from one of its own picture folders, only a file of at most PICTURE_MAX_BYTES
/// whose bytes are a picture the thread shows: an agent cannot have Snowkite read anything else. The path must be in a folder
/// as written before the disk is touched, and still be once its links are resolved.
pub async fn read_picture(file: &Path, folders: &[PathBuf]) -> Option<ImageUpload> {
    let (file, folders) = (file.to_path_buf(), folders.to_vec());
    tokio::task::spawn_blocking(move || read_now(&file, &folders)).await.ok().flatten()
}

fn read_now(file: &Path, folders: &[PathBuf]) -> Option<ImageUpload> {
    // another computer (//host/share, \\host\share) or a device (\\?\): only looking at it reaches the network on Windows
    let written = file.to_string_lossy();
    if written.chars().take(2).filter(|&c| c == '/' || c == '\\').count() == 2 {
        return None;
    }
    let roots: Vec<PathBuf> = folders.iter().filter_map(|folder| real_path(folder).ok()).collect();
    if !folders.iter().chain(&roots).any(|folder| inside_folder(folder, &written)) {
        return None;
    }
    let real = real_path(file).ok()?;
    if !roots.iter().any(|root| inside_folder(root, &real.to_string_lossy())) {
        return None;
    }
    let bytes = read_opened(&real)?;
    if real_path(file).ok()? != real {
        return None;
    }
    Some(ImageUpload { media_type: picture_type(&bytes)?, data: STANDARD.encode(&bytes) })
}

/// A regular file of at most PICTURE_MAX_BYTES, opened without following a link nor waiting on a pipe, and measured on what
/// was opened.
fn read_opened(file: &Path) -> Option<Vec<u8>> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let opened = options.open(file).ok()?;
    let stats = opened.metadata().ok()?;
    if !stats.is_file() || stats.len() > PICTURE_MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    // one byte more than allowed: a file that grew meanwhile is refused too
    opened.take(PICTURE_MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= PICTURE_MAX_BYTES).then_some(bytes)
}

/// The file a stem became, once its background job saved it, read as `read_picture` does; None once `timeout` passed.
pub async fn wait_for_picture(stem: &str, folders: &[PathBuf], timeout: Duration, every: Duration, stopped: impl Fn() -> bool) -> Option<ImageUpload> {
    let until = Instant::now() + timeout;
    loop {
        for extension in PICTURE_EXTENSIONS {
            if let Some(picture) = read_picture(Path::new(&format!("{stem}{extension}")), folders).await {
                return Some(picture);
            }
        }
        if Instant::now() >= until || stopped() {
            return None;
        }
        tokio::time::sleep(every).await;
    }
}

/// Each picture a run named, read or waited for; the same picture named twice is kept once.
pub async fn resolve_pictures(refs: &[PictureRef], folders: &[PathBuf], timeout: Duration, every: Duration, stopped: impl Fn() -> bool) -> Vec<ImageUpload> {
    let mut pictures: Vec<ImageUpload> = Vec::new();
    for named in refs {
        if pictures.len() >= PICTURE_MAX_COUNT {
            break;
        }
        let picture = match named {
            PictureRef::Data(data) => Some(data.clone()),
            PictureRef::File(file) => read_picture(file, folders).await,
            PictureRef::Stem(stem) => wait_for_picture(stem, folders, timeout, every, &stopped).await,
        };
        if let Some(picture) = picture.filter(|picture| !pictures.iter().any(|each| each.data == picture.data)) {
            pictures.push(picture);
        }
    }
    pictures
}

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;

    use super::*;

    const PNG: &[u8] = &[0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 4, 0xe6, 0, 0, 2, 0x10];
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 11, 8, 0, 0x80, 0x01, 0x00, 3, 0, 0, 0];
    const WEBP: &[u8] = b"RIFF\x10\x00\x00\x00WEBPVP8X\x0a\x00\x00\x00\x00\x00\x00\x00\xff\x03\x00\x3f\x02\x00";
    const GIF: &[u8] = b"GIF89a\x40\x01\xf0\x00\x00\x00\x00\x00\x00\x00";
    const WAVE: &[u8] = b"RIFF\x10\x00\x00\x00WAVEfmt ";

    fn b64(bytes: &[u8]) -> String {
        STANDARD.encode(bytes)
    }

    fn upload(media_type: ImageType, bytes: &[u8]) -> ImageUpload {
        ImageUpload { media_type, data: b64(bytes) }
    }

    fn fields(value: Value) -> ToolCallUpdateFields {
        serde_json::from_value(value).expect("the fields of a call")
    }

    /// A call of Codex's image generation, as codex-acp titles it.
    fn drawn(mut parts: Value) -> Vec<PictureRef> {
        parts["kind"] = json!("other");
        parts["title"] = json!("Image generation");
        codex_pictures(&fields(parts))
    }

    fn data(media_type: ImageType, bytes: &[u8]) -> Vec<PictureRef> {
        vec![PictureRef::Data(upload(media_type, bytes))]
    }

    fn files(paths: &[&str]) -> Vec<PictureRef> {
        paths.iter().map(|path| PictureRef::File(PathBuf::from(path))).collect()
    }

    /// A folder of the agent's pictures and one beside it.
    fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("generated_images");
        let outside = base.path().join("elsewhere");
        fs::create_dir_all(folder.join("thread")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(folder.join("thread/one.png"), PNG).unwrap();
        fs::write(folder.join("thread/notes.png"), "not a picture at all").unwrap();
        fs::write(outside.join("secret.png"), PNG).unwrap();
        (base, folder, outside)
    }

    /// reads codex-acp’s image generation from rawOutput.result, typed by its first bytes
    #[test]
    fn reads_codex_image_generation_from_raw_output_result() {
        assert_eq!(drawn(json!({ "rawOutput": { "status": "completed", "revisedPrompt": "a square", "result": b64(PNG) } })), data(ImageType::Png, PNG));
        assert_eq!(drawn(json!({ "rawOutput": { "result": b64(WEBP) } })), data(ImageType::Webp, WEBP));
    }

    /// reads an ACP image block first, by its bytes whatever type it says
    #[test]
    fn reads_an_acp_image_block_first() {
        let content = json!([{ "type": "content", "content": { "type": "image", "mimeType": "image/png", "data": b64(JPEG) } }]);
        assert_eq!(drawn(json!({ "content": content, "rawOutput": { "result": b64(PNG) } })), data(ImageType::Jpeg, JPEG));
    }

    /// takes the file Codex saved when it kept no base64 (fileId, savedPath or a resource link)
    #[test]
    fn takes_the_file_codex_saved() {
        let saved = "/home/u/.codex/generated_images/t/a.png";
        assert_eq!(drawn(json!({ "rawOutput": { "status": "completed", "fileId": "file_1", "savedPath": saved } })), files(&[saved]));
        let content = json!([{ "type": "content", "content": { "type": "resource_link", "name": "x", "uri": "/home/u/.codex/generated_images/t/b.png" } }]);
        assert_eq!(drawn(json!({ "content": content, "rawOutput": { "fileId": "file_2" } })), files(&["/home/u/.codex/generated_images/t/b.png"]));
    }

    /// takes a picture linked as a file:// URI, and none from a call that only read an image
    #[test]
    fn takes_a_picture_linked_as_a_file_uri() {
        let saved = if cfg!(windows) { r"C:\home\u\.codex\generated_images\t\a b.png" } else { "/home/u/.codex/generated_images/t/a b.png" };
        let uri = url::Url::from_file_path(saved).unwrap().to_string();
        let content = json!([{ "type": "content", "content": { "type": "resource_link", "name": "a", "uri": uri } }]);
        assert_eq!(drawn(json!({ "content": content, "rawOutput": { "fileId": "f" } })), files(&[saved]));
        let read = fields(json!({ "kind": "read", "title": "View Image /a.png", "rawOutput": { "result": b64(PNG) } }));
        assert_eq!(codex_pictures(&read), vec![], "view_image: looked at, not made");
    }

    /// takes the stem OpenCode’s background job saves to
    #[test]
    fn takes_the_stem_opencode_saves_to() {
        let output = "Image job image_1 started in the background with openai/gpt-image-2. It will be saved as /tmp/opencode/images/ses_1/image_abc with the extension of its real format (.png, .jpg); the notice gives the exact path.";
        if cfg!(unix) {
            assert_eq!(open_code_pictures(&fields(json!({})), output), vec![PictureRef::Stem("/tmp/opencode/images/ses_1/image_abc".to_owned())]);
        }
        assert_eq!(open_code_pictures(&fields(json!({})), "It will be saved as images/x with the extension of its real format"), vec![], "only an absolute path");
    }

    /// takes a stem whose folder has a space
    #[cfg(unix)]
    #[test]
    fn takes_a_stem_whose_folder_has_a_space() {
        let found = open_code_pictures(&fields(json!({})), "It will be saved as /tmp/John Doe/images/image_1 with the extension of its real format");
        assert_eq!(found, vec![PictureRef::Stem("/tmp/John Doe/images/image_1".to_owned())]);
    }

    /// takes no picture from a call that is not the image tool: the screenshot of an MCP tool
    #[test]
    fn takes_no_picture_from_a_call_that_is_not_the_image_tool() {
        let content = json!([{ "type": "content", "content": { "type": "image", "mimeType": "image/png", "data": b64(PNG) } }]);
        assert_eq!(codex_pictures(&fields(json!({ "kind": "execute", "title": "playwright: browser_take_screenshot", "content": content }))), vec![]);
        assert_eq!(open_code_pictures(&fields(json!({ "kind": "other", "title": "playwright_browser_take_screenshot", "content": content })), ""), vec![]);
    }

    /// finds nothing in a call that made no picture
    #[test]
    fn finds_nothing_in_a_call_that_made_no_picture() {
        assert_eq!(drawn(json!({ "rawOutput": { "exit_code": 0 } })), vec![]);
        assert_eq!(drawn(json!({ "rawOutput": { "result": b64(WAVE) } })), vec![], "a RIFF that is no WEBP");
        assert_eq!(drawn(json!({ "rawOutput": { "savedPath": "relative.png" } })), vec![], "only an absolute path");
        let mut big = PNG.to_vec();
        big.resize(PNG.len() + PICTURE_MAX_BYTES as usize, 0);
        assert_eq!(drawn(json!({ "rawOutput": { "result": b64(&big) } })), vec![], "no bigger in base64 than as a file");
        assert_eq!(drawn(json!({ "content": [{ "type": "content", "content": { "type": "resource_link", "name": "r", "uri": "/x/readme.md" } }] })), vec![], "only a picture file");
    }

    /// finds the absolute paths of pictures in an agent’s words, once each
    #[test]
    fn finds_the_absolute_paths_of_pictures_in_words() {
        let fox = "/Users/u/.gemini/antigravity-cli/brain/b1/fox_17.jpg";
        let text = format!("Done: {fox} (see {fox}). Not ./local.png nor /etc/passwd");
        assert_eq!(text_pictures(&text, &[]), files(&[fox]));
        assert_eq!(text_pictures("no picture here", &[]), vec![]);
        assert_eq!(
            text_pictures("Image : [carre_bleu.jpg](file:///Users/u/.gemini/antigravity-cli/brain/b2/carre_bleu_1.jpg).", &[]),
            files(&["/Users/u/.gemini/antigravity-cli/brain/b2/carre_bleu_1.jpg"])
        );
        assert_eq!(text_pictures("[x](file:///Users/u/My%20Pictures/a%20b.png)", &[]), files(&["/Users/u/My Pictures/a b.png"]));
        assert_eq!(text_pictures("/tmp/100%.png /tmp/%ff.png", &[]), files(&["/tmp/100%.png", "/tmp/%ff.png"]), "kept as written when it cannot be decoded");
        assert_eq!(
            text_pictures("[x](file:///C:/Users/u/.gemini/antigravity-cli/brain/b/fox.jpg)", &[]),
            files(&["C:/Users/u/.gemini/antigravity-cli/brain/b/fox.jpg"]),
            "a Windows file:// link"
        );
        assert_eq!(
            text_pictures(r"Saved: C:\Users\u\.gemini\antigravity-cli\brain\b\fox.png", &[]),
            files(&[r"C:\Users\u\.gemini\antigravity-cli\brain\b\fox.png"]),
            "a bare Windows path"
        );
        // a drive is one of the 26 letters: the long s is not one, as today
        assert_eq!(text_pictures("/pfile://\u{17f}:.jpeg", &[]), files(&["/pfile://\u{17f}:.jpeg"]));
    }

    /// never takes a web address nor another computer for a file
    #[test]
    fn never_takes_a_web_address_nor_another_computer_for_a_file() {
        assert_eq!(text_pictures("See https://evil.example/share/a.png, file://evil.example/s/a.png, //evil.example/s/a.png and file:////evil.example/s/a.png", &[]), vec![]);
    }

    /// An agent's answer may be long: nothing is lost in it, and it does not hold the server's one thread.
    #[test]
    fn reads_a_long_answer_whole_and_quickly() {
        let folder = "/home/u/brain".to_owned();
        let picture = "/home/u/brain/b/fox.png";
        let said = format!(" saved at {picture} done");
        let folders = std::slice::from_ref(&folder);
        let started = std::time::Instant::now();
        for (name, before) in [
            ("words", "word ".repeat(400_000)),
            ("one word", "a".repeat(2_000_000)),
            ("a blob starting with a slash", format!("/{}", "a".repeat(2_000_000))),
            ("slashes", "/a".repeat(100_000)),
            ("links", "file:/ file:// ".repeat(100_000)),
            ("words after the folder", format!("{folder}/{}", "a ".repeat(500_000))),
        ] {
            let found = text_pictures(&(before + &said), folders);
            assert!(found.contains(&PictureRef::File(PathBuf::from(picture))), "{name}: {} found", found.len());
        }
        // the folder named again and again on one line: what is too long to be a file's path is left aside
        for times in [1_000, 50_000] {
            let found = text_pictures(&(format!("{folder}/x ").repeat(times) + &said), folders);
            assert!(found.contains(&PictureRef::File(PathBuf::from(picture))), "{times} times");
            assert!(found.len() < 500 && found.iter().all(|each| matches!(each, PictureRef::File(file) if file.as_os_str().len() <= 4096)), "{times} times: {}", found.len());
        }
        // many different pictures, each kept once
        let many: String = (0..100_000).map(|index| format!("/p/{index}.png /p/{index}.png ")).collect();
        assert_eq!(text_pictures(&many, &[]).len(), 100_000);
        let output = "x".repeat(2_000_000) + " It will be saved as /tmp/i/image_1 with the extension of its real format";
        assert_eq!(open_code_pictures(&ToolCallUpdateFields::new(), &output).len(), usize::from(cfg!(unix)) + usize::from(cfg!(windows)));
        assert!(started.elapsed() < Duration::from_secs(30), "{:?}", started.elapsed());
    }

    /// finds a path with spaces under one of the agent’s folders, with either slash
    #[test]
    fn finds_a_path_with_spaces_under_a_folder() {
        assert_eq!(text_pictures("Saved to /home/John Doe/brain/b/a fox.jpg.", &["/home/John Doe/brain".to_owned()]), files(&["/home/John Doe/brain/b/a fox.jpg"]));
        assert_eq!(text_pictures(r"Saved to C:\Users\John Doe\brain\b\fox.png", &[r"C:\Users\John Doe\brain".to_owned()]), files(&[r"C:\Users\John Doe\brain\b\fox.png"]));
    }

    /// refuses a network path, and one written outside the folders even when a link leads it inside
    #[cfg(unix)]
    #[tokio::test]
    async fn refuses_a_network_path() {
        let (_base, folder, outside) = folders();
        let file = folder.join("thread/one.png");
        let network = PathBuf::from(format!("/{}", file.display()));
        assert_eq!(read_picture(&network, std::slice::from_ref(&folder)).await, None, "a path that starts with // names another computer under Windows");
        let way = outside.join("way.png");
        std::os::unix::fs::symlink(&file, &way).unwrap();
        assert_eq!(read_picture(&way, &[folder]).await, None);
    }

    /// reads through its folder’s real path when the agent names that one
    #[cfg(unix)]
    #[tokio::test]
    async fn reads_through_the_real_path_of_its_folder() {
        let (base, folder, _) = folders();
        let alias = base.path().join("alias");
        std::os::unix::fs::symlink(&folder, &alias).unwrap();
        let real = folder.canonicalize().unwrap().join("thread/one.png");
        assert!(read_picture(&real, &[alias]).await.is_some());
    }

    /// does not wait on a named pipe
    #[cfg(unix)]
    #[tokio::test]
    async fn does_not_wait_on_a_named_pipe() {
        let (_base, folder, _) = folders();
        let pipe = folder.join("thread/pipe.png");
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
        let read = tokio::time::timeout(Duration::from_secs(1), read_picture(&pipe, &[folder])).await;
        assert_eq!(read.expect("it does not wait for a writer"), None);
    }

    /// reads a picture inside one of the agent’s folders
    #[tokio::test]
    async fn reads_a_picture_inside_a_folder() {
        let (_base, folder, _) = folders();
        let file = folder.join("thread").join("one.png");
        assert_eq!(read_picture(&file, &[folder]).await, Some(upload(ImageType::Png, PNG)));
    }

    /// refuses a file outside the folders, through a link too, a file that is no picture, or one too big
    #[tokio::test]
    async fn refuses_a_file_outside_the_folders() {
        let (_base, folder, outside) = folders();
        let thread = folder.join("thread");
        let inside = std::slice::from_ref(&folder);
        assert_eq!(read_picture(&outside.join("secret.png"), inside).await, None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("secret.png"), thread.join("link.png")).unwrap();
            assert_eq!(read_picture(&thread.join("link.png"), inside).await, None, "a link out of the folder");
        }
        assert_eq!(read_picture(&thread.join("..").join("..").join("elsewhere").join("secret.png"), inside).await, None);
        assert_eq!(read_picture(&thread.join("notes.png"), inside).await, None, "its bytes are what count");
        assert_eq!(read_picture(&thread.join("missing.png"), inside).await, None);
        assert_eq!(read_picture(&thread.join("one.png"), &[]).await, None, "no folder, no read");
        let big = thread.join("big.png");
        let mut bytes = PNG.to_vec();
        bytes.resize(PNG.len() + PICTURE_MAX_BYTES as usize, 0);
        fs::write(&big, bytes).unwrap();
        assert_eq!(read_picture(&big, inside).await, None);
    }

    /// waits for the file a background job saves under its stem, with the extension of its format
    #[tokio::test]
    async fn waits_for_the_file_of_a_stem() {
        let (_base, folder, _) = folders();
        let stem = folder.join("thread").join("image_late").to_string_lossy().into_owned();
        let file = format!("{stem}.jpg");
        let late = async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            fs::write(file, JPEG).unwrap();
        };
        let waited = wait_for_picture(&stem, std::slice::from_ref(&folder), Duration::from_secs(2), Duration::from_millis(10), || false);
        assert_eq!(tokio::join!(waited, late).0, Some(upload(ImageType::Jpeg, JPEG)));
    }

    /// gives up after its time, or once the run is stopped
    #[tokio::test]
    async fn gives_up_after_its_time_or_once_stopped() {
        let (_base, folder, _) = folders();
        let never = folder.join("thread").join("never").to_string_lossy().into_owned();
        let folders = [folder];
        assert_eq!(wait_for_picture(&never, &folders, Duration::from_millis(30), Duration::from_millis(10), || false).await, None);
        let stopped = wait_for_picture(&never, &folders, Duration::from_secs(60), Duration::from_millis(10), || true);
        assert_eq!(tokio::time::timeout(Duration::from_secs(5), stopped).await.expect("it stops at once"), None);
    }

    /// keeps no more than PICTURE_MAX_COUNT pictures from one run
    #[tokio::test]
    async fn keeps_no_more_than_the_most_pictures() {
        let many: Vec<_> = (0..PICTURE_MAX_COUNT + 3).map(|index| PictureRef::Data(upload(ImageType::Png, &[PNG, &[index as u8]].concat()))).collect();
        let found = resolve_pictures(&many, &[], Duration::ZERO, Duration::ZERO, || false).await;
        assert_eq!(found.len(), PICTURE_MAX_COUNT);
    }

    /// keeps each picture once, whatever way it was named
    #[tokio::test]
    async fn keeps_each_picture_once() {
        let (_base, folder, outside) = folders();
        let refs = [PictureRef::Data(upload(ImageType::Png, PNG)), PictureRef::File(folder.join("thread").join("one.png")), PictureRef::File(outside.join("secret.png"))];
        let found = resolve_pictures(&refs, &[folder], Duration::ZERO, Duration::ZERO, || false).await;
        assert_eq!(found, vec![upload(ImageType::Png, PNG)]);
    }

    /// reads the width and height of a PNG, a JPEG, a WebP and a GIF
    #[test]
    fn reads_the_width_and_height_of_a_picture() {
        assert_eq!(picture_size(PNG), Some((1254, 528)));
        assert_eq!(picture_size(JPEG), Some((256, 128)));
        assert_eq!(picture_size(WEBP), Some((1024, 576)));
        assert_eq!(picture_size(GIF), Some((320, 240)));
        assert_eq!(picture_size(WAVE), None);
        assert_eq!(picture_size(&PNG[..20]), None);
    }
}
