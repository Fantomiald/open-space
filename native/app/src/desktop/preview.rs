//! What the system shows of a file the window cannot draw: a small picture of a document, of a video or of a page, and
//! the document itself in a view. macOS only: elsewhere a file shows its icon, and is saved rather than opened.

use std::io;
#[cfg(not(all(target_os = "macos", not(test))))]
use std::path::Path;
use std::path::PathBuf;

/// Whether documents (Word, Excel, HEIC...) can be shown.
pub const DOCUMENTS: bool = cfg!(target_os = "macos");

/// A file in a folder nobody else on the computer can read or guess. Both go with it.
pub struct Copy {
    folder: PathBuf,
    pub file: PathBuf,
}

impl Copy {
    /// `name`: one of ours, whose ending tells the system what it is.
    pub fn new(bytes: &[u8], name: &str) -> io::Result<Self> {
        let folder = std::env::temp_dir().join(format!("snowkite-{}", token()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&folder)?;
        let file = folder.join(name);
        let copy = Self { folder, file };
        std::fs::write(&copy.file, bytes)?;
        Ok(copy)
    }

    /// Left for another program, which reads it in its own time.
    pub fn leave(self) -> PathBuf {
        let file = self.file.clone();
        std::mem::forget(self);
        file
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// What nobody can guess: std seeds these from the system's random numbers.
pub fn token() -> String {
    use std::hash::{BuildHasher, RandomState};
    [0, 1].map(|part| format!("{:016x}", RandomState::new().hash_one(part))).concat()
}

/// A PNG of the first page of a document or of a frame of a video. Blocks: never on the drawing thread.
#[cfg(not(all(target_os = "macos", not(test))))]
pub fn thumbnail(_: &Path) -> Option<Vec<u8>> {
    None
}

#[cfg(all(target_os = "macos", not(test)))]
pub use mac::{Document, PageShot, thumbnail};

#[cfg(not(all(target_os = "macos", not(test))))]
pub use nowhere::{Document, PageShot};

#[cfg(not(all(target_os = "macos", not(test))))]
mod nowhere {
    use std::task::Poll;

    use rune::NativeView;

    pub struct PageShot;

    impl PageShot {
        pub fn start(_: &str) -> Option<Self> {
            None
        }

        pub fn poll(&mut self) -> Poll<Option<Vec<u8>>> {
            Poll::Ready(None)
        }
    }

    pub struct Document;

    impl Document {
        pub fn open(_: &NativeView, _: super::Copy) -> Option<Self> {
            None
        }
    }
}

#[cfg(all(target_os = "macos", not(test)))]
mod mac {
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::task::Poll;
    use std::time::{Duration, Instant};

    use objc2::rc::Retained;
    use objc2::runtime::ProtocolObject;
    use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSView};
    use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
    use objc2_quick_look_thumbnailing::{QLThumbnailGenerationRequest, QLThumbnailGenerationRequestRepresentationTypes, QLThumbnailGenerator};
    use objc2_quick_look_ui::{QLPreviewItem, QLPreviewView, QLPreviewViewStyle};
    use objc2_web_kit::{WKAudiovisualMediaTypes, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore};
    use rune::NativeView;
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    /// The longest side, in pixels: twice the widest a thread draws one.
    const SIDE: f64 = 800.0;
    const PAGE: NSSize = NSSize { width: 1280.0, height: 800.0 };
    /// What a page is left to draw once it loaded, then how long it is waited for in all.
    const SETTLE: Duration = Duration::from_millis(700);
    const PATIENCE: Duration = Duration::from_secs(8);

    pub fn thumbnail(file: &Path) -> Option<Vec<u8>> {
        let out = file.with_file_name("thumbnail.png");
        let url = |path: &Path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        let (send, done) = channel();
        let heard = block2::RcBlock::new(move |error: *mut NSError| {
            let _ = send.send(error.is_null());
        });
        // SAFETY: documented to be called from any thread; the block only sends
        unsafe {
            let size = NSSize { width: SIDE, height: SIDE };
            let only = QLThumbnailGenerationRequestRepresentationTypes::Thumbnail;
            let request = QLThumbnailGenerationRequest::initWithFileAtURL_size_scale_representationTypes(QLThumbnailGenerationRequest::alloc(), &url(file), size, 1.0, only);
            #[expect(deprecated, reason = "the other one asks for one more framework")]
            QLThumbnailGenerator::sharedGenerator().saveBestRepresentationForRequest_toFileAtURL_withContentType_completionHandler(
                &request,
                &url(&out),
                &NSString::from_str("public.png"),
                &heard,
            );
        }
        done.recv_timeout(Duration::from_secs(20)).ok().filter(|done| *done)?;
        std::fs::read(out).ok()
    }

    /// A page drawn out of sight, until its picture is taken.
    pub struct PageShot {
        view: Retained<WKWebView>,
        since: Instant,
        loaded: Option<Instant>,
        taken: Option<Receiver<Option<Vec<u8>>>>,
    }

    impl PageShot {
        pub fn start(url: &str) -> Option<Self> {
            let main = MainThreadMarker::new()?;
            let request = NSURLRequest::requestWithURL(&*NSURL::URLWithString(&NSString::from_str(url))?);
            // SAFETY: on the main thread, each object is alive
            let view = unsafe {
                let configuration = WKWebViewConfiguration::new(main);
                configuration.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main));
                configuration.setMediaTypesRequiringUserActionForPlayback(WKAudiovisualMediaTypes::All);
                configuration.preferences().setJavaScriptCanOpenWindowsAutomatically(false);
                let frame = NSRect { origin: NSPoint { x: 0.0, y: 0.0 }, size: PAGE };
                let view = WKWebView::initWithFrame_configuration(WKWebView::alloc(main), frame, &configuration);
                view.loadRequest(&request);
                view
            };
            Some(Self { view, since: Instant::now(), loaded: None, taken: None })
        }

        /// The PNG, or none when there is no having it.
        pub fn poll(&mut self) -> Poll<Option<Vec<u8>>> {
            if let Some(taken) = &self.taken {
                return match taken.try_recv() {
                    Ok(png) => Poll::Ready(png),
                    Err(_) if self.since.elapsed() > PATIENCE * 2 => Poll::Ready(None),
                    Err(_) => Poll::Pending,
                };
            }
            // SAFETY: on the main thread, where it was made
            if !unsafe { self.view.isLoading() } {
                self.loaded.get_or_insert_with(Instant::now);
            }
            if self.loaded.is_some_and(|loaded| loaded.elapsed() > SETTLE) || self.since.elapsed() > PATIENCE {
                let (send, taken) = channel();
                let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
                    // SAFETY: WebKit hands a live image, or null with an error
                    drop(send.send(unsafe { image.as_ref() }.and_then(png)));
                });
                // SAFETY: on the main thread, on a web view that is alive
                unsafe { self.view.takeSnapshotWithConfiguration_completionHandler(None, &done) };
                self.taken = Some(taken);
            }
            Poll::Pending
        }
    }

    fn png(image: &NSImage) -> Option<Vec<u8>> {
        let bitmap = NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?;
        // SAFETY: no property is given
        let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(png.to_vec())
    }

    /// A document in the system's own preview, for as long as it is held.
    pub struct Document {
        view: Retained<QLPreviewView>,
        _file: super::Copy,
    }

    impl Document {
        pub fn open(slot: &NativeView, file: super::Copy) -> Option<Self> {
            let main = MainThreadMarker::new()?;
            let RawWindowHandle::AppKit(handle) = slot.window_handle().ok()?.as_raw() else { return None };
            // SAFETY: the slot's container is alive while the slot is, and this is the main thread
            let holder = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
            let url = NSURL::fileURLWithPath(&NSString::from_str(&file.file.to_string_lossy()));
            // SAFETY: as above; the view is closed once, when this is dropped
            let view = unsafe {
                let view = QLPreviewView::initWithFrame_style(QLPreviewView::alloc(main), holder.bounds(), QLPreviewViewStyle::Normal)?;
                view.setShouldCloseWithWindow(false);
                view.setPreviewItem(Some(ProtocolObject::<dyn QLPreviewItem>::from_ref(&*url)));
                view
            };
            holder.addSubview(&view);
            Some(Self { view, _file: file })
        }
    }

    impl Drop for Document {
        fn drop(&mut self) {
            self.view.removeFromSuperview();
            // SAFETY: on the main thread, once
            unsafe { self.view.close() };
        }
    }
}
