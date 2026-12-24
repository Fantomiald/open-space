//! Running in the background: the tray, the menus of the system, one instance, quitting.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use atrium_core::words;
#[cfg(any(target_os = "macos", test))]
use rune::MenuItem;
use rune::{App, AppHandle, Label, Tray, TrayItem, Tx};
#[cfg(not(target_os = "macos"))]
use rune::{TrayEvent, TrayIcon, TraySpec};

use crate::{Atrium, MAIN, Place};

pub(crate) const APP_ID: &str = "io.github.fantomiald.open-space";

#[derive(Default)]
pub struct Background {
    handle: Option<AppHandle<Atrium>>,
    tray: Arc<Mutex<Option<Arc<Tray>>>>,
    language: &'static str,
    /// this process claimed the instance lock, rather than a headless run
    claimed: bool,
}

impl Background {
    /// The app itself, which can bring its main window back.
    pub(crate) fn app_handle(&self) -> Option<&AppHandle<Atrium>> {
        self.handle.as_ref()
    }

    /// None where the system has no tray, or before the app runs.
    pub(crate) fn tray(&self) -> Option<Arc<Tray>> {
        lock(&self.tray).clone()
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        if self.claimed {
            rune::release_instance();
        }
    }
}

impl Place for Background {
    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        if tx.window_key() != Some(MAIN) {
            return false;
        }
        let language = words::language();
        if app.background.language == language {
            return false;
        }
        app.background.language = language;
        install_labels(language);
        #[cfg(target_os = "macos")]
        if let Some(handle) = &app.background.handle {
            let _ = handle.set_menu(view_items(language));
        }
        if let Some(tray) = lock(&app.background.tray).as_ref() {
            tray.set_menu(tray_items(language));
        }
        false
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What closing and quitting do, before the app runs.
pub fn setup(app: App<Atrium>) -> App<Atrium> {
    let headless = headless();
    let language = words::language();
    install_labels(language);
    let handle = app.handle();
    let tray = Arc::new(Mutex::new(None));
    let initialize = handle.clone();
    let initialize_tray = tray.clone();
    handle.update(move |app, _| {
        app.background.handle = Some(initialize);
        app.background.tray = initialize_tray;
        app.background.language = language;
        app.background.claimed = !headless;
    });
    let app = app.standard_menus();
    #[cfg(target_os = "macos")]
    let app = view_items(language).into_iter().fold(app, App::menu_item);
    if headless {
        return app;
    }
    #[cfg(unix)]
    if let Err(why) = signals::install({
        let handle = handle.clone();
        move || handle.quit()
    }) {
        eprintln!("Atrium cannot listen for SIGTERM: {why}");
    }
    #[cfg(not(target_os = "macos"))]
    install_tray(&handle, &tray, language);
    app.keep_running().release_gpu_when_closed()
}

/// Another Atrium runs already and was brought to the front: this one stops.
pub fn already_running() -> bool {
    another_instance(headless(), || rune::single_instance(APP_ID))
}

pub(crate) fn headless() -> bool {
    headless_args(rune::is_headless(), std::env::args())
}

fn headless_args(rune_headless: bool, args: impl IntoIterator<Item = String>) -> bool {
    rune_headless || args.into_iter().any(|arg| arg == "--shot")
}

fn another_instance(headless: bool, claim: impl FnOnce() -> bool) -> bool {
    !headless && !claim()
}

#[cfg(not(target_os = "macos"))]
fn install_tray(handle: &AppHandle<Atrium>, slot: &Arc<Mutex<Option<Arc<Tray>>>>, language: &'static str) {
    let icon = TrayIcon::from_png_resized(include_bytes!("../../../../desktop/build/icon.png"), 32).expect("the bundled icon is a PNG");
    let spec = TraySpec::new(APP_ID, "Atrium", icon).tooltip("Atrium").menu(tray_items(language));
    let handle = handle.clone();
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { token } => {
            if let Some(token) = token {
                handle.activate(token);
            } else {
                handle.open();
            }
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => handle.open(),
            "quit" => handle.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => *lock(slot) = Some(Arc::new(tray)),
        Err(why) => eprintln!("Atrium's tray is unavailable: {why}"),
    }
}

fn tray_items(language: &str) -> Vec<TrayItem> {
    let (open, quit) = if language == "fr" { ("Ouvrir Atrium", "Quitter Atrium") } else { ("Open Atrium", "Quit Atrium") };
    vec![TrayItem::action("open", open), TrayItem::Separator, TrayItem::action("quit", quit)]
}

fn install_labels(language: &'static str) {
    rune::set_labels(move |label| Some(text(language, label)));
    rune::labels::set_locale(if language == "fr" { "fr-FR" } else { "en-US" });
}

fn text(language: &str, label: Label<'_>) -> String {
    if language != "fr" {
        return rune::labels::english(label);
    }
    match label {
        Label::Cut => "Couper".into(),
        Label::Copy => "Copier".into(),
        Label::Paste => "Coller".into(),
        Label::SelectAll => "Tout sélectionner".into(),
        Label::Undo => "Annuler".into(),
        Label::Redo => "Rétablir".into(),
        Label::Menu("File") => "Fichier".into(),
        Label::Menu("Edit") => "Édition".into(),
        Label::Menu("View") => "Présentation".into(),
        Label::Menu("Window") => "Fenêtre".into(),
        Label::Menu(name) => name.into(),
        Label::Minimize => "Réduire".into(),
        Label::Maximize => "Agrandir".into(),
        Label::Restore => "Restaurer".into(),
        Label::Zoom => "Zoom".into(),
        Label::Close => "Fermer".into(),
        Label::BringAllToFront => "Tout ramener au premier plan".into(),
        Label::StartDictation => "Démarrer la dictée…".into(),
        Label::EmojiAndSymbols => "Emoji et symboles".into(),
        Label::SpellingAndGrammar => "Orthographe et grammaire".into(),
        Label::CheckSpellingWhileTyping => "Vérifier l’orthographe durante la frappe".into(),
        Label::Substitutions => "Substitutions".into(),
        Label::SmartQuotes => "Guillemets intelligents".into(),
        Label::SmartDashes => "Tirets intelligents".into(),
        Label::TextReplacement => "Remplacement de texte".into(),
        Label::About(app) => format!("À propos de {app}"),
        Label::Services => "Services".into(),
        Label::Hide(app) => format!("Masquer {app}"),
        Label::HideOthers => "Masquer les autres".into(),
        Label::ShowAll => "Tout afficher".into(),
        Label::Quit(app) => format!("Quitter {app}"),
        Label::OpenLink => "Ouvrir le lien".into(),
        Label::CopyLink => "Copier le lien".into(),
        Label::SaveImageAs => "Enregistrer l’image sous…".into(),
        Label::CopyImage => "Copier l’image".into(),
        Label::CopyImageAddress => "Copier l’adresse de l’image".into(),
        Label::Key("Shift") => "Maj".into(),
        Label::Key("Page Up") => "Page précédente".into(),
        Label::Key("Page Down") => "Page suivante".into(),
        Label::Key("Space") => "Espace".into(),
        Label::Key(word) => word.into(),
        Label::Clear => "Effacer".into(),
        Label::CloseTab => "Fermer l’onglet".into(),
        Label::ZoomIn => "Zoomer".into(),
        Label::ZoomOut => "Dézoomer".into(),
        Label::ZoomToFit => "Ajuster à la fenêtre".into(),
        Label::ContextMenu => "Menu contextuel".into(),
        Label::Cancel => "Annuler".into(),
        _ => rune::labels::english(label),
    }
}

// only macOS has the menu: the installed app has none on Windows either
#[cfg(any(target_os = "macos", test))]
fn view_items(language: &str) -> Vec<MenuItem<Atrium>> {
    let (reset, zoom_in_text, zoom_out_text, full_screen) =
        if language == "fr" { ("Taille réelle", "Zoomer", "Dézoomer", "Basculer en mode plein écran") } else { ("Actual Size", "Zoom In", "Zoom Out", "Toggle Full Screen") };
    vec![
        accelerated(reset, "view-zoom-reset", zoom_reset, "cmd+0"),
        accelerated(zoom_in_text, "view-zoom-in", zoom_in, "cmd+="),
        accelerated(zoom_out_text, "view-zoom-out", zoom_out, "cmd+-"),
        MenuItem::separator().menu("View"),
        accelerated(full_screen, "view-full-screen", toggle_full_screen, "ctrl+cmd+f"),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn accelerated(title: &str, id: &str, action: fn(&mut Atrium, &mut Tx), keys: &str) -> MenuItem<Atrium> {
    MenuItem::new(title, action).id(id).menu("View").key_equivalent(keys.parse().expect("a valid menu shortcut"))
}

#[cfg(any(target_os = "macos", test))]
fn zoom_reset(app: &mut Atrium, _: &mut Tx) {
    app.look.zoom_reset();
}

#[cfg(any(target_os = "macos", test))]
fn zoom_in(app: &mut Atrium, _: &mut Tx) {
    app.look.zoom_by(1);
}

#[cfg(any(target_os = "macos", test))]
fn zoom_out(app: &mut Atrium, _: &mut Tx) {
    app.look.zoom_by(-1);
}

#[cfg(any(target_os = "macos", test))]
fn toggle_full_screen(_: &mut Atrium, tx: &mut Tx) {
    tx.toggle_full_screen();
}

#[cfg(unix)]
mod signals {
    use std::ffi::c_void;
    use std::io;
    use std::os::raw::c_int;
    use std::sync::atomic::{AtomicI32, Ordering};

    const SIGTERM: c_int = 15;
    const F_GETFL: c_int = 3;
    const F_SETFL: c_int = 4;
    #[cfg(target_os = "linux")]
    const O_NONBLOCK: c_int = 0x800;
    #[cfg(not(target_os = "linux"))]
    const O_NONBLOCK: c_int = 0x4;

    static WRITE_FD: AtomicI32 = AtomicI32::new(-1);

    unsafe extern "C" {
        fn signal(signal: c_int, handler: usize) -> usize;
        fn pipe(fds: *mut c_int) -> c_int;
        fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
        fn read(fd: c_int, buffer: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buffer: *const c_void, count: usize) -> isize;
        fn close(fd: c_int) -> c_int;
    }

    extern "C" fn terminate(_: c_int) {
        let fd = WRITE_FD.load(Ordering::Relaxed);
        if fd >= 0 {
            let byte = 1_u8;
            // SAFETY: `write` is async-signal-safe, the byte is valid for one byte, and the descriptor stays open for the process lifetime.
            let _ = unsafe { write(fd, &byte as *const u8 as *const c_void, 1) };
        }
    }

    fn nonblocking(fd: c_int) -> io::Result<()> {
        // SAFETY: `fcntl` reads and changes only this open descriptor's flags.
        let flags = unsafe { fcntl(fd, F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `F_SETFL` takes one integer argument and this descriptor is open.
        if unsafe { fcntl(fd, F_SETFL, flags | O_NONBLOCK) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn close_pair(fds: [c_int; 2]) {
        // SAFETY: both descriptors were returned by `pipe` and are closed once on this error path.
        unsafe {
            close(fds[0]);
            close(fds[1]);
        }
    }

    /// Runs `on_signal` on an ordinary thread after SIGTERM; the signal handler itself only writes one byte to a pipe.
    pub fn install(on_signal: impl Fn() + Send + 'static) -> io::Result<()> {
        let mut fds = [-1; 2];
        // SAFETY: `fds` points to two writable integers.
        if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if let Err(why) = nonblocking(fds[1]) {
            close_pair(fds);
            return Err(why);
        }
        WRITE_FD.store(fds[1], Ordering::SeqCst);
        // SAFETY: `terminate` has the C signal-handler signature and remains valid for the process lifetime.
        if unsafe { signal(SIGTERM, terminate as *const () as usize) } == usize::MAX {
            let why = io::Error::last_os_error();
            WRITE_FD.store(-1, Ordering::SeqCst);
            close_pair(fds);
            return Err(why);
        }
        std::thread::spawn(move || {
            let mut byte = [0_u8; 1];
            loop {
                // SAFETY: the buffer is valid for one byte and the read descriptor stays open for the process lifetime.
                let read = unsafe { read(fds[0], byte.as_mut_ptr() as *mut c_void, 1) };
                if read == 1 {
                    on_signal();
                    return;
                }
                if read == 0 {
                    return;
                }
                if read < 0 {
                    let why = io::Error::last_os_error();
                    if why.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return;
                }
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::io::{BufRead, BufReader, Write};
    #[cfg(unix)]
    use std::process::{Child, Command, Stdio};
    #[cfg(unix)]
    use std::time::{Duration, Instant};

    use rune::{Label, TrayItem, Tx};

    use super::*;
    use crate::testing::nowhere;

    #[test]
    fn only_a_second_launch_outside_headless_is_refused() {
        assert!(!another_instance(false, || true), "the first process stays");
        assert!(another_instance(false, || false), "the second process leaves");
        assert!(!another_instance(true, || panic!("a headless run must not claim the instance")));
        assert!(headless_args(false, ["--shot".to_owned(), "one.png".to_owned()]));
        assert!(!headless_args(false, Vec::new()));
    }

    #[test]
    fn the_tray_menu_is_in_both_languages() {
        for (language, open, quit) in [("en", "Open Atrium", "Quit Atrium"), ("fr", "Ouvrir Atrium", "Quitter Atrium")] {
            let items = tray_items(language);
            let actions: Vec<(&str, &str)> = items
                .iter()
                .filter_map(|item| match item {
                    TrayItem::Action { id, label, .. } => Some((id.as_str(), label.as_str())),
                    _ => None,
                })
                .collect();
            assert_eq!(actions, [("open", open), ("quit", quit)]);
        }
    }

    #[test]
    fn the_system_and_picture_menus_are_in_both_languages() {
        for (language, save, copy, quit, edit, view) in [
            ("en", "Save Image As…", "Copy Image", "Quit Atrium", "Edit", "View"),
            ("fr", "Enregistrer l’image sous…", "Copier l’image", "Quitter Atrium", "Édition", "Présentation"),
        ] {
            assert_eq!(text(language, Label::SaveImageAs), save);
            assert_eq!(text(language, Label::CopyImage), copy);
            assert_eq!(text(language, Label::Quit("Atrium")), quit);
            assert_eq!(text(language, Label::Menu("Edit")), edit);
            assert_eq!(text(language, Label::Menu("View")), view);
        }
    }

    #[test]
    fn the_view_menu_zooms_and_resets_the_whole_window() {
        let (outbox, news) = nowhere();
        let mut app = Atrium::new(outbox, news, None, None);
        let mut tx = Tx::default();
        let items = view_items("en");
        for id in ["view-zoom-in", "view-zoom-out", "view-zoom-reset", "view-full-screen"] {
            assert!(items.iter().any(|item| item.item_id() == id), "missing {id}");
        }
        let invoke = |id: &str, app: &mut Atrium, tx: &mut Tx| {
            assert!(items.iter().find(|item| item.item_id() == id).unwrap().invoke(app, tx), "{id} did not run");
        };
        invoke("view-zoom-in", &mut app, &mut tx);
        assert!(app.look.zoom() > 1.0);
        invoke("view-zoom-out", &mut app, &mut tx);
        assert_eq!(app.look.zoom(), 1.0);
        invoke("view-zoom-in", &mut app, &mut tx);
        invoke("view-zoom-reset", &mut app, &mut tx);
        assert_eq!(app.look.zoom(), 1.0);
        invoke("view-full-screen", &mut app, &mut tx);
    }

    #[cfg(unix)]
    struct Owned(Child);

    #[cfg(unix)]
    impl Drop for Owned {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[cfg(unix)]
    #[test]
    fn sigterm_asks_the_app_to_quit() {
        const CHILD: &str = "ATRIUM_BACKGROUND_SIGNAL_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let (send, heard) = std::sync::mpsc::channel();
            signals::install(move || send.send(()).unwrap()).unwrap();
            println!("ready");
            std::io::stdout().flush().unwrap();
            heard.recv_timeout(Duration::from_secs(10)).unwrap();
            return;
        }
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["desktop::background::tests::sigterm_asks_the_app_to_quit", "--nocapture"])
            .env(CHILD, "1")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut child = Owned(child);
        let mut lines = BufReader::new(child.0.stdout.take().unwrap());
        let mut ready = false;
        for _ in 0..20 {
            let mut line = String::new();
            lines.read_line(&mut line).unwrap();
            if line.trim() == "ready" {
                ready = true;
                break;
            }
        }
        assert!(ready, "the child did not install its signal handler");
        assert!(Command::new("kill").args(["-TERM", &child.0.id().to_string()]).status().unwrap().success());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                assert!(status.success(), "the child failed after SIGTERM: {status}");
                break;
            }
            assert!(Instant::now() < deadline, "SIGTERM did not reach the quit callback");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
