//! Draws one mod's page on Linux, in a process of its own: WebKitGTK is only linked here, so a system without it still
//! starts Atrium, and a page that dies takes nothing with it. What is said both ways is in `desktop/webview.rs`, one
//! JSON a line. The first line says what to open; the end of the input ends the process.

#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    linux::run()
}

#[cfg(target_os = "linux")]
mod linux {
    use std::cell::RefCell;
    use std::io::{BufRead, Write};
    use std::process::ExitCode;

    use atrium_core::state::workspace::modview::{base, leaving, stays};
    use gtk::glib;
    use serde_json::{Value, json};
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    use wry::raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle, WindowHandle, XlibWindowHandle};
    use wry::{Rect, WebViewExtUnix};

    thread_local! {
        static VIEW: RefCell<Option<wry::WebView>> = const { RefCell::new(None) };
    }

    /// The window of Atrium the page is put in.
    struct Holder(std::ffi::c_ulong);

    impl HasWindowHandle for Holder {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            // SAFETY: an X11 window is named by a number, which the server checks at each use
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xlib(XlibWindowHandle::new(self.0))) })
        }
    }

    pub fn run() -> ExitCode {
        if let Err(error) = gtk::init() {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
        if std::env::args().any(|arg| arg == "--probe") {
            return ExitCode::SUCCESS;
        }
        let mut first = String::new();
        let open = std::io::stdin().read_line(&mut first).ok().and_then(|_| serde_json::from_str::<Value>(&first).ok());
        let Some(open) = open else { return ExitCode::FAILURE };
        match build(&open) {
            Ok(view) => VIEW.set(Some(view)),
            // the window is told by the end of this process
            Err(error) => {
                eprintln!("atrium-webview: {error}");
                return ExitCode::FAILURE;
            }
        }
        std::thread::spawn(|| {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                glib::idle_add_once(move || hear(&line));
            }
            // the page is gone, or Atrium is
            std::process::exit(0);
        });
        gtk::main();
        ExitCode::SUCCESS
    }

    fn say(one: &Value) {
        let mut out = std::io::stdout().lock();
        // nobody listens any more: the end of the input says so too
        let _ = writeln!(out, "{one}").and_then(|()| out.flush());
    }

    fn hear(line: &str) {
        let Ok(order) = serde_json::from_str::<Value>(line) else { return };
        VIEW.with_borrow(|view| {
            let Some(view) = view else { return };
            if let Some(script) = order["eval"].as_str() {
                // a page that is going away hears nothing
                let _ = view.evaluate_script(script);
            } else if let Some(size) = size(&order["size"]) {
                let _ = view.set_bounds(size);
            }
        });
    }

    fn size(of: &Value) -> Option<Rect> {
        let side = |at: usize| of[at].as_u64().map(|side| side.max(1) as u32);
        Some(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(side(0)?, side(1)?).into() })
    }

    fn build(open: &Value) -> wry::Result<wry::WebView> {
        let holder = Holder(open["parent"].as_u64().unwrap_or_default() as std::ffi::c_ulong);
        let url = open["url"].as_str().unwrap_or_default();
        let own = base(url).to_owned();
        let (spoken, kept, left) = (own.clone(), own.clone(), own);
        let mut builder = wry::WebViewBuilder::new()
            .with_url(url)
            .with_on_page_load_handler(|event, _| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    say(&json!({ "loaded": true }));
                }
            })
            .with_ipc_handler(move |request| {
                // every frame has the channel: only the mod's own page is listened to
                if request.uri().to_string().starts_with(&spoken) {
                    say(&json!({ "said": request.into_body() }));
                }
            })
            .with_navigation_handler(move |to| stays(&to, &kept))
            .with_new_window_req_handler(move |to, _| {
                if leaving(&to, &left) {
                    say(&json!({ "left": to }));
                }
                wry::NewWindowResponse::Deny
            })
            .with_download_started_handler(|_, _| false)
            .with_permission_handler(|_| wry::PermissionResponse::Deny)
            // the keyboard stays where it is until the page is clicked
            .with_focused(false)
            // nothing of it is left on the disk
            .with_incognito(true);
        for script in open["scripts"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            builder = builder.with_initialization_script(script);
        }
        if let Some(size) = size(&open["size"]) {
            builder = builder.with_bounds(size);
        }
        let view = builder.build_as_child(&holder)?;
        // the window is told by the end of this process
        webkit2gtk::WebViewExt::connect_web_process_terminated(&view.webview(), |_, _| std::process::exit(1));
        Ok(view)
    }
}
