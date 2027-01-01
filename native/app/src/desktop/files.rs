//! Links, files and folders, handed to the system.
//!
//! A file a session sent lives on the server (of this computer or of a machine): its `address` is one of
//! [`snowkite_core::net::files`], fetched with the cookie of the pair link. The web view that shows it is given the
//! bytes alone, under a scheme of its own: it never has the cookie nor Snowkite's address.

#[cfg(any(target_os = "macos", target_os = "windows", test))]
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rune::{Cx, El, FileDialogOptions, NativeView, SharedWindowSpec, Tx, Waker, col, el, text};
use snowkite_core::net::files::Failure;
use snowkite_core::net::link::Link;
use snowkite_core::words::t;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
use wry::http::Response;

use crate::{Place, Snowkite};

/// What the server answered, filled in off the drawing thread.
type Arrived = Arc<Mutex<Option<Result<Vec<u8>, Failure>>>>;

#[derive(Default)]
pub struct SystemFiles {
    open: HashMap<String, OpenFile>,
    /// the copies that could not be saved, waiting to be said
    failed: Arc<Mutex<Vec<(String, Unsaved)>>>,
}

enum Unsaved {
    Fetch(Failure),
    Write(std::io::Error),
}

#[derive(Default)]
// a file is saved, not shown, on Linux
#[cfg_attr(target_os = "linux", allow(dead_code))]
struct OpenFile {
    title: String,
    kind: Kind,
    arrived: Arrived,
    bytes: Arc<Vec<u8>>,
    slot: NativeView,
    trouble: Option<String>,
    shown: bool,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    web: Option<wry::WebView>,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    size: (u32, u32),
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    awaited: bool,
    /// addresses clicked in the page, for the browser
    left: Arc<Mutex<Vec<String>>>,
}

/// What a file window can show.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Kind {
    #[default]
    Page,
    Pdf,
}

fn kind_of(address: &str) -> Option<Kind> {
    let path = address.split('?').next().unwrap_or_default();
    match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "html" | "htm" => Some(Kind::Page),
        "pdf" => Some(Kind::Pdf),
        _ => None,
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
/// The one address of a file window. WebView2 names a scheme of ours this way.
const OWN: &str = if cfg!(windows) { "http://sent.localhost/file" } else { "sent://localhost/file" };

#[cfg(any(target_os = "macos", target_os = "windows", test))]
/// The policy of a sent page, `page_csp` of server/src/web/http/served.rs: an origin of its own, the web and nothing of Snowkite.
const PAGE_POLICY: &str = "sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms; default-src https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https:; frame-ancestors 'self'; base-uri 'none'";

#[cfg(any(target_os = "macos", target_os = "windows"))]
/// A click on a web link asks for a window, which goes to the browser: the file stays where it is.
const LINKS_OUT: &str = "addEventListener('click', function (e) { var a = e.target.closest && e.target.closest('a[href]'); if (a && /^https?:/i.test(a.href)) { e.preventDefault(); window.open(a.href) } }, true)";

#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn answer(kind: Kind, bytes: Arc<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let builder = Response::builder().header("X-Content-Type-Options", "nosniff");
    let builder = match kind {
        Kind::Page => builder.header("Content-Type", "text/html; charset=utf-8").header("Content-Security-Policy", PAGE_POLICY).header("Referrer-Policy", "no-referrer"),
        Kind::Pdf => builder.header("Content-Type", "application/pdf"),
    };
    // fixed names and values: it cannot fail
    builder.body(Cow::Owned(bytes.to_vec())).unwrap_or_default()
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
// ponytail: wry asks for frames too and does not say which is which, so a page's own web frames stay empty
fn stays(to: &str) -> bool {
    to.split('#').next() == Some(OWN) || to == "about:blank"
}

impl Place for SystemFiles {
    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let failed = std::mem::take(&mut *app.system_files.failed.lock().unwrap_or_else(PoisonError::into_inner));
        let mut changed = !failed.is_empty();
        // taken here and not by the file's own window: a change made by the main window is what redraws the others
        let mut left = vec![];
        for file in app.system_files.open.values_mut() {
            if let Some(arrived) = file.arrived.lock().unwrap_or_else(PoisonError::into_inner).take() {
                match arrived {
                    Ok(bytes) => (file.bytes, file.shown) = (Arc::new(bytes), true),
                    Err(failure) => file.trouble = Some(said(&failure).to_owned()),
                }
                changed = true;
            }
            left.append(&mut file.left.lock().unwrap_or_else(PoisonError::into_inner));
        }
        for url in left {
            open_link(&url, tx);
        }
        for (name, why) in failed {
            let why = match why {
                Unsaved::Fetch(failure) => said(&failure).to_owned(),
                Unsaved::Write(error) => error.to_string(),
            };
            app.warn(&format!("{name}: {why}"), tx);
        }
        changed
    }
}

/// Why the server gave no file, in words for the user.
fn said(failure: &Failure) -> &'static str {
    match failure {
        Failure::NotFound | Failure::Vanished => t().session.explorer.missing,
        Failure::Unreachable => t().common.notices.not_connected,
        _ => t().session.feed.viewer.unreadable,
    }
}

/// Asks the server for a file off the drawing thread, hands the answer to `then` there, and wakes the window.
fn fetch(link: &Link, address: String, waker: Option<Waker>, then: impl FnOnce(Result<Vec<u8>, Failure>) + Send + 'static) {
    let answer = link.fetch(address);
    std::thread::spawn(move || {
        then(futures::executor::block_on(answer).unwrap_or(Err(Failure::Unreachable)));
        if let Some(wake) = waker {
            wake();
        }
    });
}

/// Opens an http or https link in the browser, and nothing else; false when it was refused.
pub fn open_link(url: &str, tx: &mut Tx) -> bool {
    let web = url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
    web && tx.open_url(url).is_ok()
}

/// False when OFFICE_ROOTS fixed the folders of the server: the picker is not to be offered.
pub fn can_pick_folder(app: &Snowkite) -> bool {
    !app.state.store.roots_locked()
}

/// Asks for a folder; `picked` is told the one chosen, and nothing when the question is closed.
pub fn pick_folder(app: &mut Snowkite, tx: &mut Tx, picked: fn(&mut Snowkite, &Path, &mut Tx)) {
    if !can_pick_folder(app) {
        return;
    }
    tx.open_folder(FileDialogOptions::default(), move |app, result, tx| match result {
        Ok(Some(path)) if path.is_dir() => picked(app, &app.server.folder(path), tx),
        Ok(Some(path)) => app.warn(&format!("{}: {}", path.display(), t().session.explorer.missing), tx),
        Ok(None) => {}
        Err(error) => app.warn(&error.to_string(), tx),
    });
}

/// Shows a file in its folder.
pub fn reveal(app: &mut Snowkite, path: &Path, tx: &mut Tx) {
    if !path.exists() {
        app.warn(&format!("{}: {}", path.display(), t().session.explorer.missing), tx);
    } else if let Err(error) = rune::reveal_path(path) {
        app.warn(&error.to_string(), tx);
    }
}

fn file_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let Some(file) = cx.window_key().and_then(|key| app.system_files.open.get(key)) else {
        return el();
    };
    let said = |words: String| col().w_full().h_full().padding(24.0).child(text(words).wrap());
    let body = if let Some(trouble) = &file.trouble {
        said(trouble.clone())
    } else if !file.shown {
        said(t().session.feed.viewer.loading.to_owned())
    } else {
        let holder = el().key("file-page").w_full().h_full().native_view(&file.slot);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        let holder = holder.on_layout_tx(|app: &mut Snowkite, [_, _, width, height], tx| {
            let size = ((width * tx.scale()).round() as u32, (height * tx.scale()).round() as u32);
            if let Some(file) = tx.window_key().and_then(|key| app.system_files.open.get_mut(key)) {
                file.size = size;
                // WebView2 is told its size, the web view of macOS follows its holder
                #[cfg(target_os = "windows")]
                if let Some(web) = &file.web {
                    resize(web, size);
                }
            }
        });
        holder
    };
    col().role("document").label(file.title.clone()).w_full().h_full().child(body)
}

#[cfg(target_os = "windows")]
fn resize(web: &wry::WebView, size: (u32, u32)) {
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    let size = PhysicalSize::new(size.0.max(1), size.1.max(1));
    // a window that is closing keeps its size
    let _ = web.set_bounds(wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() });
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn open_web(file: &OpenFile, waker: Option<Waker>) -> wry::Result<wry::WebView> {
    #[cfg(target_os = "windows")]
    let mut context = crate::desktop::webview::context();
    #[cfg(target_os = "windows")]
    let builder = wry::WebViewBuilder::new_with_web_context(&mut context);
    #[cfg(target_os = "macos")]
    let builder = wry::WebViewBuilder::new();
    let (kind, bytes, left) = (file.kind, file.bytes.clone(), file.left.clone());
    let web = builder
        .with_custom_protocol("sent".to_owned(), move |_, _| answer(kind, bytes.clone()))
        .with_url("sent://localhost/file")
        .with_initialization_script(crate::desktop::webview::top_only(LINKS_OUT))
        .with_navigation_handler(|to| stays(&to))
        .with_new_window_req_handler(move |to, _| {
            left.lock().unwrap_or_else(PoisonError::into_inner).push(to);
            if let Some(wake) = &waker {
                wake();
            }
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false)
        .with_permission_handler(|_| wry::PermissionResponse::Deny)
        .with_incognito(true)
        .build_as_child(&file.slot)?;
    #[cfg(target_os = "macos")]
    {
        use wry::WebViewExtMacOS;
        // only a click opens a window: a script cannot fill the browser with tabs
        // SAFETY: called on the main thread, on a web view that is alive
        unsafe { web.webview().configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false) };
    }
    #[cfg(target_os = "windows")]
    resize(&web, file.size);
    Ok(web)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn file_poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
    let Some(key) = tx.window_key().map(str::to_owned) else {
        return false;
    };
    let Some(file) = app.system_files.open.get_mut(&key) else {
        return false;
    };
    let mut changed = false;
    if file.shown && file.web.is_none() && file.trouble.is_none() {
        if file.slot.in_window() {
            match open_web(file, app.waker.clone()) {
                Ok(web) => file.web = Some(web),
                Err(error) => file.trouble = Some(format!("{} ({error})", t().session.feed.viewer.unreadable)),
            }
            changed = true;
        } else if !file.awaited {
            // the holder is put in the window after this frame, and nothing says when
            file.awaited = true;
            tx.after_presented(move |app: &mut Snowkite, outcome, _| {
                let Some(file) = app.system_files.open.get_mut(&key) else {
                    return;
                };
                if outcome == rune::PresentedOutcome::Discarded {
                    file.awaited = false;
                } else if file.slot.in_window() {
                    file.awaited = false;
                    if let Some(wake) = &app.waker {
                        wake();
                    }
                }
            });
        }
    }
    changed
}

fn file_close(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(key) = tx.window_key() {
        app.system_files.open.remove(key);
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// A sent file (a PDF or a page) in a window of the app; `title` is its own name.
pub fn open_file(app: &mut Snowkite, address: String, title: &str, tx: &mut Tx) {
    let Some(kind) = kind_of(&address) else {
        app.warn(&format!("{title}: {}", t().session.explorer.binary), tx);
        return;
    };
    // ponytail: no web view in a Linux window without the mods' helper program: the file is saved to be read
    if cfg!(all(target_os = "linux", not(test))) {
        save_as(address, title, tx);
        return;
    }
    let Some(link) = app.link.clone() else {
        app.warn(t().common.notices.not_connected, tx);
        return;
    };
    let file = OpenFile { title: title.to_owned(), kind, ..OpenFile::default() };
    let arrived = file.arrived.clone();
    fetch(&link, address, app.waker.clone(), move |answer| *arrived.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer));
    let key = format!("file:{}", NEXT.fetch_add(1, Ordering::Relaxed));
    app.system_files.open.insert(key.clone(), file);
    let mut spec = SharedWindowSpec::new(key, title.to_owned(), (1100.0, 800.0), file_view).on_close(file_close);
    spec.color_scheme = rune::ColorScheme::Dark;
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let spec = spec.poll(file_poll);
    // not `window::dress`, made for a session taken out: always above, without buttons, with a close of its own
    tx.open_shared_window(spec);
}

/// Asks where to save a copy of a sent file.
pub fn save_as(address: String, title: &str, tx: &mut Tx) {
    let name = title.rsplit(['/', '\\']).next().unwrap_or(title).to_owned();
    let options = FileDialogOptions { file_name: Some(name.clone()), ..FileDialogOptions::default() };
    tx.save_file(options, move |app: &mut Snowkite, result, tx| match result {
        Ok(Some(destination)) => {
            let Some(link) = app.link.clone() else {
                app.warn(t().common.notices.not_connected, tx);
                return;
            };
            let failed = app.system_files.failed.clone();
            fetch(&link, address, app.waker.clone(), move |answer| {
                let written = answer.map_err(Unsaved::Fetch).and_then(|bytes| write_whole(&destination, &bytes).map_err(Unsaved::Write));
                if let Err(why) = written {
                    failed.lock().unwrap_or_else(PoisonError::into_inner).push((name, why));
                }
            });
        }
        Ok(None) => {}
        Err(error) => app.warn(&error.to_string(), tx),
    });
}

/// Written beside, then put in place: what was at `destination` stays whole until the new file is.
fn write_whole(destination: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let beside: PathBuf = destination.with_file_name(format!(".snowkite-save-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let written = std::fs::write(&beside, bytes).and_then(|()| std::fs::rename(&beside, destination));
    if written.is_err() {
        // it may never have been made
        let _ = std::fs::remove_file(&beside);
    }
    written
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use rune::FileDialogKind;
    use serde_json::json;
    use snowkite_core::net::link::Link;

    use super::*;
    use crate::testing::{Window, nowhere};

    thread_local! {
        static PICKED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    }

    fn picked(_: &mut Snowkite, path: &Path, _: &mut Tx) {
        PICKED.with_borrow_mut(|picked| picked.push(path.to_path_buf()));
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("snowkite-system-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// A stand-in server: it pairs, then answers each file with `status` and `body`, saying `length` bytes.
    /// The addresses asked, with the head of each request, are kept.
    fn serving(status: &'static str, body: &'static [u8], length: usize) -> (Link, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let heard = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = BufReader::new(stream.unwrap());
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") && stream.read_line(&mut head).unwrap() > 0 {}
                let mut stream = stream.into_inner();
                if head.starts_with("GET /pair") {
                    write!(stream, "HTTP/1.1 303 See Other\r\nSet-Cookie: poste_session=k\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    heard.lock().unwrap().push(head);
                    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
                    stream.write_all(body).unwrap();
                }
            }
        });
        (link, asked)
    }

    fn window(link: Link) -> Window {
        let mut window = Window::new(nowhere().0);
        window.rt.state.link = Some(link);
        window
    }

    fn frames(window: &mut Window) {
        for _ in 0..3 {
            window.frame();
            for id in window.rt.core_mut().take_after_presented() {
                window.rt.core_mut().answer_after_presented(id, rune::PresentedOutcome::Presented(None));
            }
        }
    }

    /// Frames until `done`, for what comes from another thread.
    fn until(window: &mut Window, mut done: impl FnMut(&mut Window) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(window) {
            assert!(Instant::now() < end, "nothing came");
            std::thread::sleep(Duration::from_millis(5));
            frames(window);
        }
    }

    fn toasts(window: &Window) -> String {
        window.rt.state.state.desk.ui().toasts.iter().map(|toast| toast.text.clone()).collect::<Vec<_>>().join("\n")
    }

    /// The accessibility tree and the holders of the only file window.
    fn file_window(window: &mut Window) -> (String, usize) {
        let key = window.rt.shared_window_keys().first().expect("a file window").to_string();
        window
            .rt
            .with_window(&key, |other| {
                other.frame(1.0 / 60.0);
                other.frame(1.0 / 60.0);
                (other.accessibility_json().to_string(), other.native_views().len())
            })
            .expect("the window")
    }

    /// The runtime of the tests stands in for the dialogs, with or without them: only the feature says that the app has the real ones.
    #[test]
    fn the_app_is_built_with_the_dialogs_of_the_system() {
        let rune = include_str!("../../Cargo.toml").lines().skip_while(|line| !line.starts_with("rune = ")).take_while(|line| *line != "] }");
        assert!(rune.collect::<String>().contains("\"native-file-dialog\""), "choosing a file or a folder would only give an error");
    }

    #[test]
    fn only_http_and_https_links_open() {
        let mut window = Window::new(nowhere().0);
        for url in ["file:///etc/hosts", "javascript:alert(1)", "mailto:a@example.com", "made-up://open", "/relative"] {
            let mut accepted = true;
            window.rt.update(|_, tx| accepted = open_link(url, tx));
            window.rt.frame(1.0 / 60.0);
            assert!(!accepted, "{url} was accepted");
            assert!(window.rt.take_url_requests().is_empty(), "{url} opened");
        }
        for url in ["https://example.com/a", "HTTP://example.com/b"] {
            let mut accepted = false;
            window.rt.update(|_, tx| accepted = open_link(url, tx));
            window.rt.frame(1.0 / 60.0);
            assert!(accepted, "{url} was refused");
            assert_eq!(window.rt.take_url_requests(), [url.to_lowercase()]);
        }
    }

    #[test]
    fn folders_fixed_by_the_environment_hide_the_picker() {
        let mut window = Window::new(nowhere().0);
        assert!(can_pick_folder(&window.rt.state));
        window.hears(&json!({ "t": "hello", "roots": ["/tmp/made-up"], "rootsLocked": true, "sessions": [] }));
        assert!(!can_pick_folder(&window.rt.state));
        window.rt.update(|app, tx| pick_folder(app, tx, picked));
        assert!(window.rt.file_dialog().is_none());
    }

    #[test]
    fn cancelling_the_folder_picker_calls_back_nothing() {
        PICKED.with_borrow_mut(Vec::clear);
        let mut window = Window::new(nowhere().0);
        window.rt.update(|app, tx| pick_folder(app, tx, picked));
        assert_eq!(window.rt.file_dialog().map(|(kind, _)| kind), Some(FileDialogKind::Folder));
        window.rt.resolve_file_dialog(None).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert!(PICKED.with_borrow(|picked| picked.is_empty()));
    }

    #[test]
    fn the_folder_picker_keeps_accents_quotes_and_spaces() {
        PICKED.with_borrow_mut(Vec::clear);
        let folder = folder("é 'quoted' space");
        let mut window = Window::new(nowhere().0);
        window.rt.update(|app, tx| pick_folder(app, tx, picked));
        window.rt.resolve_file_dialog(Some(folder.clone())).unwrap();
        window.rt.frame(1.0 / 60.0);
        assert_eq!(PICKED.with_borrow(Clone::clone), std::slice::from_ref(&folder));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_folder_gone_is_said_when_asked_to_show_it() {
        let mut window = Window::new(nowhere().0);
        let gone = folder("reveal").join("gone é 'quoted' space.txt");
        window.rt.update(|app, tx| reveal(app, &gone, tx));
        window.rt.frame(1.0 / 60.0);
        assert!(toasts(&window).contains(t().session.explorer.missing), "{}", toasts(&window));
    }

    #[test]
    fn a_sent_file_comes_with_the_cookie_and_shows_in_a_window_that_drops_it_when_closed() {
        let (link, asked) = serving("200 OK", b"<title>Made up</title>", 22);
        let mut window = window(link);
        window.rt.update(|app, tx| open_file(app, "/attachments/ab.html".into(), "page é 'quoted' space.html", tx));
        frames(&mut window);
        until(&mut window, |window| file_window(window).1 == 1);
        assert!(file_window(&mut window).0.contains("page é 'quoted' space.html"));
        let head = asked.lock().unwrap()[0].to_lowercase();
        assert!(head.starts_with("get /attachments/ab.html ") && head.contains("cookie: poste_session=k"), "{head}");
        let key = window.rt.shared_window_keys()[0].to_string();
        assert!(window.rt.request_close_window(&key));
        assert!(window.rt.state.system_files.open.is_empty());
    }

    /// Rune redraws the other windows when the main one changes what they share: nothing else wakes a file window.
    #[test]
    fn the_main_window_takes_what_arrives_for_a_file_window() {
        let (link, _) = serving("200 OK", b"%PDF", 4);
        let mut window = window(link);
        window.rt.update(|app, tx| open_file(app, "/attachments/a.pdf".into(), "a.pdf", tx));
        until(&mut window, |window| window.rt.state.system_files.open.values().all(|file| file.shown));
    }

    #[test]
    fn a_file_the_server_no_longer_has_is_said_in_its_window() {
        let (link, _) = serving("404 Not Found", b"", 0);
        let mut window = window(link);
        window.rt.update(|app, tx| open_file(app, "/attachments/gone.pdf".into(), "gone.pdf", tx));
        frames(&mut window);
        until(&mut window, |window| file_window(window).0.contains(t().session.explorer.missing));
        assert_eq!(file_window(&mut window).1, 0);
    }

    #[test]
    fn a_window_waiting_for_a_server_that_never_answers_says_so_and_closes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let mut window = window(link);
        window.rt.update(|app, tx| open_file(app, "/attachments/a.pdf".into(), "a.pdf", tx));
        frames(&mut window);
        assert!(file_window(&mut window).0.contains(t().session.feed.viewer.loading));
        let key = window.rt.shared_window_keys()[0].to_string();
        assert!(window.rt.request_close_window(&key));
        assert!(window.rt.state.system_files.open.is_empty());
    }

    #[test]
    fn what_cannot_be_shown_is_not_asked_for() {
        let (link, asked) = serving("200 OK", b"", 0);
        let mut window = window(link);
        window.rt.update(|app, tx| open_file(app, "/attachments/active.svg".into(), "active.svg", tx));
        frames(&mut window);
        assert!(window.rt.shared_window_keys().is_empty());
        assert!(!toasts(&window).is_empty());
        assert!(asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_page_is_served_sandboxed_by_a_header_and_a_pdf_as_one() {
        let page = answer(kind_of("/attachments/a.HTML").unwrap(), Arc::new(b"<script></script>".to_vec()));
        let policy = page.headers()["Content-Security-Policy"].to_str().unwrap();
        assert!(policy.starts_with("sandbox allow-scripts allow-popups allow-popups-to-escape-sandbox allow-forms;"), "{policy}");
        assert!(!policy.contains("allow-same-origin") && !policy.contains("allow-top-navigation"));
        assert_eq!(page.headers()["Content-Type"], "text/html; charset=utf-8");
        assert_eq!(&page.body()[..], b"<script></script>");
        let pdf = answer(kind_of("/machines/abcd1234/uploads/0123/a%20b.pdf").unwrap(), Arc::default());
        assert_eq!(pdf.headers()["Content-Type"], "application/pdf");
        assert!(kind_of("/attachments/a.svg").is_none() && kind_of("/attachments/pdf").is_none());
    }

    #[test]
    fn a_file_window_stays_on_its_own_file() {
        assert!(stays(OWN) && stays(&format!("{OWN}#part")) && stays("about:blank"));
        for to in ["https://example.com/", "file:///etc/passwd", "http://127.0.0.1:4848/", "sent://localhost/other"] {
            assert!(!stays(to), "{to}");
        }
    }

    fn save(window: &mut Window, destination: Option<&Path>) {
        window.rt.update(|_, tx| save_as("/attachments/ab.txt".into(), "out/é 'quoted' space.txt", tx));
        let (kind, options) = window.rt.file_dialog().expect("the save dialog");
        assert_eq!(kind, FileDialogKind::Save);
        assert_eq!(options.file_name.as_deref(), Some("é 'quoted' space.txt"));
        window.rt.resolve_file_dialog(destination.map(Path::to_path_buf)).unwrap();
        window.rt.frame(1.0 / 60.0);
    }

    fn names(folder: &Path) -> Vec<String> {
        std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn save_as_writes_the_file_the_server_gives() {
        let folder = folder("save");
        let destination = folder.join("copy é 'quoted' space.txt");
        std::fs::write(&destination, "old").unwrap();
        let (link, _) = serving("200 OK", b"made up contents", 16);
        let mut window = window(link);
        save(&mut window, Some(&destination));
        until(&mut window, |_| std::fs::read_to_string(&destination).unwrap() == "made up contents");
        assert_eq!(names(&folder).len(), 1);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn cancelling_save_as_asks_the_server_nothing() {
        let (link, asked) = serving("200 OK", b"", 0);
        let mut window = window(link);
        save(&mut window, None);
        std::thread::sleep(Duration::from_millis(100));
        assert!(asked.lock().unwrap().is_empty());
    }

    #[test]
    fn a_save_that_fails_is_said_and_keeps_what_was_there() {
        // a file gone, and an answer cut in the middle
        for (status, body, length, words) in [("404 Not Found", &b""[..], 0, t().session.explorer.missing), ("200 OK", b"half", 100, t().common.notices.not_connected)] {
            let folder = folder("save-fails");
            let destination = folder.join("kept.txt");
            std::fs::write(&destination, "keep me").unwrap();
            let (link, _) = serving(status, body, length);
            let mut window = window(link);
            save(&mut window, Some(&destination));
            until(&mut window, |window| !toasts(window).is_empty());
            assert!(toasts(&window).contains(words), "{}", toasts(&window));
            assert!(toasts(&window).contains("é 'quoted' space.txt"), "{}", toasts(&window));
            assert_eq!(std::fs::read_to_string(&destination).unwrap(), "keep me");
            assert_eq!(names(&folder), ["kept.txt"]);
            std::fs::remove_dir_all(folder).unwrap();
        }
    }

    #[test]
    fn a_folder_that_cannot_be_written_to_is_said() {
        let (link, _) = serving("200 OK", b"made up", 7);
        let mut window = window(link);
        save(&mut window, Some(&folder("unwritable").join("no such folder").join("a.txt")));
        until(&mut window, |window| !toasts(window).is_empty());
    }
}
