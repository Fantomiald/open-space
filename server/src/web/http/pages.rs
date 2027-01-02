//! The page and its files.

use std::path::Path;

use hyper::header::{
    ACCESS_CONTROL_ALLOW_ORIGIN, ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE, HeaderName, LOCATION, RANGE, REFERRER_POLICY, SET_COOKIE,
    X_CONTENT_TYPE_OPTIONS,
};
use hyper::{Response, StatusCode};
use serde_json::json;
use shared::accounts::browser::{MANIFEST, SERVICE_WORKER};
use shared::accounts::mods::PHONE_MODS_PORT;
use shared::accounts::proof::{PROOF_CLIENT_HEADER, PROOF_HEADER, is_nonce};
use shared::lists::dictation::speech_rate;

use super::mobile_updates::{latest_update, manifest_answer, open_asset};
use super::served::{self, attachment_answer, page, page_csp, preview_answer, preview_type, upload_answer};
use super::{Body, Call, Handled, Server, decode_uri_component, reply};
use crate::dictation::HearError;
use crate::files::guard::attachments::{is_attachment_name, read_bundle};
use crate::files::guard::paths::resolve_inside;
use crate::files::guard::uploads::{MAX_UPLOAD_BYTES, save_upload, upload_path};
use crate::files::guard::wallpapers::{MAX_WALLPAPER_BYTES, save_wallpaper, wallpaper_path};
use crate::messengers::telegram::voice::VoiceError;
use crate::web::security::{CLEARED_SESSION_COOKIE, HostKind, Principal, has_session_cookie, proof, secrets_match, session_cookie, via_of};

const MAX_RECORDING_BYTES: usize = 25 * 1024 * 1024;

fn not_found() -> Handled {
    Ok(reply::empty(StatusCode::NOT_FOUND))
}

/// A path of a session's folder, as the explorer sends it ("/" between names): no ".." nor absolute path.
fn relative_path(value: &str) -> Option<&str> {
    let climbs = value.encode_utf16().count() > 1024 || value.contains(['\0', '\\']) || value.starts_with('/') || value.split('/').any(|name| name == ".." || name == ".");
    (!climbs).then(|| value.trim_end_matches('/'))
}

fn file_inside(folder: &Path, relative: &str) -> Option<std::path::PathBuf> {
    resolve_inside(folder, relative).filter(|file| file.is_file())
}

impl Server {
    /// /pair?secret=... sets the session cookie and goes back to the app (the link printed at startup), under this
    /// computer's own names only: under the phone's, a device is linked from Settings > Devices (/link). /pair alone
    /// tells the page whether this browser is authorised (204) or not (401), so it can explain a refused WebSocket.
    pub(super) fn pair(&self, call: &Call) -> Response<Body> {
        let mut response = match call.query("secret") {
            None => reply::empty(if self.authorised(call) { StatusCode::NO_CONTENT } else { StatusCode::UNAUTHORIZED }),
            Some(_) if self.host_kind(call) != Some(HostKind::Local) => {
                reply::text(StatusCode::FORBIDDEN, "This link only works on the computer itself. Link a phone from Settings > Devices.")
            }
            Some(secret) if !self.policy(|policy| secrets_match(policy.secret.expose(), Some(&secret))) => reply::text(StatusCode::FORBIDDEN, "Invalid authorisation link."),
            Some(_) => {
                let cookie = self.policy(|policy| session_cookie(&policy.secret));
                reply::headers(reply::empty(StatusCode::SEE_OTHER), &[(SET_COOKIE, cookie.expose()), (LOCATION, "/")])
            }
        };
        reply::set(&mut response, CACHE_CONTROL, "no-store");
        reply::set(&mut response, REFERRER_POLICY, "no-referrer");
        response
    }

    pub(super) fn proof(&self, call: &Call) -> Response<Body> {
        if self.host_kind(call) != Some(HostKind::Local) {
            return reply::empty(StatusCode::NOT_FOUND);
        }
        let Some(nonce) = call.query("nonce").filter(|nonce| call.method() == "GET" && is_nonce(nonce)) else { return reply::empty(StatusCode::BAD_REQUEST) };
        let proof = self.policy(|policy| proof(&policy.secret, &nonce, call.ends.client, call.ends.server));
        reply::headers(
            reply::empty(StatusCode::NO_CONTENT),
            &[(HeaderName::from_static(PROOF_HEADER), &proof), (HeaderName::from_static(PROOF_CLIENT_HEADER), &call.ends.client.to_string()), (CACHE_CONTROL, "no-store")],
        )
    }

    /// A file the user sends with a message (POST, the file as the body, its name in ?name=): kept in uploads/, answered
    /// with its id, which the message then names. Like the WebSocket, only from Snowkite's own page (Origin) with the
    /// session cookie: another site cannot drop files here.
    pub(super) async fn upload(&self, call: &mut Call) -> Handled {
        if call.method() != "POST" {
            return Ok(reply::headers(reply::empty(StatusCode::METHOD_NOT_ALLOWED), &[(ALLOW, "POST")]));
        }
        if !self.origin_allowed(call) || !self.authorised(call) {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        if call.declared().is_none_or(|declared| declared > MAX_UPLOAD_BYTES as u64) {
            return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let name = call.query("name").unwrap_or_default();
        let bytes = call.read(MAX_UPLOAD_BYTES).await?;
        let (folder, size) = (self.options.uploads_dir.clone(), bytes.len());
        let id = tokio::task::spawn_blocking(move || save_upload(&folder, &name, &bytes)).await.map_err(std::io::Error::other)??;
        Ok(reply::json(StatusCode::OK, &json!({ "id": id, "size": size })))
    }

    /// /dictation/model: the state of the dictation's model, installed or not; only the desktop's own page installs it.
    /// /dictation/warm: the microphone is opened.
    pub(super) async fn dictation(&self, call: &Call) -> Response<Body> {
        let caller = self.principal(call).filter(|caller| !self.is_computer(caller));
        let Some(caller) = caller else { return reply::empty(StatusCode::FORBIDDEN) };
        let Some(dictation) = &self.options.dictation else { return reply::empty(StatusCode::NOT_FOUND) };
        let can_install = matches!(caller, Principal::Master);
        let path = call.url().path();
        if call.method() == "GET" {
            if path != "/dictation/model" {
                return reply::empty(StatusCode::NOT_FOUND);
            }
        } else {
            if !self.origin_allowed(call) {
                return reply::empty(StatusCode::FORBIDDEN);
            }
            match (call.method(), path) {
                ("POST", "/dictation/warm") => dictation.warm(),
                ("POST" | "DELETE", "/dictation/model") if !can_install => return reply::empty(StatusCode::FORBIDDEN),
                ("POST", "/dictation/model") => dictation.install(),
                ("DELETE", "/dictation/model") => dictation.cancel_install(),
                _ => return reply::empty(StatusCode::NOT_FOUND),
            }
        }
        reply::json(StatusCode::OK, &serde_json::to_value(dictation.status(can_install)).unwrap_or_default())
    }

    pub(super) async fn transcribe(&self, call: &mut Call) -> Handled {
        if call.method() != "POST" {
            return Ok(reply::headers(reply::empty(StatusCode::METHOD_NOT_ALLOWED), &[(ALLOW, "POST")]));
        }
        let phone_or_master = self.principal(call).is_some_and(|caller| !self.is_computer(&caller));
        if !self.origin_allowed(call) || !phone_or_master {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        // raw speech is for the dictation's model, anything else for the tool of the chat bots
        let rate = speech_rate(call.header(CONTENT_TYPE).as_deref());
        if let Some(rate) = rate {
            let Some(dictation) = self.options.dictation.clone() else { return not_found() };
            if call.declared().is_none_or(|declared| declared > MAX_RECORDING_BYTES as u64) {
                return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
            }
            let speech = call.read(MAX_RECORDING_BYTES).await?;
            return Ok(match dictation.hear(speech, rate).await {
                Ok(text) => reply::json(StatusCode::OK, &json!({ "text": text })),
                Err(HearError::Missing) => reply::json(StatusCode::SERVICE_UNAVAILABLE, &json!({ "model": "missing" })),
                Err(HearError::Failed(error)) => {
                    self.log("http: cannot transcribe a recording", Some(&error));
                    reply::empty(StatusCode::INTERNAL_SERVER_ERROR)
                }
            });
        }
        let Some(transcribe) = self.options.transcribe.clone() else { return not_found() };
        let locale = call.query("locale").unwrap_or_default();
        // "fr" or "fr-FR"
        let (language, country) = locale.split_once('-').map_or((locale.as_str(), None), |(language, country)| (language, Some(country)));
        let known = (2..=3).contains(&language.len()) && language.bytes().all(|byte| byte.is_ascii_lowercase());
        if !known || country.is_some_and(|country| country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_uppercase())) {
            return Ok(reply::empty(StatusCode::BAD_REQUEST));
        }
        if call.declared().is_none_or(|declared| declared > MAX_RECORDING_BYTES as u64) {
            return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let recording = call.read(MAX_RECORDING_BYTES).await?;
        Ok(match transcribe(recording, locale).await {
            Ok(text) => reply::json(StatusCode::OK, &json!({ "text": text })),
            Err(VoiceError::Unavailable(missing)) => reply::json(StatusCode::SERVICE_UNAVAILABLE, &json!({ "missing": missing })),
            Err(error) => {
                self.log("http: cannot transcribe a recording", Some(&error.to_string()));
                reply::empty(StatusCode::INTERNAL_SERVER_ERROR)
            }
        })
    }

    /// /attachments/<name>: the user's screenshots and what a session sent, only for a browser holding the session cookie,
    /// named by content so cached for good.
    pub(super) async fn attachment(&self, call: &Call) -> Handled {
        if !self.authorised(call) {
            return Ok(reply::empty(StatusCode::UNAUTHORIZED));
        }
        let name = &call.url().path()["/attachments/".len()..];
        let Some(stored) = is_attachment_name(name).then(|| file_inside(&self.options.attachments_dir, name)).flatten() else { return not_found() };
        let answer = attachment_answer(name, call.query("name").as_deref());
        Ok(if answer.page {
            page(&String::from_utf8_lossy(&tokio::fs::read(stored).await?), &page_csp(None))
        } else if answer.ranged {
            served::ranges(&stored, call.header(RANGE).as_deref(), answer.headers).await?
        } else {
            served::file(&stored, answer.headers).await?
        })
    }

    /// /uploads/<id>: a file the user sent, shown in their message.
    pub(super) async fn uploaded(&self, call: &Call) -> Handled {
        if !self.authorised(call) {
            return Ok(reply::empty(StatusCode::UNAUTHORIZED));
        }
        let id = decode_uri_component(&call.url().path()["/uploads/".len()..]).unwrap_or_default();
        let Some(file) = upload_path(&self.options.uploads_dir, &id) else { return not_found() };
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let download = call.query("download").is_some();
        if !download && matches!(served::extension_of(&name).as_str(), "html" | "htm") {
            return Ok(page(&String::from_utf8_lossy(&tokio::fs::read(&file).await?), &page_csp(None)));
        }
        let answer = upload_answer(&name, download);
        Ok(if answer.ranged { served::ranges(&file, call.header(RANGE).as_deref(), answer.headers).await? } else { served::file(&file, answer.headers).await? })
    }

    /// POST /wallpapers: a picture to show behind Snowkite, from this computer or a phone with full access. The settings
    /// name it next.
    pub(super) async fn add_wallpaper(&self, call: &mut Call) -> Handled {
        if call.method() != "POST" {
            return Ok(reply::headers(reply::empty(StatusCode::METHOD_NOT_ALLOWED), &[(ALLOW, "POST")]));
        }
        let trusted = self.principal(call).is_some_and(|caller| match caller {
            Principal::Master => true,
            Principal::Device { .. } => !self.is_computer(&caller) && self.permissions().is_some_and(|permissions| permissions.full),
        });
        if !self.origin_allowed(call) || !trusted {
            return Ok(reply::empty(StatusCode::FORBIDDEN));
        }
        if call.declared().is_none_or(|declared| declared > MAX_WALLPAPER_BYTES as u64) {
            return Ok(reply::empty(StatusCode::PAYLOAD_TOO_LARGE));
        }
        let bytes = call.read(MAX_WALLPAPER_BYTES).await?;
        let folder = self.options.wallpapers_dir.clone();
        let id = tokio::task::spawn_blocking(move || save_wallpaper(&folder, &bytes)).await.map_err(std::io::Error::other)??;
        Ok(id.map_or_else(|| reply::empty(StatusCode::UNSUPPORTED_MEDIA_TYPE), |id| reply::json(StatusCode::OK, &json!({ "id": id }))))
    }

    /// /wallpapers/<id>: named by its content, so cached for good.
    pub(super) async fn wallpaper(&self, call: &Call) -> Handled {
        let Some(caller) = self.principal(call) else { return Ok(reply::empty(StatusCode::UNAUTHORIZED)) };
        let id = &call.url().path()["/wallpapers/".len()..];
        let Some(file) = wallpaper_path(&self.options.wallpapers_dir, id).filter(|_| !self.is_computer(&caller)) else { return not_found() };
        Ok(served::file(&file, vec![(CACHE_CONTROL, served::IMMUTABLE.to_owned())]).await?)
    }

    /// /files/<session>/<path>: a picture, a PDF, a video or a sound of a session's folder, previewed by its explorer.
    pub(super) async fn session_file(&self, call: &Call) -> Handled {
        let Some(caller) = self.principal(call) else { return Ok(reply::empty(StatusCode::UNAUTHORIZED)) };
        if !self.may_read_files(&caller) {
            return not_found();
        }
        let Some(mut names) = call.segments("/files/").map(decode_uri_component).collect::<Option<Vec<_>>>() else { return not_found() };
        let session = names.remove(0);
        let joined = names.join("/");
        let Some(relative) = relative_path(&joined).filter(|relative| !relative.is_empty()) else { return not_found() };
        let extension = Path::new(relative).extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Some(kind) = preview_type(&extension) else { return not_found() };
        // a linked computer never reads Snowkite's own files, nor a phone without full access
        let from_device = self.is_computer(&caller) || (matches!(caller, Principal::Device { .. }) && !self.permissions().is_some_and(|permissions| permissions.full));
        let Some(file) = self.options.session_file.as_ref().and_then(|find| find(&session, relative, from_device)) else { return not_found() };
        Ok(served::ranges(&file, call.header(RANGE).as_deref(), preview_answer(kind).headers).await?)
    }

    /// A published page with the files it loads, at /pages/<bundle>/ and /pages/<bundle>/<published path>. Its sandbox
    /// gives it an origin of its own, so the browser sends no cookie with what it loads: the bundle's name, the hash of
    /// what it holds, is what lets a request in. Its links open in the browser, which has no cookie either.
    pub(super) async fn published_page(&self, call: &Call) -> Handled {
        let rest = &call.url().path()["/pages/".len()..];
        let (hash, rest) = rest.split_once('/').unwrap_or((rest, ""));
        let attachments = &self.options.attachments_dir;
        let hashed = hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        let Some(bundle) = hashed.then(|| read_bundle(attachments, hash)).flatten() else { return not_found() };
        let Some(published) = decode_uri_component(rest) else { return Ok(reply::empty(StatusCode::BAD_REQUEST)) };
        let is_page = published.is_empty() || published == "index.html";
        let name = if is_page { Some(bundle.page.as_str()) } else { bundle.files.get(&published).and_then(|name| name.as_str()) };
        let Some((name, stored)) = name.filter(|name| is_attachment_name(name)).and_then(|name| Some((name, file_inside(attachments, name)?))) else { return not_found() };
        if name.ends_with(".html") {
            let files = format!("http://{}/pages/{hash}/", call.header(hyper::header::HOST).unwrap_or_default());
            let mut source = String::from_utf8_lossy(&tokio::fs::read(stored).await?).into_owned();
            // an uploaded asset is named from the root of the page's site ("/_blob/<id>"), here under the bundle
            if is_page {
                source = source.replace("/_blob/", &format!("/pages/{hash}/_blob/"));
            }
            return Ok(page(&source, &page_csp(Some(&files))));
        }
        // a page of an origin of its own asks leave for its modules, its fonts and what it fetches; the hash already let it in
        let mut headers = vec![(CACHE_CONTROL, served::IMMUTABLE.to_owned()), (ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_owned())];
        if name.ends_with(".svg") {
            headers.push((CONTENT_SECURITY_POLICY, served::SVG_CSP.to_owned()));
        }
        Ok(served::file(&stored, headers).await?)
    }

    /// The sounds made at startup.
    pub(super) async fn sound(&self, call: &Call) -> Handled {
        let relative = format!(".{}", &call.url().path()["/sounds".len()..]);
        let Some(sound) = file_inside(&self.options.sounds_dir, &relative) else { return not_found() };
        Ok(served::file(&sound, vec![(CACHE_CONTROL, "public, max-age=3600".to_owned())]).await?)
    }

    /// The policy of the app's own page. The WebSocket is named under each name the page may be opened by (wss for the
    /// phone's https): Safari does not count it as 'self'.
    fn app_csp(&self) -> String {
        let (sockets, mods_frames) = self.policy(|policy| {
            let mut hosts: Vec<&String> = policy.allowed_hosts.iter().collect();
            // as today's server names them: localhost first
            hosts.sort_by_key(|host| (!host.starts_with("localhost:"), host.as_str()));
            let sockets: Vec<String> = hosts.iter().map(|host| format!("ws://{host} wss://{host}")).collect();
            let mods = self.options.mods.as_ref().map(|mods| {
                let mut phones: Vec<String> =
                    policy.allowed_origins.iter().filter(|origin| origin.starts_with("https://")).map(|origin| format!("{origin}:{PHONE_MODS_PORT}")).collect();
                phones.sort();
                format!("; frame-src 'self' http://*.localhost:{} {}", mods.port(), phones.join(" "))
            });
            (sockets.join(" "), mods.unwrap_or_default())
        });
        format!(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; media-src 'self' blob: data:; worker-src 'self' blob:; connect-src 'self' {sockets}; object-src 'none'; base-uri 'none'; frame-ancestors 'none'{mods_frames}"
        )
    }

    /// The compiled UI. Anything missing, a folder, or leading outside dist/ is the app's page.
    pub(super) async fn dist(&self, call: &Call) -> Handled {
        if self.options.dev {
            return Ok(reply::text(StatusCode::NOT_FOUND, format!("Dev mode: the UI is served by Vite on http://localhost:{}", self.options.dev_port)));
        }
        let Some(pathname) = decode_uri_component(call.url().path()) else { return Ok(reply::text(StatusCode::BAD_REQUEST, "Bad request.")) };
        let real = file_inside(&self.options.dist_dir, &format!(".{pathname}"));
        // the installed app's worker and manifest: for a browser that may open the app (the page asks them with its cookie),
        // asked again each time so a new build reaches the phone; never the shell in their place
        let pwa_file = pathname == SERVICE_WORKER || pathname == MANIFEST;
        if pwa_file && !self.authorised(call) {
            return Ok(reply::headers(reply::empty(StatusCode::UNAUTHORIZED), &[(CACHE_CONTROL, "no-store")]));
        }
        if pwa_file && real.is_none() {
            return not_found();
        }
        let file = real.unwrap_or_else(|| self.options.dist_dir.join("index.html"));
        let html = file.extension().is_some_and(|extension| extension == "html");
        // under the phone's names, a page without a device's cookie goes to /link, which says how to link it; one that
        // holds the master cookie was authorised by the old /pair link, which no longer works there: it is told so
        if html && via_of(self.host_kind(call)).is_some() && !self.authorised(call) {
            let old = self.policy(|policy| has_session_cookie(policy, &call.parts.headers));
            let mut response = reply::headers(reply::empty(StatusCode::SEE_OTHER), &[(LOCATION, if old { "/link?reason=old" } else { "/link" }), (CACHE_CONTROL, "no-store")]);
            if old {
                reply::set(&mut response, SET_COOKIE, CLEARED_SESSION_COOKIE);
            }
            return Ok(response);
        }
        let cached = if html || pwa_file { "no-cache" } else { "public, max-age=3600" };
        let mut headers = vec![(CACHE_CONTROL, cached.to_owned())];
        if html {
            headers.push((CONTENT_SECURITY_POLICY, self.app_csp()));
            headers.push((REFERRER_POLICY, "no-referrer".to_owned()));
        }
        Ok(served::file(&file, headers).await?)
    }

    /// GET /mobile-updates/manifest (Expo Updates protocol v1, iOS) and /mobile-updates/assets/<sha-256 hex>.
    pub(super) async fn mobile_update(&self, call: &Call) -> Handled {
        let Some(folder) = self.options.mobile_updates_dir.as_ref().filter(|_| matches!(call.method(), "GET" | "HEAD")) else { return not_found() };
        let path = call.url().path();
        if path == "/mobile-updates/manifest" {
            let header = |name: &str| call.header(name).unwrap_or_default();
            let update = (header("expo-platform") == "ios").then(|| latest_update(folder, &header("expo-runtime-version"))).flatten();
            let current = header("expo-current-update-id");
            let answer = manifest_answer(update.as_ref(), !header("expo-expect-signature").is_empty(), Some(current.as_str()).filter(|id| !id.is_empty()));
            let status = StatusCode::from_u16(answer.status).map_err(std::io::Error::other)?;
            let mut response = reply::text(status, answer.body);
            for (name, value) in &answer.headers {
                reply::set(&mut response, HeaderName::from_static(name), value);
            }
            return Ok(response);
        }
        let Some(hex) = path.strip_prefix("/mobile-updates/assets/").map(str::to_owned) else { return not_found() };
        // the whole file is read to check it: not on the server's one thread
        let folder = folder.clone();
        let asset = tokio::task::spawn_blocking(move || open_asset(&folder, &hex)).await.map_err(std::io::Error::other)?;
        let Some(asset) = asset else { return not_found() };
        let size = asset.size.to_string();
        Ok(reply::headers(
            reply::with_body(StatusCode::OK, reply::stream(asset.chunks())),
            &[(CONTENT_TYPE, "application/octet-stream"), (X_CONTENT_TYPE_OPTIONS, "nosniff"), (CONTENT_LENGTH, &size), (CACHE_CONTROL, "public, max-age=31536000, immutable")],
        ))
    }
}
