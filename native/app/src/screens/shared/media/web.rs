//! The system's web view of the viewer: a page, a PDF or a video, with no cookie of Snowkite's and nothing kept.
//!
//! On Linux the page is drawn by `snowkite-webview`, as the mods' pages are.

#[cfg(target_os = "linux")]
pub(in crate::screens) use crate::desktop::webview::helper::Web;

#[cfg(not(target_os = "linux"))]
pub(in crate::screens) use own::Web;

#[cfg(not(target_os = "linux"))]
mod own {
    use std::sync::mpsc::{Receiver, channel};

    use rune::{NativeView, Waker};
    use snowkite_core::state::workspace::modview::{base, bridge, leaving, stays};

    #[cfg(target_os = "windows")]
    use crate::desktop::webview;
    use crate::desktop::webview::{Heard, top_only};

    // ponytail: made as the mods' is (screens/mods/windows), which keeps its own to itself; one for both when that
    // screen is written
    /// What the sandbox of a page refuses it, kept in memory: a page not sent yet did not go through the server, which adds it.
    const STORAGE: &str = include_str!("../../../../../../server/src/web/http/page_storage.js");

    pub struct Web {
        #[cfg_attr(target_os = "macos", expect(dead_code, reason = "it is on screen as long as it is held"))]
        view: wry::WebView,
        heard: Receiver<Heard>,
    }

    impl Web {
        pub fn open(slot: &NativeView, url: &str, size: (u32, u32), waker: Option<Waker>) -> wry::Result<Self> {
            let (send, heard) = channel();
            let say = move |one| {
                if send.send(one).is_ok()
                    && let Some(wake) = &waker
                {
                    wake();
                }
            };
            let own = base(url).to_owned();
            let (said, spoken, kept, left, loaded) = (say.clone(), own.clone(), own.clone(), say.clone(), say.clone());
            #[cfg(target_os = "windows")]
            let mut context = webview::context();
            #[cfg(target_os = "windows")]
            let builder = wry::WebViewBuilder::new_with_web_context(&mut context);
            #[cfg(not(target_os = "windows"))]
            let builder = wry::WebViewBuilder::new();
            let builder = builder
                .with_url(url)
                .with_initialization_script(top_only(&bridge(&own)))
                .with_initialization_script(STORAGE)
                .with_on_page_load_handler(move |event, _| {
                    if matches!(event, wry::PageLoadEvent::Finished) {
                        loaded(Heard::Loaded);
                    }
                })
                .with_ipc_handler(move |request| {
                    // every frame has the channel: only the page itself is listened to
                    if request.uri().to_string().starts_with(&spoken) {
                        said(Heard::Said(request.into_body()));
                    }
                })
                .with_navigation_handler(move |to| stays(&to, &kept))
                .with_new_window_req_handler(move |to, _| {
                    if leaving(&to, &own) {
                        left(Heard::Left(to));
                    }
                    wry::NewWindowResponse::Deny
                })
                .with_download_started_handler(|_, _| false)
                .with_permission_handler(|_| wry::PermissionResponse::Deny)
                // the keyboard stays where it is until the page is clicked
                .with_focused(false)
                // a store of its own, empty: no cookie of Snowkite's, and nothing left on the disk
                .with_incognito(true);
            #[cfg(target_os = "macos")]
            let builder = {
                use wry::WebViewBuilderExtDarwin;
                builder.with_on_web_content_process_terminate_handler(move || say(Heard::Stopped))
            };
            let view = builder.build_as_child(slot)?;
            #[cfg(target_os = "windows")]
            webview::watch(&view, say)?;
            #[cfg(target_os = "macos")]
            {
                use wry::WebViewExtMacOS;
                // as in a browser, only a click opens a window: a script cannot fill the browser with tabs
                // SAFETY: called on the main thread, on a web view that is alive
                unsafe { view.webview().configuration().preferences().setJavaScriptCanOpenWindowsAutomatically(false) };
            }
            let web = Self { view, heard };
            web.resize(size);
            Ok(web)
        }

        /// The web view of macOS follows its holder; WebView2 is told.
        pub fn resize(&self, _size: (u32, u32)) {
            #[cfg(target_os = "windows")]
            {
                use wry::dpi::{PhysicalPosition, PhysicalSize};
                let size = PhysicalSize::new(_size.0.max(1), _size.1.max(1));
                // a page that is going away keeps its size
                let _ = self.view.set_bounds(wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() });
            }
        }

        pub fn heard(&self) -> Option<Heard> {
            self.heard.try_recv().ok()
        }
    }
}
