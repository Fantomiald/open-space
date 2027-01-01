//! What the mods' web view needs on Windows and Linux.
//!
//! Windows: the panel makes the WebView2 itself, as on macOS; here is what WebView2 does differently. Linux: the page is
//! drawn by `snowkite-webview` (`bin/`), a process of its own put in the window through X11. Snowkite therefore starts
//! without WebKitGTK and can say that it is missing, a page that dies takes nothing with it, and no loop of GTK has to
//! be turned beside the window's.

use crate::{Place, Snowkite};

#[derive(Default)]
pub struct WebView;

impl Place for WebView {
    /// The first frame comes after the window has chosen how it is drawn.
    fn poll(_: &mut Snowkite, _: f64, _: &mut rune::Tx) -> bool {
        #[cfg(any(target_os = "linux", test))]
        give_back();
        false
    }
}

/// Tells the window of a mouse button going down in the page, so that the menu closes: Rune hears nothing of it.
pub const PRESS: &str = r#"addEventListener('mousedown', () => window.ipc.postMessage('{"openSpace":"pressed"}'), true)"#;

/// Tells the window which cursor the page wants under the pointer. On macOS the window lays its own over the whole of
/// itself, pages included, so it must wear the same one.
pub const POINTS: &str = r#"(() => {
  let last = 'default';
  const tell = (cursor) => {
    if (cursor === last) return;
    last = cursor;
    window.ipc.postMessage(JSON.stringify({ openSpace: 'cursor', cursor }));
  };
  const under = ({ target }) => {
    const wanted = getComputedStyle(target).cursor;
    return wanted !== 'auto' ? wanted : target.matches('textarea, input:not([type=button], [type=checkbox], [type=radio], [type=range], [type=submit])') ? 'text' : 'default';
  };
  addEventListener('mouseover', (event) => tell(under(event)), true);
  document.addEventListener('mouseleave', () => tell('default'));
})()"#;

/// The cursor a page says it wants ([`POINTS`]); none for any other message.
pub fn pointed(message: &str) -> Option<rune::Cursor> {
    use rune::Cursor;
    let message: serde_json::Value = serde_json::from_str(message).ok()?;
    (message["openSpace"] == "cursor").then(|| match message["cursor"].as_str() {
        Some("pointer") => Cursor::Pointer,
        Some("text") => Cursor::Text,
        Some("grab") => Cursor::Grab,
        Some("grabbing") => Cursor::Grabbing,
        Some("not-allowed") => Cursor::NotAllowed,
        Some("ew-resize") => Cursor::ResizeEw,
        Some("ns-resize") => Cursor::ResizeNs,
        _ => Cursor::Default,
    })
}

/// `script`, each thing it sends the window begun with `key`. For WebKitGTK: wry names every message with the address of
/// the top page, whichever frame sent it, and a frame from elsewhere cannot read a script of the page around it.
pub fn signed(script: &str, key: &str) -> String {
    script.replace("window.ipc.postMessage(", &format!("window.ipc.postMessage('{key}'+"))
}

#[cfg(any(target_os = "linux", test))]
std::thread_local!(static ASIDE: std::cell::Cell<Option<(&'static str, std::ffi::OsString)>> = const { std::cell::Cell::new(None) });

/// Blanks the variable `name` until [`give_back`], on the same thread. Blank and not removed: its place in the
/// environment stays, so that giving it back moves nothing under a thread that reads.
#[cfg(any(target_os = "linux", test))]
fn set_aside(name: &'static str) {
    let Some(value) = std::env::var_os(name) else { return };
    // SAFETY: called while there is one thread
    unsafe { std::env::set_var(name, "") };
    ASIDE.set(Some((name, value)));
}

#[cfg(any(target_os = "linux", test))]
fn give_back() {
    if let Some((name, value)) = ASIDE.take() {
        // SAFETY: the entry is there since `set_aside`, so only its value changes; Rust's own readers take a lock
        unsafe { std::env::set_var(name, value) };
    }
}

/// What a web view tells the window.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// the page, through `window.parent.postMessage`
    Said(String),
    /// an address for the browser
    Left(String),
    /// the page came
    Loaded,
    /// what draws the page is gone
    Stopped,
}

/// Why this system can show no web view, in words for the user.
pub fn why_not() -> Option<String> {
    #[cfg(test)]
    return PRETENDED.with_borrow(Clone::clone);
    #[cfg(not(test))]
    system_why_not()
}

#[cfg(test)]
std::thread_local!(static PRETENDED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) });

/// What [`why_not`] answers to the tests of the thread.
#[cfg(test)]
pub(crate) fn pretend(why: Option<&str>) {
    PRETENDED.set(why.map(str::to_owned));
}

#[cfg(all(not(test), target_os = "macos"))]
fn system_why_not() -> Option<String> {
    None
}

#[cfg(all(not(test), target_os = "windows"))]
fn system_why_not() -> Option<String> {
    wry::webview_version().err().map(|_| "Mods need the Microsoft Edge WebView2 Runtime, which is not installed. Install it, then reload the mod.".to_owned())
}

/// Asked once: the answer is that of the window too, chosen when it opened.
#[cfg(all(not(test), target_os = "linux"))]
fn system_why_not() -> Option<String> {
    static WHY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    WHY.get_or_init(|| {
        if !has_variable("DISPLAY") {
            return Some("Mods need X11 or XWayland, and this desktop gives Snowkite neither.".to_owned());
        }
        helper::probe(&helper::program(), std::time::Duration::from_secs(5))
    })
    .clone()
}

#[cfg(all(not(test), target_os = "linux"))]
fn has_variable(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|value| !value.is_empty())
}

/// Rune draws its window with Wayland when it can, where no web view can be put in it: goes through XWayland when there
/// is one and pages can be drawn. `WAYLAND_DISPLAY` is blank only until the first frame, so that the browser and the
/// other programs started from here have it. To call first, while there is one thread.
pub fn choose_display() {
    #[cfg(all(not(test), target_os = "linux"))]
    if wants_xwayland(has_variable) && why_not().is_none() {
        set_aside("WAYLAND_DISPLAY");
        // a connection already open, which no other program could use
        // SAFETY: nothing else runs yet
        unsafe { std::env::remove_var("WAYLAND_SOCKET") };
    }
}

/// Whether the window must be drawn through XWayland for a web view to be put in it; `set` says which variables are.
#[cfg(any(target_os = "linux", test))]
fn wants_xwayland(set: impl Fn(&str) -> bool) -> bool {
    set("DISPLAY") && (set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET"))
}

/// A script for the mod's own page and none of the frames in it: WebView2 gives scripts to every frame.
pub fn top_only(script: &str) -> String {
    format!("if(window===window.top){{{script}}}")
}

/// Where WebView2 keeps its files: beside the program, its default, an installed app may not write.
#[cfg(target_os = "windows")]
pub fn context() -> wry::WebContext {
    wry::WebContext::new(std::env::var_os("LOCALAPPDATA").map(|folder| std::path::Path::new(&folder).join("Snowkite").join("WebView2")))
}

/// Says when the process that draws the page is gone: wry tells it on Apple's systems only.
#[cfg(target_os = "windows")]
pub fn watch(view: &wry::WebView, say: impl Fn(Heard) + 'static) -> wry::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
    };
    use wry::WebViewExtWindows;

    let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(move |_, failed| {
        let Some(failed) = failed else { return Ok(()) };
        let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
        // SAFETY: called by WebView2 with arguments that live until the return
        unsafe { failed.ProcessFailedKind(&mut kind)? };
        // the others (a helper of the browser, a frame, a busy page) leave the page there
        if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
            say(Heard::Stopped);
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: on the main thread, on a web view that is alive
    unsafe { view.webview().add_ProcessFailed(&handler, &mut token) }.map_err(wry::Error::from)
}

/// The page drawn by a process of its own (Linux): what the window keeps of it.
#[cfg(any(target_os = "linux", all(test, unix)))]
pub mod helper {
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{Receiver, SyncSender, channel, sync_channel};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    pub use super::Heard;

    pub struct Web {
        child: RefCell<Child>,
        orders: SyncSender<Value>,
        heard: Receiver<Heard>,
    }

    impl Web {
        /// A page at `url`, `size` pixels, in the window of `slot`; `wake` is called after each thing it says.
        #[cfg(target_os = "linux")]
        pub fn open(slot: &rune::NativeView, url: &str, size: (u32, u32), wake: Option<rune::Waker>) -> Result<Self, String> {
            use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

            let parent = match slot.window_handle().map(|handle| handle.as_raw()) {
                Ok(RawWindowHandle::Xlib(window)) => window.window,
                Ok(RawWindowHandle::Xcb(window)) => window.window.get().into(),
                _ => return Err("this window is not drawn with X11".to_owned()),
            };
            let own = snowkite_core::state::workspace::modview::base(url);
            let secret = secret();
            let scripts = [snowkite_core::state::workspace::modview::bridge(own), super::PRESS.to_owned()].map(|script| super::signed(&script, &secret));
            // on its input and not among its arguments, which anyone on the computer reads: the address holds a key
            let first = json!({ "parent": parent, "url": url, "scripts": scripts, "size": [size.0, size.1] });
            Self::start(&program(), &first, secret, move || {
                if let Some(wake) = &wake {
                    wake();
                }
            })
            .map_err(|error| error.to_string())
        }

        /// Starts `program`, told `first`; `wake` is called after each thing it says. Of what the page sends, only what
        /// begins with `secret` is heard.
        pub fn start(program: &Path, first: &Value, secret: String, wake: impl Fn() + Send + 'static) -> std::io::Result<Self> {
            let mut command = Command::new(program);
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).env("GDK_BACKEND", "x11").env_remove("SNOWKITE_PAIR");
            // WebKitGTK's DMA-BUF renderer leaves black what a menu covered, in the window wry puts the page in
            command.env("WEBKIT_DISABLE_DMABUF_RENDERER", "1").env_remove("WAYLAND_DISPLAY");
            let mut child = command.spawn()?;
            let (mut input, output) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
            // written from a thread: a helper that stops reading must not stop the window
            let (orders, queued) = sync_channel::<Value>(64);
            let _ = orders.try_send(first.clone());
            std::thread::spawn(move || {
                for order in queued {
                    if writeln!(input, "{order}").is_err() {
                        return;
                    }
                }
            });
            let (say, heard) = channel();
            std::thread::spawn(move || {
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    if let Some(one) = read(&line, &secret) {
                        if say.send(one).is_err() {
                            return;
                        }
                        wake();
                    }
                }
                if say.send(Heard::Stopped).is_ok() {
                    wake();
                }
            });
            Ok(Self { child: RefCell::new(child), orders, heard })
        }

        pub fn heard(&self) -> Option<Heard> {
            self.heard.try_recv().ok()
        }

        pub fn tell(&self, script: &str) {
            self.order(json!({ "eval": script }));
        }

        pub fn resize(&self, size: (u32, u32)) {
            self.order(json!({ "size": [size.0, size.1] }));
        }

        /// One that no longer takes orders is ended, and its end heard: nothing is left unsaid on screen.
        fn order(&self, order: Value) {
            if self.orders.try_send(order).is_err() {
                let _ = self.child.borrow_mut().kill();
            }
        }

        #[cfg(test)]
        pub fn id(&self) -> u32 {
            self.child.borrow().id()
        }
    }

    impl Drop for Web {
        fn drop(&mut self) {
            let child = self.child.get_mut();
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// What no frame can guess: std seeds these from the system's random numbers.
    #[cfg(target_os = "linux")]
    fn secret() -> String {
        use std::hash::{BuildHasher, RandomState};
        [0, 1].map(|part| format!("{:016x}", RandomState::new().hash_one(part))).concat()
    }

    /// One line of the helper; a library may write others.
    fn read(line: &str, secret: &str) -> Option<Heard> {
        let one: Value = serde_json::from_str(line).ok()?;
        if let Some(said) = one["said"].as_str() {
            said.strip_prefix(secret).map(|said| Heard::Said(said.to_owned()))
        } else if let Some(left) = one["left"].as_str() {
            Some(Heard::Left(left.to_owned()))
        } else {
            (one["loaded"] == true).then_some(Heard::Loaded)
        }
    }

    /// `snowkite-webview`, installed beside Snowkite.
    #[cfg(target_os = "linux")]
    pub fn program() -> std::path::PathBuf {
        std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("snowkite-webview"))).unwrap_or_else(|| "snowkite-webview".into())
    }

    /// Why `program` cannot draw a page here, in words for the user.
    pub fn probe(program: &Path, patience: Duration) -> Option<String> {
        let spawned =
            Command::new(program).arg("--probe").env("GDK_BACKEND", "x11").env_remove("WAYLAND_DISPLAY").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
        let Ok(mut child) = spawned else { return Some("Mods cannot be shown: snowkite-webview is not beside Snowkite.".to_owned()) };
        let end = Instant::now() + patience;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Some("Mods' web view does not answer. Start Snowkite again.".to_owned());
                }
            }
        };
        if status.success() {
            return None;
        }
        let said = child.stderr.take().and_then(|out| std::io::read_to_string(out).ok()).unwrap_or_default();
        Some(match said.split_once("error while loading shared libraries: ") {
            Some((_, rest)) => {
                let library = rest.split(':').next().unwrap_or_default();
                format!("Mods need the system's web view (WebKitGTK 4.1): {library} is missing. Install it and start Snowkite again.")
            }
            None => format!("Mods' web view does not start: {}", said.lines().last().unwrap_or("it said nothing")),
        })
    }
}

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::unbounded;
    use rune::Env;
    use snowkite_core::Part;
    use snowkite_core::net::link::{self, Link};
    use snowkite_core::state::workspace::modview::bridge;

    use super::{PRESS, set_aside, signed, top_only, wants_xwayland};
    use crate::{Snowkite, app};

    #[test]
    fn a_wayland_desktop_with_x11_beside_goes_through_it() {
        let set = |names: &'static [&str]| move |name: &str| names.contains(&name);
        assert!(wants_xwayland(set(&["DISPLAY", "WAYLAND_DISPLAY"])));
        assert!(wants_xwayland(set(&["DISPLAY", "WAYLAND_SOCKET"])));
        assert!(!wants_xwayland(set(&["DISPLAY"])), "already X11");
        assert!(!wants_xwayland(set(&["WAYLAND_DISPLAY"])), "no X11 to go through");
        assert!(!wants_xwayland(set(&[])));
    }

    #[test]
    fn all_that_the_windows_own_scripts_send_is_signed() {
        for script in [bridge("http://demo.localhost:9/mods/k3y/demo/"), PRESS.to_owned()] {
            let signed = signed(&script, "k1");
            assert!(signed.contains("window.ipc.postMessage('k1'+"), "{signed}");
            assert_eq!(signed.matches("ipc.postMessage(").count(), signed.matches("ipc.postMessage('k1'+").count(), "one goes unsigned: {signed}");
        }
    }

    #[test]
    fn the_desktops_variable_is_given_back_once_the_window_is_drawn() {
        // no other test reads this name
        const NAME: &str = "SNOWKITE_TEST_SET_ASIDE";
        // SAFETY: a name of its own, and Rust's own reads of the environment take the same lock
        unsafe { std::env::set_var(NAME, "wayland-7") };
        set_aside(NAME);
        assert_eq!(std::env::var(NAME).as_deref(), Ok(""), "blank while the window chooses");
        let (outbox, _news) = link::start(Link::parse(Some("http://127.0.0.1:9/pair?secret=made-up")).expect("a link"));
        let (_send, news) = unbounded();
        let mut rt = app(Snowkite::new(outbox, news, None, None::<Part>)).headless_runtime((800., 600.), Env { system_dark: true, scale: 1.0 });
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(std::env::var(NAME).as_deref(), Ok("wayland-7"), "a program started from here has it");
    }

    #[test]
    fn a_script_does_nothing_in_a_frame_inside_the_page() {
        assert_eq!(top_only("a()"), "if(window===window.top){a()}");
    }
}

/// The helper is stood in for by a shell script.
#[cfg(all(test, unix))]
mod helper_tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use serde_json::json;

    use super::helper::{Heard, Web, probe};

    fn script(name: &str, body: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("snowkite-webview-{}-{name}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("helper");
        fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    fn start(program: &Path) -> (Web, Receiver<()>) {
        let (woken, wakes) = channel();
        // another test writing its script keeps this one "busy" for a moment on Linux
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let woken = woken.clone();
            match Web::start(program, &json!({ "url": "u" }), "k1".to_owned(), move || {
                let _ = woken.send(());
            }) {
                Ok(web) => return (web, wakes),
                Err(error) => assert!(error.kind() == std::io::ErrorKind::ExecutableFileBusy && Instant::now() < end, "{error}"),
            }
        }
    }

    fn next(web: &Web, wakes: &Receiver<()>) -> Heard {
        loop {
            if let Some(heard) = web.heard() {
                return heard;
            }
            wakes.recv_timeout(Duration::from_secs(5)).expect("nothing more was heard");
        }
    }

    fn running(id: u32) -> bool {
        std::process::Command::new("kill").args(["-0", &id.to_string()]).stderr(std::process::Stdio::null()).status().unwrap().success()
    }

    #[test]
    fn it_is_started_to_draw_on_x11_without_what_it_has_no_use_for() {
        let program = script("env", r#"printf '{"said":"k1%s %s %s %s"}\n' "$GDK_BACKEND" "$WEBKIT_DISABLE_DMABUF_RENDERER" "${SNOWKITE_PAIR-none}" "${WAYLAND_DISPLAY-none}""#);
        let (web, wakes) = start(&program);
        assert_eq!(next(&web, &wakes), Heard::Said("x11 1 none none".to_owned()));
    }

    #[test]
    fn what_the_helper_says_is_heard_and_its_end_too() {
        let program = script(
            "says",
            r#"read first
echo '{"loaded":true}'
echo 'noise of a library'
echo '{"said":"{\"openSpace\":\"size\",\"height\":90}"}'
echo '{"said":"k1{\"openSpace\":\"ready\"}"}'
printf '{"left":%s}\n' "$(printf '%s' "$first" | sed 's/.*"url":\("[^"]*"\).*/\1/')""#,
        );
        let (web, wakes) = start(&program);
        assert_eq!(next(&web, &wakes), Heard::Loaded);
        assert_eq!(next(&web, &wakes), Heard::Said(r#"{"openSpace":"ready"}"#.to_owned()));
        assert_eq!(next(&web, &wakes), Heard::Left("u".to_owned()), "it was told the first line");
        assert_eq!(next(&web, &wakes), Heard::Stopped);
    }

    #[test]
    fn scripts_and_sizes_reach_it_as_lines_and_it_ends_with_the_page() {
        let program = script("lines", r#"read first; while read line; do printf '{"said":%s}\n' "\"k1$(printf '%s' "$line" | sed 's/"/\\"/g')\""; done"#);
        let (web, wakes) = start(&program);
        web.resize((640, 480));
        web.tell("a()");
        assert_eq!(next(&web, &wakes), Heard::Said(r#"{"size":[640,480]}"#.to_owned()));
        assert_eq!(next(&web, &wakes), Heard::Said(r#"{"eval":"a()"}"#.to_owned()));
        let id = web.id();
        assert!(running(id));
        drop(web);
        assert!(!running(id), "the helper outlived its page");
    }

    #[test]
    fn a_helper_that_stops_reading_is_ended_and_said_stopped() {
        let program = script("deaf", "exec sleep 30");
        let (web, wakes) = start(&program);
        let start = Instant::now();
        let big = "x".repeat(100_000);
        for _ in 0..200 {
            web.tell(&big);
        }
        assert!(start.elapsed() < Duration::from_secs(2), "the window waited for it");
        assert_eq!(next(&web, &wakes), Heard::Stopped);
    }

    #[test]
    fn why_a_helper_draws_nothing_is_said_in_words() {
        let patience = Duration::from_secs(2);
        assert_eq!(probe(&script("fine", "exit 0"), patience), None);
        let library = script(
            "library",
            "echo 'snowkite-webview: error while loading shared libraries: libwebkit2gtk-4.1.so.0: cannot open shared object file: No such file or directory' >&2; exit 127",
        );
        assert_eq!(probe(&library, patience).unwrap(), "Mods need the system's web view (WebKitGTK 4.1): libwebkit2gtk-4.1.so.0 is missing. Install it and start Snowkite again.");
        let broken = script("broken", "echo first >&2; echo 'cannot open display' >&2; exit 1");
        assert_eq!(probe(&broken, patience).unwrap(), "Mods' web view does not start: cannot open display");
        assert_eq!(probe(&script("mute", "exec sleep 30"), Duration::from_millis(200)).unwrap(), "Mods' web view does not answer. Start Snowkite again.");
        assert_eq!(probe(&PathBuf::from("/nowhere/snowkite-webview"), patience).unwrap(), "Mods cannot be shown: snowkite-webview is not beside Snowkite.");
    }
}
