//! The page and its files.

use crate::dictation::{Dictates, HearError};
use shared::accounts::proof::{client_of_answer, proof_of_answer, proof_request};
use shared::types::DictationModel;
use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
#[cfg(unix)]
use sha2::Digest as _;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::*;
use crate::files::guard::paths::resolve_inside;
use crate::messengers::telegram::voice::VoiceError;
use crate::web::http::sides::Mods;
use crate::web::security::{allow_phone, proof};

/// SHA-256 of "var bundle;"
const BUNDLE_HASH: &str = "0226424c7e848f689cae38e05ecdffe0a8d8333a62533ee54698a0b3fdc952ce";

fn attachment(letter: char, extension: &str) -> String {
    format!("{}.{extension}", letter.to_string().repeat(64))
}

struct Ventes {
    kit: PathBuf,
    folder: PathBuf,
    port: u16,
}

impl Mods for Ventes {
    fn kit_dir(&self) -> PathBuf {
        self.kit.clone()
    }
    fn port(&self) -> u16 {
        self.port
    }
    fn key(&self, id: &str) -> Secret {
        Secret::from(format!("key-of-{id}"))
    }
    fn file(&self, id: &str, relative: &str) -> Option<PathBuf> {
        (id == "ventes").then(|| resolve_inside(&self.folder, if relative.is_empty() { "index.html" } else { relative })).flatten()
    }
}

/// The folders as the old server's tests fill them.
fn filled(options: &mut Options, base: &Path, ports: [u16; 3]) {
    put(base.join("secret.txt"), "top secret");
    link(base.join("secret.txt"), base.join("dist/leak.txt"));
    put(base.join("dist/logo.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    put(base.join("sounds/error.wav"), "RIFF");
    link(base.join("secret.txt"), base.join("sounds/leak.wav"));
    let attachments = base.join("attachments");
    put(attachments.join(attachment('a', "png")), "PNG");
    put(attachments.join(attachment('b', "html")), "<script>alert(1)</script>");
    put(attachments.join(attachment('f', "html")), "<img src=\"/_blob/0a1b\"><img src=\"img/cover.png\">");
    let bundle = serde_json::json!({ "page": attachment('f', "html"), "files": { "_blob/0a1b": attachment('a', "png"), "img/cover.png": attachment('a', "png"), "away.txt": "../secret.txt" } });
    put(attachments.join(attachment('9', "bundle")), &bundle.to_string());
    put(attachments.join(attachment('d', "mp4")), "0123456789");
    put(attachments.join(attachment('e', "md")), "# Énigmes\n<script>alert(1)</script>");
    put(attachments.join(attachment('c', "svg")), "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>");
    put(base.join("mod-kit/kit.css"), "body{}");
    put(base.join("mods/ventes/index.html"), "<!doctype html><p>ventes</p>");
    put(base.join("mods/ventes/data/today.json"), "[]");
    let updates = base.join("mobile-updates");
    put(updates.join("updates/u-1/manifest.json"), "{\"id\":\"u-1\",\"runtimeVersion\":\"rt-1\"}");
    put(updates.join("updates/u-1/signature.txt"), &format!("{}==", "A".repeat(342)));
    put(updates.join("runtimes/rt-1/latest.json"), "{\"id\":\"u-1\"}");
    put(updates.join("assets").join(BUNDLE_HASH), "var bundle;");
    options.mobile_updates_dir = Some(updates);
    let dist = base.join("dist");
    options.session_file = Some(Box::new(move |session, relative, _| (session == "s1").then(|| resolve_inside(&dist, relative)).flatten()));
    options.transcribe = Some(Rc::new(|bytes, locale| -> LocalBoxFuture<'static, _> {
        Box::pin(async move {
            if bytes == b"silence" {
                return Err(VoiceError::Unavailable(vec!["yap"]));
            }
            Ok(format!("{} ({locale})", String::from_utf8_lossy(&bytes)))
        })
    }));
    options.dictation = Some(Rc::new(Heard));
    options.mods = Some(Rc::new(Ventes { kit: base.join("mod-kit"), folder: base.join("mods/ventes"), port: ports[2] }));
}

/// serves the app shell with a restrictive CSP
#[tokio::test]
async fn serves_the_app_shell() {
    local(async {
        let site = site(filled).await;
        for target in ["/", "/sessions/anything", "/../../etc/passwd"] {
            let answer = site.get(target).await;
            assert_eq!(answer.status, 200, "{target}");
            assert!(answer.text().contains("<title>shell</title>"), "{target}");
            let csp = answer.header("content-security-policy");
            assert!(csp.contains("script-src 'self'") && csp.contains(&format!("ws://127.0.0.1:{}", site.port)), "{csp}");
        }
        let script = send(site.port, "HEAD", "/logo.svg", &[], b"").await;
        assert_eq!((script.status, script.header("content-type"), script.header("content-length"), script.body.len()), (200, "image/svg+xml", "41", 0));
    })
    .await;
}

/// answers 400 to the target ${JSON.stringify(target)} and stays alive
#[tokio::test]
async fn answers_400_to_a_target_that_is_no_path() {
    local(async {
        let site = site(filled).await;
        for target in ["//", "/\\", "//evil.example/x", "*"] {
            assert_eq!(site.get(target).await.status, 400, "{target}");
            assert_eq!(site.get("/").await.status, 200);
        }
    })
    .await;
}

/// answers 400 to a malformed percent-encoding
#[tokio::test]
async fn answers_400_to_a_malformed_encoding() {
    local(async {
        let site = site(filled).await;
        for target in ["/%E0%A4%A", "/%C3", "/%zz", "/%+1"] {
            assert_eq!(site.get(target).await.status, 400, "{target}");
        }
        assert_eq!(site.get("/").await.status, 200);
    })
    .await;
}

/// serves the mobile app's updates without a cookie: its signed manifest and its assets, under our names only
#[tokio::test]
async fn serves_the_mobile_updates() {
    local(async {
        let site = site(filled).await;
        let asked =
            [("expo-platform", "ios"), ("expo-runtime-version", "rt-1"), ("expo-protocol-version", "1"), ("expo-expect-signature", "sig, keyid=\"main\", alg=\"rsa-v1_5-sha256\"")];
        let manifest = site.get_with("/mobile-updates/manifest", &asked).await;
        assert_eq!(manifest.status, 200);
        assert!(manifest.header("content-type").starts_with("multipart/mixed; boundary="));
        assert!(manifest.text().contains(&format!("expo-signature: sig=\"{}==\", keyid=\"main\"", "A".repeat(342))));
        for (name, value) in [("expo-current-update-id", "u-1"), ("expo-runtime-version", "other"), ("expo-platform", "android")] {
            let mut headers: Vec<(&str, &str)> = asked.iter().copied().filter(|(key, _)| *key != name).collect();
            headers.push((name, value));
            assert_eq!(site.get_with("/mobile-updates/manifest", &headers).await.status, 204, "{name} {value}");
        }
        let asset = site.get(&format!("/mobile-updates/assets/{BUNDLE_HASH}")).await;
        assert_eq!((asset.status, asset.text().as_str(), asset.header("cache-control")), (200, "var bundle;", "public, max-age=31536000, immutable"));
        let head = send(site.port, "HEAD", &format!("/mobile-updates/assets/{BUNDLE_HASH}"), &[], b"").await;
        assert_eq!((head.status, head.header("content-length"), head.body.len()), (200, "11", 0));
        assert_eq!(site.get(&format!("/mobile-updates/assets/{}", "0".repeat(64))).await.status, 404);
        assert_eq!(site.get("/mobile-updates/other").await.status, 404);
        assert_eq!(site.post("/mobile-updates/manifest", &[], "").await.status, 404);
        assert_eq!(site.get_with("/mobile-updates/manifest", &[("Host", "rebind.attacker.example")]).await.status, 403);
    })
    .await;
}

/// gives no key through a link a session left in the updates folder, and cuts an asset rewritten while it is sent
#[cfg(unix)]
#[tokio::test]
async fn serves_nothing_a_session_put_in_the_updates_folder() {
    local(async {
        let site = site(filled).await;
        let base = site.folder.path();
        let updates = base.join("mobile-updates");
        let asked = [("expo-platform", "ios"), ("expo-runtime-version", "rt-1"), ("expo-expect-signature", "sig")];
        let asset = |name: &str| format!("/mobile-updates/assets/{name}");
        let secret = base.join("secret.txt");
        fs::hard_link(&secret, updates.join("assets").join("b".repeat(64))).unwrap();
        assert_eq!(site.get(&asset(&"b".repeat(64))).await.status, 404);
        let signature = updates.join("updates/u-1/signature.txt");
        fs::rename(&signature, base.join("signature.kept")).unwrap();
        fs::hard_link(&secret, &signature).unwrap();
        assert_eq!(site.get_with("/mobile-updates/manifest", &asked).await.status, 204);
        fs::remove_file(&signature).unwrap();
        fs::rename(base.join("signature.kept"), &signature).unwrap();

        fs::rename(&updates, base.join("updates.kept")).unwrap();
        std::os::unix::fs::symlink(base.join("updates.kept"), &updates).unwrap();
        assert_eq!(site.get_with("/mobile-updates/manifest", &asked).await.status, 204);
        assert_eq!(site.get(&asset(BUNDLE_HASH)).await.status, 404);
        fs::remove_file(&updates).unwrap();
        fs::rename(base.join("updates.kept"), &updates).unwrap();
        assert_eq!(site.get_with("/mobile-updates/manifest", &asked).await.status, 200);

        // far more than what the sockets hold, cut short once the head is read
        let large = vec![b'l'; 40_000_000];
        let name: String = sha2::Sha256::digest(&large).iter().map(|byte| format!("{byte:02x}")).collect();
        let file = updates.join("assets").join(&name);
        fs::write(&file, &large).unwrap();
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
        stream.write_all(&request(site.port, "GET", &asset(&name), &[("Connection", "close")], b"")).await.unwrap();
        let mut data = vec![0; 4096];
        let first = stream.read(&mut data).await.unwrap();
        assert!(data[..first].starts_with(b"HTTP/1.1 200"));
        fs::File::create(&file).unwrap();
        data.truncate(first);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(20), stream.read_to_end(&mut data)).await.expect("the connection is cut");
        assert!(data.len() < large.len(), "half an asset is never taken for a whole one: {}", data.len());
        assert_eq!(site.get(&asset(BUNDLE_HASH)).await.status, 200);
    })
    .await;
}

/// after a crash of the app its server takes a moment to end: it says so, and the app reopened does not attach to it
#[tokio::test]
async fn a_server_that_is_stopping_says_so() {
    local(async {
        let stopping = Rc::new(std::cell::Cell::new(false));
        let asked = stopping.clone();
        let site = site(|options, base, ports| {
            filled(options, base, ports);
            options.stopping = Box::new(move || asked.get());
        })
        .await;
        assert_eq!(site.get("/").await.status, 200);
        stopping.set(true);
        assert_eq!(site.get("/").await.status, 503);
    })
    .await;
}

/// refuses a foreign Host header (DNS rebinding)
#[tokio::test]
async fn refuses_a_foreign_host() {
    local(async {
        let site = site(filled).await;
        for host in ["rebind.attacker.example", "localhost:1"] {
            assert_eq!(site.get_with("/", &[("Host", host)]).await.status, 403, "{host}");
        }
    })
    .await;
}

/// serves the sounds made at startup, nothing outside their folder
#[tokio::test]
async fn serves_the_sounds() {
    local(async {
        let site = site(filled).await;
        let sound = site.get("/sounds/error.wav").await;
        assert_eq!((sound.status, sound.header("content-type")), (200, "audio/wav"));
        for refused in ["/sounds/missing.wav", "/sounds/leak.wav", "/sounds", "/sounds/", "/sounds/../secret.txt"] {
            let answer = site.get(refused).await;
            assert!(!answer.text().contains("top secret"), "{refused}");
            assert!(answer.status == 404 || answer.text().contains("shell"), "{refused} {}", answer.status);
        }
    })
    .await;
}

/// serves the pictures, PDFs, videos and sounds of a session’s folder to its explorer, and nothing else
#[tokio::test]
async fn serves_the_files_of_a_session() {
    local(async {
        let site = site(filled).await;
        assert_eq!(site.get("/files/s1/logo.svg").await.status, 401);
        let picture = site.get_with("/files/s1/logo.svg", &[COOKIE]).await;
        assert_eq!((picture.status, picture.header("content-type"), picture.header("cache-control")), (200, "image/svg+xml", "no-cache"));
        assert!(picture.header("content-security-policy").starts_with("sandbox"));
        for refused in ["s1/index.html", "s2/logo.svg", "s1/..%2Fsecret.txt", "s1/leak.txt", "s1/%E0%A4%A", "s1/%2Fetc%2Fhosts.png", "s1/a%5Cb.png", "s1"] {
            assert_eq!(site.get_with(&format!("/files/{refused}"), &[COOKIE]).await.status, 404, "{refused}");
        }
    })
    .await;
}

/// serves the pictures sent with messages to a paired browser only, by their exact name
#[tokio::test]
async fn serves_the_pictures_sent() {
    local(async {
        let site = site(filled).await;
        let picture = format!("/attachments/{}", attachment('a', "png"));
        assert_eq!(site.get(&picture).await.status, 401);
        let answer = site.get_with(&picture, &[COOKIE]).await;
        assert_eq!((answer.status, answer.header("content-type"), answer.header("x-content-type-options")), (200, "image/png", "nosniff"));
        assert_eq!(site.get_with("/attachments/secret.png", &[COOKIE]).await.status, 404);
        assert_eq!(site.get_with(&format!("/attachments/{}", attachment('7', "png")), &[COOKIE]).await.status, 404);
    })
    .await;
}

/// only downloads a file a session sent that is not a picture, under its own name: an HTML page never runs in the page
#[tokio::test]
async fn downloads_what_is_no_picture() {
    local(async {
        let site = site(filled).await;
        let target = format!("/attachments/{}?name=rapport%20final.html", attachment('b', "html"));
        let answer = site.get_with(&target, &[COOKIE]).await;
        assert_eq!((answer.status, answer.header("content-type")), (200, "application/octet-stream"));
        assert_eq!(answer.header("content-disposition"), "attachment; filename=\"rapport final.html\"");
        // a name cannot close the quotes nor add a header
        let target = format!("/attachments/{}?name=a%22%0D%0AX%3A%20%F0%9F%8E%89.html", attachment('b', "html"));
        let answer = site.get_with(&target, &[COOKIE]).await;
        assert_eq!(answer.header("content-disposition"), "attachment; filename=\"a___X_ __.html\"");
    })
    .await;
}

/// shows a published page asked without a name in a sandbox of its own origin, framed by Snowkite only
#[tokio::test]
async fn shows_a_published_page_in_a_sandbox() {
    local(async {
        let site = site(filled).await;
        let answer = site.get_with(&format!("/attachments/{}", attachment('b', "html")), &[COOKIE]).await;
        assert_eq!(answer.header("content-type"), "text/html; charset=utf-8");
        let csp = answer.header("content-security-policy");
        assert!(csp.starts_with("sandbox allow-scripts ") && !csp.contains("allow-same-origin") && csp.contains("frame-ancestors 'self'"), "{csp}");
        let body = answer.text();
        assert!(body.starts_with("<!doctype html>") && body.contains("<script>alert(1)</script><script>addEventListener('keydown'"), "{body}");
        assert!(body.contains("'open-space:escape'") && body.ends_with("</script>"), "wrapped like claude.ai does, Escape passed on to Snowkite: {body}");
        let (storage, own) = (body.find("'localStorage'").unwrap(), body.find("alert(1)").unwrap());
        assert!(storage < own, "what its sandbox refuses is there before its scripts: {body}");
    })
    .await;
}

/// serves a published page with its files under its bundle, without the cookie its sandbox cannot send
#[tokio::test]
async fn serves_a_bundle_without_the_cookie() {
    local(async {
        let site = site(filled).await;
        let hash = "9".repeat(64);
        let page = site.get(&format!("/pages/{hash}/")).await;
        assert_eq!(page.status, 200);
        let csp = page.header("content-security-policy");
        let files = format!("http://127.0.0.1:{}/pages/{hash}/", site.port);
        assert!(csp.starts_with("sandbox allow-scripts "), "{csp}");
        assert!(
            csp.contains(&format!("default-src {files} https:")) && csp.contains(&format!("connect-src {files} https:")),
            "it may load its own files, nothing else of Snowkite: {csp}"
        );
        let body = page.text();
        assert!(body.contains(&format!("<img src=\"/pages/{hash}/_blob/0a1b\"><img src=\"img/cover.png\"><script>")), "an asset is found under the bundle: {body}");
        assert!(body.contains("open-space:escape"));
        for file in ["_blob/0a1b", "img/cover.png", "img%2Fcover.png"] {
            assert_eq!(site.get(&format!("/pages/{hash}/{file}")).await.text(), "PNG", "{file}");
        }
        for (refused, status) in [("away.txt", 404), ("missing.png", 404), ("constructor", 404), ("%E0", 400)] {
            assert_eq!(site.get(&format!("/pages/{hash}/{refused}")).await.status, status, "{refused}");
        }
        assert_eq!(site.get(&format!("/pages/{}/", "8".repeat(64))).await.status, 404, "no such bundle");
    })
    .await;
}

/// plays a video by ranges, as a browser asks for it
#[tokio::test]
async fn plays_a_video_by_ranges() {
    local(async {
        let site = site(filled).await;
        let video = format!("/attachments/{}", attachment('d', "mp4"));
        let ranged = async |range: &str| site.get_with(&video, &[COOKIE, ("Range", range)]).await;
        let whole = site.get_with(&video, &[COOKIE]).await;
        assert_eq!((whole.status, whole.header("content-type"), whole.header("accept-ranges"), whole.text().as_str()), (200, "video/mp4", "bytes", "0123456789"));
        let part = ranged("bytes=2-5").await;
        assert_eq!((part.status, part.header("content-range"), part.header("content-length"), part.text().as_str()), (206, "bytes 2-5/10", "4", "2345"));
        assert_eq!(ranged("bytes=-3").await.text(), "789");
        assert_eq!(ranged("bytes=7-").await.text(), "789");
        assert_eq!(ranged("bytes=8-99999999999999999999999").await.text(), "89");
        assert_eq!(ranged("bytes=-99999999999999999999999").await.text(), "0123456789");
        for refused in ["bytes=20-", "bytes=10-", "bytes=5-2", "bytes=-0", "bytes=99999999999999999999999-"] {
            let answer = ranged(refused).await;
            assert_eq!((answer.status, answer.header("content-range")), (416, "bytes */10"), "{refused}");
        }
        // what is no single range gets the whole file
        for other in ["bytes=-", "bytes=1-2,4-5", "items=1-2", "bytes=a-"] {
            assert_eq!(ranged(other).await.status, 200, "{other}");
        }
        assert_eq!(site.get(&video).await.status, 401);
    })
    .await;
}

/// shows an SVG as a picture that can run nothing, even opened on its own
#[tokio::test]
async fn shows_an_svg_that_runs_nothing() {
    local(async {
        let site = site(filled).await;
        let answer = site.get_with(&format!("/attachments/{}", attachment('c', "svg")), &[COOKIE]).await;
        assert_eq!(answer.header("content-type"), "image/svg+xml");
        assert!(answer.header("content-security-policy").starts_with("sandbox; default-src 'none'"));
    })
    .await;
}

/// shows a text file as plain text that can run nothing, and downloads it when asked under its name
#[tokio::test]
async fn shows_a_text_file_as_text() {
    local(async {
        let site = site(filled).await;
        let text = format!("/attachments/{}", attachment('e', "md"));
        let answer = site.get_with(&text, &[COOKIE]).await;
        assert_eq!(
            (answer.header("content-type"), answer.header("content-security-policy"), answer.text().as_str()),
            ("text/plain; charset=utf-8", "sandbox", "# Énigmes\n<script>alert(1)</script>")
        );
        let named = site.get_with(&format!("{text}?name=enigmes.md"), &[COOKIE]).await;
        assert_eq!(named.header("content-disposition"), "attachment; filename=\"enigmes.md\"");
        assert_eq!(site.get(&text).await.status, 401);
    })
    .await;
}

/// keeps a picture to show behind Snowkite, named by the server, and nothing else
#[tokio::test]
async fn keeps_a_wallpaper_sent_from_the_page() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let picture = [b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".as_slice(), &2560_u32.to_be_bytes(), &1600_u32.to_be_bytes(), b"\x08\x06\0\0\0"].concat();
        assert_eq!(site.post("/wallpapers", &[COOKIE, ("Origin", "https://evil.example")], &picture).await.status, 403);
        assert_eq!(site.post("/wallpapers", &[("Origin", &origin)], &picture).await.status, 403, "no cookie");
        assert_eq!(site.post("/wallpapers?name=..%2Fa.png", &own, "<svg/>").await.status, 415);
        let too_big = (crate::files::guard::wallpapers::MAX_WALLPAPER_BYTES + 1).to_string();
        assert_eq!(site.post("/wallpapers", &[COOKIE, ("Origin", &origin), ("Content-Length", &too_big)], "").await.status, 413);
        assert_eq!(site.get_with("/wallpapers", &own).await.status, 405);
        assert!(!site.base().join("wallpapers").exists());

        let id = site.post("/wallpapers?name=..%2Fa.png", &own, &picture).await.json()["id"].as_str().unwrap().to_owned();
        assert!(id.len() == 20 && id.ends_with(".png"), "{id}");
        let shown = site.get_with(&format!("/wallpapers/{id}"), &[COOKIE]).await;
        assert_eq!((shown.status, shown.header("content-type"), &shown.body), (200, "image/png", &picture));
        assert_eq!(site.get(&format!("/wallpapers/{id}")).await.status, 401);
        for asked in ["..%2Fsecret.txt", "%2e%2e/secret.txt", "", "eclipse"] {
            assert_ne!(site.get_with(&format!("/wallpapers/{asked}"), &[COOKIE]).await.text(), "top secret", "{asked}");
        }
        assert_eq!(site.get_with("/wallpapers/0000000000000000.png", &[COOKIE]).await.status, 404);
    })
    .await;
}

/// keeps a file sent from Snowkite’s own page with the cookie, under its name, and refuses it from anywhere else
#[tokio::test]
async fn keeps_a_file_sent_from_the_page() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let target = "/upload?name=..%2F..%2Frapport%20final.zip";
        assert_eq!(site.post(target, &[COOKIE, ("Origin", "https://evil.example")], "PK zip").await.status, 403);
        assert_eq!(site.post(target, &[("Origin", &origin)], "PK zip").await.status, 403, "no cookie");
        let answer = site.post(target, &own, "PK zip").await;
        assert_eq!(answer.status, 200);
        let json = answer.json();
        let id = json["id"].as_str().unwrap();
        assert!(id.ends_with("/rapport final.zip") && id.split('/').next().unwrap().len() == 16, "{id}");
        assert_eq!(json["size"], 6);
        assert_eq!(fs::read_to_string(site.base().join("uploads").join(id)).unwrap(), "PK zip");
        assert_eq!(site.get_with("/upload", &own).await.status, 405);
        // declared too big, or not declared at all: refused before a byte is read
        let big = (crate::files::guard::uploads::MAX_UPLOAD_BYTES + 1).to_string();
        assert_eq!(site.post(target, &[COOKIE, ("Origin", &origin), ("Content-Length", &big)], "").await.status, 413);
        assert_eq!(send(site.port, "PUT", target, &own, b"x").await.status, 405);
        let chunked = [COOKIE, ("Origin", origin.as_str()), ("Transfer-Encoding", "chunked"), ("Content-Length-Not", "given")];
        assert_eq!(send(site.port, "PATCH", target, &chunked, b"").await.status, 405);
    })
    .await;
}

/// hears what is dictated and installs its model, only from Snowkite's own page
#[tokio::test]
async fn hears_what_is_dictated_and_installs_its_model() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let speech = [COOKIE, ("Origin", origin.as_str()), ("Content-Type", "audio/l16;rate=16000")];
        let heard = site.post("/transcribe", &speech, "ab").await;
        assert_eq!((heard.status, heard.json()), (200, serde_json::json!({ "text": "ab at 16000" })));
        let missing = site.post("/transcribe", &speech, "").await;
        assert_eq!((missing.status, missing.json()), (503, serde_json::json!({ "model": "missing" })));
        let status = site.get_with("/dictation/model", &[COOKIE]).await;
        assert_eq!((status.status, status.json()), (200, serde_json::json!({ "state": "missing", "total": 5, "canInstall": true })));
        assert_eq!(site.get_with("/dictation/model", &[]).await.status, 403, "no cookie");
        assert_eq!(site.post("/dictation/model", &[COOKIE, ("Origin", "https://evil.example")], "").await.status, 403);
        assert!(site.get_with("/dictation/model", &[COOKIE]).await.json()["problem"].is_null());
        for (method, route) in [("POST", "model"), ("DELETE", "model"), ("POST", "warm")] {
            assert_eq!(send(site.port, method, &format!("/dictation/{route}"), &own, b"").await.status, 200, "{method} {route}");
        }
        // what was asked of it, and nothing refused above
        assert_eq!(DICTATED.with_borrow(Vec::clone), ["install", "cancel", "warm"]);
        assert_eq!(site.get_with("/dictation/other", &own).await.status, 404);
    })
    .await;
}

thread_local! {
    static DICTATED: std::cell::RefCell<Vec<&'static str>> = std::cell::RefCell::default();
}

/// A dictation that says what was asked of it, and hears the bytes it is given.
struct Heard;

impl Dictates for Heard {
    fn status(&self, can_install: bool) -> DictationModel {
        DictationModel::Missing { total: shared::types::Num(5.0), can_install, problem: None }
    }
    fn install(&self) {
        DICTATED.with_borrow_mut(|told| told.push("install"));
    }
    fn cancel_install(&self) {
        DICTATED.with_borrow_mut(|told| told.push("cancel"));
    }
    fn warm(&self) {
        DICTATED.with_borrow_mut(|told| told.push("warm"));
    }
    fn hear(&self, speech: Vec<u8>, rate: u32) -> LocalBoxFuture<'static, Result<String, HearError>> {
        Box::pin(async move {
            if speech.is_empty() {
                return Err(HearError::Missing);
            }
            Ok(format!("{} at {rate}", String::from_utf8_lossy(&speech)))
        })
    }
}

/// makes a recording from Snowkite’s own page into text, and says which tool is missing
#[tokio::test]
async fn makes_a_recording_into_text() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let target = "/transcribe?locale=fr-FR";
        assert_eq!(site.post(target, &[COOKIE, ("Origin", "https://evil.example")], "bonjour").await.status, 403);
        assert_eq!(site.post(target, &[("Origin", &origin)], "bonjour").await.status, 403, "no cookie");
        for locale in ["..%2Fx", "", "FR", "fr-fr", "fr-FRA", "f", "fr_FR"] {
            assert_eq!(site.post(&format!("/transcribe?locale={locale}"), &own, "bonjour").await.status, 400, "{locale}");
        }
        let heard = site.post(target, &own, "bonjour").await;
        assert_eq!((heard.status, heard.json()), (200, serde_json::json!({ "text": "bonjour (fr-FR)" })));
        let silent = site.post(target, &own, "silence").await;
        assert_eq!((silent.status, silent.json()), (503, serde_json::json!({ "missing": ["yap"] })));
        assert_eq!(site.get_with(target, &own).await.status, 405);
        let big = (25 * 1024 * 1024 + 1).to_string();
        assert_eq!(site.post(target, &[COOKIE, ("Origin", &origin), ("Content-Length", &big)], "").await.status, 413);
    })
    .await;
}

/// gives back a file sent to the browser holding the cookie: a video by ranges, an unknown kind downloaded
#[tokio::test]
async fn gives_back_a_file_sent() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let sent = async |name: &str, body: &str| {
            let id = site.post(&format!("/upload?name={name}"), &own, body).await.json()["id"].as_str().unwrap().to_owned();
            format!("/uploads/{}", id.replace(' ', "%20"))
        };
        let video = sent("clip%20final.MOV", "0123456789").await;
        assert_eq!(site.get(&video).await.status, 401);
        let part = site.get_with(&video, &[COOKIE, ("Range", "bytes=2-5")]).await;
        assert_eq!((part.status, part.header("content-type"), part.text().as_str()), (206, "video/quicktime", "2345"));
        let archive = site.get_with(&sent("notes.zip", "PK").await, &[COOKIE]).await;
        assert_eq!((archive.header("content-type"), archive.header("content-disposition")), ("application/octet-stream", "attachment; filename*=UTF-8''notes.zip"));
        let note = sent("note.md", "# hi").await;
        assert_eq!(site.get_with(&note, &[COOKIE]).await.header("content-type"), "text/plain; charset=utf-8");
        assert_eq!(site.get_with(&format!("{note}?download"), &[COOKIE]).await.header("content-type"), "application/octet-stream");
        for refused in [format!("{}/missing.pdf", "0".repeat(16)), "..%2F..%2Fsecret.txt".into(), "%E0".into()] {
            assert_eq!(site.get_with(&format!("/uploads/{refused}"), &[COOKIE]).await.status, 404, "{refused}");
        }
    })
    .await;
}

/// does not follow a symlink out of dist/
#[tokio::test]
async fn does_not_follow_a_link_out_of_dist() {
    local(async {
        let site = site(filled).await;
        let climbing = [
            "/leak.txt",
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/%2e%2e%2fsecret.txt",
            "/..%2fsecret.txt",
            "/..%5csecret.txt",
            "/assets/..%2f..%2f..%2fsecret.txt",
            "/%252e%252e%252fsecret.txt",
            "/.%2e/%2e./secret.txt",
            "/%00",
        ];
        for target in climbing {
            let answer = site.get(target).await;
            assert!(!answer.text().contains("top secret"), "{target}");
        }
    })
    .await;
}

/// serves a mod’s page under its own name to the key in its address only, sandboxed in that origin, framed by Snowkite only
#[tokio::test]
async fn serves_a_mods_page() {
    local(async {
        let site = site(filled).await;
        let host = format!("ventes.localhost:{}", site.mods_port);
        let fetch = async |target: &str| send(site.mods_port, "GET", target, &[("Host", &host)], b"").await;
        let page = fetch("/mods/key-of-ventes/ventes/").await;
        assert_eq!(page.status, 200);
        assert!(page.text().contains("ventes"));
        let csp = page.header("content-security-policy");
        assert!(csp.starts_with("sandbox allow-scripts allow-same-origin "), "{csp}");
        let framers = csp.split("frame-ancestors ").nth(1).unwrap().split(';').next().unwrap();
        let mut framers: Vec<&str> = framers.split(' ').collect();
        framers.sort_unstable();
        assert_eq!(framers, [format!("http://127.0.0.1:{}", site.port), format!("http://localhost:{}", site.port)]);
        assert_eq!(page.header("referrer-policy"), "strict-origin");
        assert_eq!(fetch("/mods/key-of-ventes/ventes/data/today.json").await.status, 200);
        for refused in [
            "/mods/wrong/ventes/",
            "/mods/key-of-other/other/",
            "/mods/key-of-ventes/ventes/missing.js",
            "/mods/key-of-ventes/../secret.txt",
            "/mods/key-of-ventes/ventes/..%2F..%2F..%2Fsecret.txt",
        ] {
            let body = fetch(refused).await.text();
            assert!(!body.contains("top secret") && !body.contains("ventes"), "{refused}");
        }
        assert_eq!(fetch("/mods/%E0").await.status, 400);
        assert_eq!(send(site.mods_port, "POST", "/mods/key-of-ventes/ventes/", &[("Host", &host)], b"").await.status, 404);
    })
    .await;
}

/// serves a mod under its own name and on the mods port only
#[tokio::test]
async fn serves_a_mod_under_its_name_only() {
    local(async {
        let site = site(filled).await;
        let (mods, main) = (site.mods_port, site.port);
        for (host, to) in [
            (format!("other.localhost:{mods}"), mods),
            (format!("127.0.0.1:{mods}"), mods),
            (format!("localhost:{mods}"), mods),
            (format!("ventes.localhost:{main}"), main),
            (format!("127.0.0.1:{main}"), main),
        ] {
            let answer = send(to, "GET", "/mods/key-of-ventes/ventes/", &[("Host", &host)], b"").await;
            assert!(!answer.text().contains("<p>ventes"), "{host}");
        }
    })
    .await;
}

/// serves the kit to every mod, and lets Snowkite’s page frame the mods
#[tokio::test]
async fn serves_the_kit() {
    local(async {
        let site = site(filled).await;
        let host = format!("ventes.localhost:{}", site.mods_port);
        let fetch = async |target: &str| send(site.mods_port, "GET", target, &[("Host", &host)], b"").await;
        let kit = fetch("/mod-kit/kit.css").await;
        assert_eq!((kit.status, kit.header("content-type"), kit.header("cache-control")), (200, "text/css; charset=utf-8", "no-cache"));
        assert_eq!(fetch("/mod-kit/../secret.txt").await.status, 404);
        assert_eq!(fetch("/mod-kit/..%2Fsecret.txt").await.status, 404);
        let csp = site.get("/").await.header("content-security-policy").to_owned();
        assert!(csp.contains(&format!("frame-src 'self' http://*.localhost:{}", site.mods_port)), "{csp}");
    })
    .await;
}

/// sets the session cookie and goes back to the app with the right secret
#[tokio::test]
async fn pairs_a_browser() {
    local(async {
        let site = site(filled).await;
        let answer = site.get(&format!("/pair?secret={SECRET}")).await;
        assert_eq!((answer.status, answer.header("location")), (303, "/"));
        let cookie = answer.header("set-cookie");
        assert!(cookie.starts_with("poste_session=test-secret; ") && cookie.ends_with("HttpOnly; SameSite=Strict"), "{cookie}");
    })
    .await;
}

/// refuses a wrong secret without setting anything
#[tokio::test]
async fn refuses_a_wrong_secret() {
    local(async {
        let site = site(filled).await;
        for secret in ["nope", ""] {
            let answer = site.get(&format!("/pair?secret={secret}")).await;
            assert_eq!((answer.status, answer.header("set-cookie")), (403, ""));
        }
    })
    .await;
}

/// tells the page whether this browser is authorised
#[tokio::test]
async fn tells_whether_the_browser_is_authorised() {
    local(async {
        let site = site(filled).await;
        assert_eq!(site.get("/pair").await.status, 401);
        assert_eq!(site.get_with("/pair", &[COOKIE]).await.status, 204);
    })
    .await;
}

#[tokio::test]
async fn proves_it_knows_the_secret_to_whoever_asks_and_never_says_it() {
    local(async {
        let site = site(filled).await;
        let nonce = "made-up-nonce-of-43-characters-for-a-test__";
        let mut stream = TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
        let (client, server) = (stream.local_addr().unwrap(), stream.peer_addr().unwrap());
        stream.write_all(proof_request(nonce, site.port).as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\n") {
            assert!(stream.read_buf(&mut answer).await.unwrap() > 0);
        }
        let answer = String::from_utf8(answer).unwrap();
        assert_eq!(proof_of_answer(&answer), Some(proof(&Secret::from(SECRET.to_owned()), nonce, client, server).as_str()));
        assert_eq!(client_of_answer(&answer), Some(client));
        assert!(!answer.contains(SECRET) && !answer.contains("set-cookie"), "{answer}");
        stream.write_all(format!("GET /pair?secret={SECRET} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", site.port).as_bytes()).await.unwrap();
        let mut paired = String::new();
        stream.read_to_string(&mut paired).await.unwrap();
        assert!(paired.starts_with("HTTP/1.1 303"), "{paired}");

        for target in ["/proof", "/proof?nonce=short"] {
            assert_eq!(site.get(target).await.status, 400, "{target}");
        }
        assert_eq!(site.post(&format!("/proof?nonce={nonce}"), &[], "").await.status, 400);
    })
    .await;
}

#[tokio::test]
async fn another_account_of_the_computer_is_refused_whatever_it_knows() {
    local(async {
        const PHONE: &str = "box.example.ts.net";
        let site = site(|options, base, ports| {
            filled(options, base, ports);
            allow_phone(&mut options.policy.borrow_mut(), PHONE);
            options.of_this_user = Box::new(|_, _| false);
        })
        .await;
        for target in
            ["/".to_owned(), "/pair".to_owned(), format!("/pair?secret={SECRET}"), "/proof?nonce=x".to_owned(), "/mcp/external/x".to_owned(), "/sounds/error.wav".to_owned()]
        {
            let answer = site.get_with(&target, &[COOKIE]).await;
            assert_eq!((answer.status, answer.header("set-cookie")), (403, ""), "{target}");
        }
        let socket = [
            COOKIE,
            ("Origin", &site.origin()),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Version", "13"),
            ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ];
        assert_eq!(site.get_with("/ws", &socket).await.status, 403);
        assert_eq!(send(site.mods_port, "GET", "/mod-kit/kit.js", &[("Host", &format!("x.localhost:{}", site.mods_port))], b"").await.status, 403);
        assert_eq!(site.get_with("/pair", &[("Host", PHONE)]).await.status, 401, "a phone comes through tailscaled, of another account");
        assert_eq!(site.post("/hooks/abcdefgh/wrong", &[("Host", "tunnel.example")], "").await.status, 404, "a webhook comes through the user's tunnel");
    })
    .await;
}

#[tokio::test]
async fn leaves_the_page_to_vite_in_dev_mode() {
    local(async {
        let site = site(|options, base, ports| {
            filled(options, base, ports);
            options.dev = true;
        })
        .await;
        let answer = site.get("/").await;
        assert_eq!((answer.status, answer.text().as_str()), (404, "Dev mode: the UI is served by Vite on http://localhost:5174"));
        assert_eq!(site.get("/sounds/error.wav").await.status, 200);
        assert_eq!(site.get("/link").await.status, 404);
    })
    .await;
}

/// The page is served for any address it may route itself; a missing file never breaks a later request.
#[tokio::test]
async fn answers_500_without_the_compiled_page_and_goes_on() {
    local(async {
        let logged = Rc::new(RefCell::new(Vec::new()));
        let kept = logged.clone();
        let site = site(move |options, _, _| {
            options.log = Rc::new(move |message, _| kept.borrow_mut().push(message.to_owned()));
        })
        .await;
        fs::remove_file(site.base().join("dist/index.html")).unwrap();
        assert_eq!(site.get("/whatever?key=hidden").await.status, 500);
        assert_eq!(*logged.borrow(), ["request failed: GET /whatever/…"]);
        assert_eq!(site.get("/pair").await.status, 401);
    })
    .await;
}

/// What is refused without being read does not spoil the next request of the same connection.
#[tokio::test]
async fn goes_on_after_a_body_it_refused() {
    local(async {
        let site = site(filled).await;
        let mut stream = TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
        let host = format!("127.0.0.1:{}", site.port);
        let body = vec![b'x'; 300_000];
        let mut sent = format!("POST /mobile-updates/manifest HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\n\r\n", body.len()).into_bytes();
        sent.extend_from_slice(&body);
        sent.extend_from_slice(format!("GET /pair HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes());
        let (mut read, mut write) = stream.split();
        let mut answers = Vec::new();
        let both = futures_util::future::join(write.write_all(&sent), read.read_to_end(&mut answers));
        let (written, _) = tokio::time::timeout(std::time::Duration::from_secs(10), both).await.expect("both answered");
        written.unwrap();
        let answers = String::from_utf8_lossy(&answers);
        assert!(answers.starts_with("HTTP/1.1 404") && answers.contains("HTTP/1.1 401"), "{answers}");
    })
    .await;
}

/// A file larger than what is read at once arrives whole, both ways.
#[tokio::test]
async fn keeps_a_large_file_whole() {
    local(async {
        let site = site(filled).await;
        let origin = site.origin();
        let own = [COOKIE, ("Origin", origin.as_str())];
        let content: Vec<u8> = (0..3_000_000u32).map(|at| (at % 251) as u8).collect();
        let id = site.post("/upload?name=big.bin", &own, &content).await.json()["id"].as_str().unwrap().to_owned();
        let back = site.get_with(&format!("/uploads/{id}"), &[COOKIE]).await;
        assert!(back.body == content, "{} bytes", back.body.len());
        let part = site.get_with(&format!("/uploads/{id}"), &[COOKIE, ("Range", "bytes=1000000-2999999")]).await;
        assert!(part.body == content[1_000_000..], "{} bytes", part.body.len());
    })
    .await;
}

#[test]
fn keeps_the_first_segment_of_an_address_as_the_old_log_does() {
    let long = "a".repeat(70);
    for (target, logged) in [
        ("/pair?secret=x", "/pair/…"),
        ("/", "/"),
        ("/mcp", "/mcp"),
        ("", ""),
        ("abc", "/…"),
        ("/a#b", "/a/…"),
        (format!("/{long}").as_str(), format!("/{}/…", &long[..60]).as_str()),
    ] {
        assert_eq!(crate::web::http::logged_path(target), logged, "{target}");
    }
}

/// A client gone in the middle of a body leaves nothing behind: half a file is never kept, and the log says so.
#[tokio::test]
async fn keeps_nothing_of_a_body_cut_short() {
    local(async {
        let logged = Rc::new(RefCell::new(Vec::new()));
        let kept = logged.clone();
        let site = site(move |options, base, ports| {
            filled(options, base, ports);
            options.log = Rc::new(move |message, _| kept.borrow_mut().push(message.to_owned()));
        })
        .await;
        let origin = site.origin();
        for framing in ["Content-Length: 100\r\n\r\nhalf", "Transfer-Encoding: chunked\r\n\r\n4\r\nhalf\r\n"] {
            let mut stream = TcpStream::connect(("127.0.0.1", site.port)).await.unwrap();
            let target = if framing.starts_with("Content") { "/upload?name=half.txt" } else { "/transcribe?locale=fr-FR" };
            let head = format!("POST {target} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nOrigin: {origin}\r\nCookie: {}\r\n{framing}", site.port, COOKIE.1);
            stream.write_all(head.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
            let mut answer = Vec::new();
            let _ = stream.read_to_end(&mut answer).await;
        }
        // the recording without a length is refused before it is read; the file cut short is read, then given up
        until(|| !logged.borrow().is_empty()).await;
        assert_eq!(*logged.borrow(), ["request failed: POST /upload/…"]);
        assert!(!site.base().join("uploads").exists());
    })
    .await;
}
