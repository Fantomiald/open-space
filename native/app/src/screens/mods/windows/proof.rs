//! Drives the real page in the never shown window of `examples/mod_hidden.rs`, one step a second, and writes what it
//! saw under `ATRIUM_MOD_PROOF`: the page's own answers to a click and a key, its picture, a press in the page with the
//! menu open, and what is left after the page's process dies, when no page comes and after the mod is removed.
//!
//! Rune draws no frame in a hidden window, so it never puts the holder of a page into it, and neither hides it nor cuts
//! anything out of it there. The proof puts the holder in itself; the cut for the menu is tried headless instead, by
//! the tests of `modview`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSView};
use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize};
use rune::NativeView;
use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use wry::WebViewExtMacOS;

use super::{PATIENCE, Page};
use crate::Atrium;

/// A click and a key, as the page's own handlers get them, then what the page reads.
const SCRIPT: &str = "document.getElementById('count').click(); \
    document.getElementById('field').dispatchEvent(new KeyboardEvent('keydown', { key: 'a', bubbles: true })); \
    document.body.innerText";
const READ: &str = "document.body.innerText";
const PRESS: &str = "document.body.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))";
/// the step that waits for the mod to be removed
const LAST: u8 = 11;

pub struct Proof {
    folder: PathBuf,
    step: u8,
    since: Instant,
}

/// Once a frame: true when something shown was changed.
pub fn step(app: &mut Atrium) -> bool {
    if app.mod_windows.proof.is_none() {
        let (Some(folder), Some(wake)) = (std::env::var_os("ATRIUM_MOD_PROOF"), app.waker.clone()) else { return false };
        // frames go on while nothing happens
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                wake();
            }
        });
        app.mod_windows.proof = Some(Proof { folder: folder.into(), step: 0, since: Instant::now() });
    }
    never_shown();
    if let Some(page) = &app.mod_windows.page
        && !page.slot.in_window()
    {
        attach(&page.slot);
    }
    let Some(mut proof) = app.mod_windows.proof.take() else { return false };
    let waited = proof.since.elapsed();
    let done = waited >= Duration::from_secs(1) && run(app, &proof, waited);
    if done {
        proof.step += 1;
        proof.since = Instant::now();
    }
    app.mod_windows.proof = Some(proof);
    done
}

/// Nothing opens on the screen: a window that shows ends the program.
fn never_shown() {
    let Some(main) = MainThreadMarker::new() else { return };
    if NSApplication::sharedApplication(main).windows().iter().any(|window| window.isVisible()) {
        eprintln!("proof: a window is visible, quitting");
        std::process::exit(2);
    }
}

fn end(why: &str, code: i32) -> ! {
    println!("{why}");
    std::process::exit(code);
}

/// What Rune does when it draws the first frame of a window that shows: the holder of the page goes into it, where the
/// panel is.
fn attach(slot: &NativeView) {
    let Some(main) = MainThreadMarker::new() else { return };
    let windows = NSApplication::sharedApplication(main).windows();
    let Some(content) = windows.iter().find_map(|window| window.contentView()) else { return };
    let Ok(handle) = slot.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    // SAFETY: the holder is a live NSView for as long as the slot, and this is the main thread
    let holder: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let size = content.frame().size;
    holder.setFrame(NSRect::new(NSPoint::new(size.width - 320.0, 0.0), NSSize::new(320.0, size.height - 60.0)));
    content.addSubview(holder);
}

/// Still waiting for something, until it is too late.
fn wait(late: bool, why: &str) -> bool {
    if late {
        end(why, 1);
    }
    false
}

/// Does the step at hand: false while it still waits for something.
fn run(app: &mut Atrium, proof: &Proof, waited: Duration) -> bool {
    let late = waited > Duration::from_secs(20);
    let asked = app.mod_windows.page.as_ref().is_some_and(|page| page.web.is_some() && page.ready && page.watching);
    // the last step: the mod is removed by whoever runs this
    if proof.step == LAST {
        if app.mod_windows.page.is_none() {
            end("the mod removed: no page, the panel says \"No mod\"", 0);
        }
        return wait(late, "the mod was never removed");
    }
    let Some(page) = &app.mod_windows.page else { return wait(late, "no mod was told") };
    let web = page.web.as_ref().map(|web| &web.view);
    let say = |words: &'static str| move |value: String| println!("{words}: {value}");
    match proof.step {
        0 => {
            if !asked {
                return wait(late, &format!("the page never asked: in a window {}, web view {}", page.slot.in_window(), web.is_some()));
            }
            println!("the page asked for the theme and the sessions");
        }
        1 => script(web, SCRIPT, say("the page at once")),
        2 => script(web, READ, say("the page after a click and a key")),
        3 => {
            if let Some(web) = web {
                snapshot(web, proof.folder.join("mod.png"));
            }
            println!("the page loaded: {}", page.loaded);
            app.mod_windows.menu = true;
        }
        4 => script(web, PRESS, |_| {}),
        5 => println!("the menu after a press in the page: {}", if app.mod_windows.menu { "open" } else { "closed" }),
        6 => {
            let Some(web) = web else { return false };
            // SAFETY: a private getter of a live WKWebView, in a debug proof only
            let process: i32 = unsafe { msg_send![&*web.webview(), _webProcessIdentifier] };
            if process <= 0 {
                end("the page has no process to end", 1);
            }
            println!("ending the page's process");
            let _ = std::process::Command::new("/bin/kill").args(["-9", &process.to_string()]).status();
        }
        7 => {
            // first the line, then the menu's reload, then the new page asks again
            if let Some(trouble) = app.mod_windows.trouble.clone() {
                println!("the panel says: {trouble}");
                app.mod_windows.follow(&app.state, true);
                return false;
            }
            if !asked {
                return wait(late, "after its process ended: no line, or no new page");
            }
            script(web, READ, say("the reloaded page"));
        }
        8 => {
            // a page nothing serves: the port is closed
            app.mod_windows.page = Some(Page { name: page.name.clone(), url: "http://127.0.0.1:1/mods/none/".to_owned(), ..Page::default() });
        }
        9 => {
            if !page.stuck(Instant::now()) {
                return wait(waited > PATIENCE * 2, "a page nothing serves: no line");
            }
            println!("a page nothing serves: the panel says it is not loading");
            app.mod_windows.follow(&app.state, true);
        }
        _ => {
            if !asked {
                return wait(late, "after the page that never came: no new page");
            }
            println!("remove the mod now");
        }
    }
    true
}

/// Runs `code` in the page and hands on what it returns.
fn script(web: Option<&wry::WebView>, code: &str, said: impl Fn(String) + Send + 'static) {
    if let Some(Err(error)) = web.map(|web| web.evaluate_script_with_callback(code, said)) {
        println!("the page could not be asked: {error}");
    }
}

fn snapshot(web: &wry::WebView, file: PathBuf) {
    let done = block2::RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit hands a live image, or null with an error
        let written = unsafe { image.as_ref() }.and_then(png).is_some_and(|png| std::fs::write(&file, png).is_ok());
        println!("{}: {}", file.display(), if written { "written" } else { "not written" });
    });
    // SAFETY: called on the main thread, on a web view that is alive
    unsafe { web.webview().takeSnapshotWithConfiguration_completionHandler(None, &done) };
}

fn png(image: &NSImage) -> Option<Vec<u8>> {
    let bitmap = NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?;
    // SAFETY: no property is given
    let png = unsafe { bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    Some(png.to_vec())
}
