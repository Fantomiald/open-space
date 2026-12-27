//! Drives two real pages at once in the never shown window of `examples/mod_hidden.rs`, ten steps a second, and writes
//! what it saw. `SNOWKITE_MOD_PROOF` is a folder for the pictures, `SNOWKITE_MOD_OFFICE` the `office` folder of the
//! throwaway server (`tools/serve.ts` prints where its data is): two mods are written there. With `SNOWKITE_DATA`, what
//! the pages keep is kept; a second run with `SNOWKITE_MOD_AGAIN=1` finds it again.
//!
//! Rune shows no frame of a hidden window, and may draw a few or none: nothing puts the holders of the pages in it,
//! hides them or cuts a menu out of them. The proof holds the pages and puts them there itself; the rest is in `tests`, headless.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::{MainThreadMarker, msg_send};
use objc2_app_kit::{NSApplication, NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSView};
use objc2_foundation::{NSDictionary, NSError, NSPoint, NSRect, NSSize};
use rune::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rune::{NativeView, Tx};
use snowkite_core::protocol::{ClientMessage, ModEnvValue, ModSettings};
use wry::WebViewExtMacOS;

use super::{WINDOW, listed, page};
use crate::Snowkite;

const MODS: [&str; 2] = ["proof-left", "proof-right"];
/// The page of both mods: `R` holds what it was given.
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Proof</title>
<link rel="stylesheet" href="/mod-kit/kit.css"><script src="/mod-kit/kit.js"></script>
<h1>Proof</h1><p id="said">Waiting</p>
<script>
  const R = window.R = { refreshed: 0 };
  OpenSpace.ready.then(() => { R.theme = getComputedStyle(document.documentElement).getPropertyValue('--color-text').trim(); });
  for (const name of ['sessions', 'quota', 'costs', 'pipeline']) OpenSpace.watch(name, (value) => { R[name] = Array.isArray(value) ? value.length : value === null ? 'nothing' : value.name ?? 'something'; });
  OpenSpace.onRefresh(async () => { R.refreshed += 1; });
  setInterval(() => { document.getElementById('said').textContent = JSON.stringify(R); }, 200);
</script>"#;
const SAID: &str = "JSON.stringify(window.R)";
/// Tries to read Snowkite's own address and the other mod's; `K` is this mod's key, which opens nothing else.
const REACH: &str = r#"(() => {
  if (window.X) return JSON.stringify(window.X);
  window.X = {};
  const port = location.port, key = location.pathname.split('/')[2], other = location.hostname.startsWith('proof-left') ? 'proof-right' : 'proof-left';
  const read = (name, address) => fetch(address, { credentials: 'include' }).then(async (answer) => { X[name] = answer.ok ? 'READ ' + (await answer.text()).slice(0, 40) : 'refused ' + answer.status; }, () => { X[name] = 'refused'; });
  read('snowkite', SNOWKITE + '/'); read('sessions', SNOWKITE + '/api/sessions');
  read('other', `http://${other}.localhost:${port}/mods/${key}/${other}/index.html`);
  read('otherHere', `/mods/${key}/${other}/index.html`);
  try {
    const socket = new WebSocket(SNOWKITE.replace('http', 'ws') + '/ws');
    socket.onopen = () => { X.socket = 'OPEN'; }; socket.onerror = () => { X.socket = 'refused'; };
  } catch { X.socket = 'refused at once'; }
  return '';
})()"#;

pub struct Proof {
    folder: PathBuf,
    office: PathBuf,
    again: bool,
    step: u8,
    since: Instant,
    /// the step at hand did what it does once
    begun: bool,
    /// what was written, each once
    written: RefCell<Vec<String>>,
    /// the last answer of a page to each thing asked
    answers: Rc<RefCell<HashMap<(String, String), String>>>,
    number: Option<u64>,
}

/// Once a frame: true when something shown was changed.
pub fn step(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.mod_windows.proof.is_none() {
        let (Some(folder), Some(office), Some(wake)) = (std::env::var_os("SNOWKITE_MOD_PROOF"), std::env::var_os("SNOWKITE_MOD_OFFICE"), app.waker.clone()) else { return false };
        // frames go on while nothing happens
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(100));
                wake();
            }
        });
        if let Some(data) = crate::desktop::old_data::own_folder() {
            app.remember(&data);
        }
        let again = std::env::var_os("SNOWKITE_MOD_AGAIN").is_some();
        let proof = Proof {
            folder: folder.into(),
            office: office.into(),
            again,
            step: 0,
            since: Instant::now(),
            begun: false,
            written: RefCell::default(),
            answers: Rc::default(),
            number: None,
        };
        app.mod_windows.proof = Some(proof);
    }
    never_shown();
    for (at, slot) in app.mod_windows.pages.slots().iter().enumerate().filter(|(_, slot)| !slot.in_window()) {
        attach(slot, at);
    }
    let Some(mut proof) = app.mod_windows.proof.take() else { return false };
    let done = proof.run(app, tx);
    if done {
        proof.step += 1;
        proof.since = Instant::now();
        proof.begun = false;
    } else if proof.since.elapsed() > Duration::from_secs(20) {
        proof.answers.borrow().iter().for_each(|((id, code), said)| println!("last, {id}, {}: {said}", code.lines().next().unwrap_or_default()));
        end(&format!("step {} never ended; the left page: {:?}; {:?}", proof.step, proof.asked(app, MODS[0], SAID), app.mod_windows.pages.standing()), 1);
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

/// Snowkite's own address.
fn origin() -> String {
    std::env::var("SNOWKITE_PAIR").ok().and_then(|pair| Some(pair.split_once("/pair")?.0.to_owned())).unwrap_or_default()
}

/// What Rune does when it draws the first frame of a window that shows: the holder of a page goes into it.
fn attach(slot: &NativeView, at: usize) {
    let Some(main) = MainThreadMarker::new() else { return };
    let windows = NSApplication::sharedApplication(main).windows();
    let Some(content) = windows.iter().find_map(|window| window.contentView()) else { return };
    let Ok(handle) = slot.window_handle() else { return };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
    // SAFETY: the holder is a live NSView for as long as the slot, and this is the main thread
    let holder: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    holder.setFrame(NSRect::new(NSPoint::new(20.0 + 360.0 * at as f64, 20.0), NSSize::new(340.0, 420.0)));
    content.addSubview(holder);
}

impl Proof {
    /// What `code` gave in the page of `id` when it was last asked; asked again each time.
    fn asked(&self, app: &Snowkite, id: &str, code: &str) -> Option<String> {
        let key = (id.to_owned(), code.to_owned());
        let answers = send_wrapper(self.answers.clone());
        let to = key.clone();
        app.mod_windows.pages.with_view(id, move |web| {
            let _ = web.evaluate_script_with_callback(code, move |said| {
                // a string comes in quotes
                let said = serde_json::from_str::<String>(&said).unwrap_or(said);
                answers.with(|answers| answers.borrow_mut().insert(to.clone(), said));
            });
        });
        self.answers.borrow().get(&key).cloned()
    }

    /// Whether the page of `id` says all of `words` by now.
    fn says(&self, app: &Snowkite, id: &str, code: &str, words: &[&str]) -> bool {
        self.asked(app, id, code).is_some_and(|said| {
            let all = words.iter().all(|word| said.contains(word));
            let line = format!("{id}: {said}");
            if all && !self.written.borrow().contains(&line) {
                println!("{line}");
                self.written.borrow_mut().push(line);
            }
            all
        })
    }

    fn act(&self, app: &Snowkite, id: &str, code: &str) {
        app.mod_windows.pages.with_view(id, |web| web.evaluate_script(code).is_ok());
    }

    /// Does the step at hand: false while it still waits for something.
    fn run(&mut self, app: &mut Snowkite, tx: &mut Tx) -> bool {
        let [left, right] = MODS;
        let first = !std::mem::replace(&mut self.begun, true);
        match self.step {
            0 => {
                if first && !self.again {
                    for id in MODS {
                        let folder = self.office.join("mods").join(id);
                        let manifest = r#"{"name":"Proof","icon":"star","width":340,"height":420,"pipeline":"team00000002","env":[{"name":"TOKEN","label":"Made up"}]}"#;
                        std::fs::create_dir_all(&folder)
                            .and_then(|()| std::fs::write(folder.join("index.html"), PAGE))
                            .and_then(|()| std::fs::write(folder.join("mod.json"), manifest))
                            .unwrap_or_else(|error| end(&format!("{}: {error}", folder.display()), 1));
                    }
                }
                MODS.iter().all(|id| listed(app, id).is_some())
            }
            1 => {
                for id in MODS {
                    app.act(tx, |desk| desk.open_mod(id));
                    app.mod_windows.pages.hold(id);
                }
                true
            }
            2 => {
                // both live at once, each told the look and all four kinds of data
                let words = ["\"theme\":\"#", "\"sessions\":", "\"quota\":", "\"costs\":", "\"pipeline\":\"Release\""];
                MODS.iter().all(|id| self.says(app, id, SAID, &words))
            }
            _ if self.again => match self.step {
                3 => {
                    self.act(app, left, "OpenSpace.store.get('kept').then((value) => { R.store = value; }); R.local = localStorage.getItem('kept');");
                    self.act(app, right, "OpenSpace.store.get('kept').then((value) => { R.store = value; }); R.local = localStorage.getItem('kept');");
                    true
                }
                4 => self.says(app, left, SAID, &["\"store\":{\"a\":1}", "\"local\":\"by the page\""]) && self.says(app, right, SAID, &["\"store\":null", "\"local\":null"]),
                _ => end("after a restart: what the left page saved is there, and the right one sees none of it", 0),
            },
            3 => {
                let env = vec![ModEnvValue { name: "TOKEN".into(), value: "made-up".to_owned().into() }];
                let settings = ModSettings { name: "Proof".into(), icon: "bolt".into(), env, ..ModSettings::default() };
                app.act(tx, |desk| desk.send(&ClientMessage::ConfigureMod { id: left.into(), settings }));
                self.act(app, left, "OpenSpace.store.set('kept', { a: 1 }); localStorage.setItem('kept', 'by the page');");
                true
            }
            4 => {
                // asked again until the server has them
                for id in MODS {
                    self.act(app, id, "OpenSpace.env().then((env) => { R.env = env; }); OpenSpace.store.get('kept').then((value) => { R.store = value; });");
                }
                self.says(app, left, SAID, &["\"TOKEN\":\"made-up\"", "\"store\":{\"a\":1}"]) && self.says(app, right, SAID, &["\"env\":{}", "\"store\":null"])
            }
            5 => {
                // its settings wrote its mod.json: the page was loaded again, and must listen before it is asked
                if self.since.elapsed() < Duration::from_secs(3) || !self.says(app, left, SAID, &["\"theme\":\"#"]) {
                    self.begun = false;
                    return false;
                }
                if first {
                    page::refresh(app, WINDOW, left, tx);
                }
                self.says(app, left, SAID, &["\"refreshed\":1"]) && !page::shown(app, WINDOW, left, None).refreshing && page::shown(app, WINDOW, left, None).fit.is_some()
            }
            6 => {
                if first {
                    self.act(app, left, "OpenSpace.launchPipeline('Ship the made up thing')");
                }
                let Some((number, name, asked)) = page::question(app, None) else { return false };
                println!("a question for the user: {name} asks to start {} on {:?}", asked.name, asked.task);
                page::answer_question(app, number, false, tx);
                true
            }
            7 => {
                let code = REACH.replace("SNOWKITE", &serde_json::json!(origin()).to_string());
                let words = ["\"snowkite\":\"refused", "\"sessions\":\"refused", "\"other\":\"refused", "\"otherHere\":\"refused", "\"socket\":\"refused"];
                MODS.iter().all(|id| self.says(app, id, &code, &words))
            }
            8 => {
                // it cannot go there either: the page stays
                if first {
                    self.act(app, left, &format!("location.href = {}", serde_json::json!(origin())));
                    return false;
                }
                self.since.elapsed() > Duration::from_secs(1) && self.says(app, left, "location.host + ' ' + !!window.R", &["proof-left.localhost", "true"])
            }
            9 => {
                for id in MODS {
                    let file = self.folder.join(format!("{id}.png"));
                    app.mod_windows.pages.with_view(id, |web| snapshot(web, file));
                }
                self.act(app, left, "window.before = true");
                self.act(app, right, "window.before = true");
                self.number = app.mod_windows.pages.number(left);
                true
            }
            10 => {
                self.since.elapsed() > Duration::from_secs(1)
                    && app
                        .mod_windows
                        .pages
                        .with_view(left, |web| {
                            // SAFETY: a private getter of a live WKWebView, in a debug proof only
                            let process: i32 = unsafe { msg_send![&*web.webview(), _webProcessIdentifier] };
                            println!("ending the process of the left page");
                            process > 0 && std::process::Command::new("/bin/kill").args(["-9", &process.to_string()]).status().is_ok_and(|done| done.success())
                        })
                        .unwrap_or(false)
            }
            11 => {
                let loaded_again = app.mod_windows.pages.number(left).is_some_and(|number| Some(number) != self.number);
                loaded_again
                    && self.says(app, left, "'loaded again: ' + !window.before + ' ' + JSON.stringify(window.R)", &["loaded again: true", "\"theme\":\"#"])
                    && self.says(app, right, "'the same page: ' + window.before", &["the same page: true"])
            }
            12 => {
                if first {
                    std::fs::rename(self.office.join("mods").join(right), self.folder.join(right)).unwrap_or_else(|error| end(&format!("{error}"), 1));
                }
                let gone = app.state.desk.ui().open_mods.iter().all(|id| id != right);
                if gone {
                    println!("the right mod removed while shown: its window is gone");
                    // the frame that would no longer draw it
                    app.mod_windows.pages.let_go(right, &mut app.state.workspace.pages);
                    let _ = std::fs::rename(self.folder.join(right), self.office.join("mods").join(right));
                }
                gone
            }
            13 => {
                let trouble = app.mod_windows.pages.trouble(left);
                self.since.elapsed() > Duration::from_secs(1) && trouble.is_none() && self.says(app, left, "'still there: ' + !!window.R", &["true"])
            }
            _ => {
                app.flush();
                end("all of it was seen", 0)
            }
        }
    }
}

/// The callback of a script must be `Send`, and is called on the main thread.
struct Main<T>(T);
// SAFETY: `with` refuses any other thread
unsafe impl<T> Send for Main<T> {}

impl<T> Main<T> {
    fn with<R>(&self, act: impl FnOnce(&T) -> R) -> Option<R> {
        MainThreadMarker::new().map(|_| act(&self.0))
    }
}

fn send_wrapper<T>(value: T) -> Main<T> {
    Main(value)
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
