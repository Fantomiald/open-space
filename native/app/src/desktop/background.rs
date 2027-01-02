//! Running in the background: the tray, the menus of the system, one instance, quitting.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

#[cfg(any(target_os = "macos", test))]
use rune::MenuItem;
use rune::{App, AppHandle, Cx, El, Label, QuitReason, QuitResponse, Tray, TrayItem, Tx};
#[cfg(not(target_os = "macos"))]
use rune::{TrayEvent, TrayIcon, TraySpec};
use snowkite_core::words;

use crate::desktop::{server, wsl};
use crate::kit::buttons::{Button, Tone};
use crate::kit::over::Dialog;
use crate::screens::browser::zoom_page;
use crate::screens::files::unsaved_files;
use crate::theme::sizes;
use crate::{MAIN, Place, Snowkite};

pub(crate) const APP_ID: &str = "io.github.fantomiald.open-space";

#[derive(Default)]
pub struct Background {
    handle: Option<AppHandle<Snowkite>>,
    tray: Arc<Mutex<Option<Arc<Tray>>>>,
    language: &'static str,
    /// this process claimed the instance lock, rather than a headless run
    claimed: bool,
    /// how many sessions worked when a quit was asked for, while the user is asked whether to
    asking: Option<u64>,
    /// they said yes: a quit that starts the app again is asked for once more
    agreed: bool,
}

impl Background {
    /// The app itself, which can bring its main window back.
    pub(crate) fn app_handle(&self) -> Option<&AppHandle<Snowkite>> {
        self.handle.as_ref()
    }

    pub(crate) fn is_asking(&self) -> bool {
        self.asking.is_some()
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
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        // in the main window only, which is opened to ask
        let working = app.background.asking.filter(|_| cx.window_key().is_none_or(|key| key == MAIN))?;
        let (title, detail, quit, cancel) = question(words::language(), working, &unsaved_files(app));
        let theme = &app.look.theme;
        let cancel = Button::new("quit-cancel", cancel).on_press(stay).build(theme).autofocus();
        let quit = Button::new("quit-confirm", quit).tone(Tone::Primary).on_press(leave).build(theme);
        let detail = rune::text(detail).font(sizes::BODY).color(theme.colors.text).wrap_anywhere();
        Some(Dialog::new("quit", title).child(detail).actions([cancel, quit]).on_close(stay).build(theme, cx.window_size()))
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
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

/// Asks before a quit that would stop sessions at work.
fn asks_before_quitting(app: App<Snowkite>) -> App<Snowkite> {
    // every quit the user or the system asks for; `AppHandle::quit` (SIGTERM) and `Tx::quit` (an update) pass by
    app.on_quit_request_with_reason(quit_request)
}

fn quit_request(app: &mut Snowkite, reason: QuitReason, _: &mut Tx) -> QuitResponse {
    // a computer shutting down is held back by nothing, and an update was accepted already
    if app.background.agreed || matches!(reason, QuitReason::SessionEnd | QuitReason::Update) {
        return QuitResponse::Quit;
    }
    // read where the server writes it, as it holds with a server that no longer answers
    let confirms = || app.server.settings_file().is_none_or(|file| server::read_settings(&file)["confirmQuit"] != false);
    let working = Some(app.server.working()).filter(|working| *working > 0 && confirms()).unwrap_or_default();
    if working == 0 && unsaved_files(app).is_empty() {
        return QuitResponse::Quit;
    }
    app.background.asking.get_or_insert(working);
    if let Some(handle) = &app.background.handle {
        handle.open();
    }
    QuitResponse::Defer
}

fn leave(app: &mut Snowkite, tx: &mut Tx) {
    app.background.agreed = true;
    tx.quit();
}

fn stay(app: &mut Snowkite, tx: &mut Tx) {
    app.background.asking = None;
    wsl::forget(app);
    // or the next quit would start the app again, when this one was to
    tx.cancel_quit();
}

pub(crate) fn unsaved_words(language: &str, files: &[String]) -> Option<String> {
    let (first, count) = (files.first()?, files.len());
    let names = files.iter().take(5).map(String::as_str).collect::<Vec<_>>().join(", ");
    let names = if count > 5 { format!("{names}…") } else { names };
    Some(match (language, count) {
        ("fr", 1) => format!("Le fichier {first} n’est pas enregistré: ses modifications seront perdues."),
        ("fr", _) => format!("{count} fichiers ne sont pas enregistrés ({names}): leurs modifications seront perdues."),
        (_, 1) => format!("The file {first} is not saved: its changes will be lost."),
        _ => format!("{count} files are not saved ({names}): their changes will be lost."),
    })
}

fn working_words(language: &str, working: u64) -> Option<String> {
    let many = working > 1;
    (working > 0).then(|| {
        if language == "fr" {
            if many {
                format!("{working} sessions travaillent encore et seront arrêtées. Tu pourras les reprendre ensuite.")
            } else {
                format!("{working} session travaille encore et sera arrêtée. Tu pourras la reprendre ensuite.")
            }
        } else {
            let (are, them) = if many { ("sessions are", "them") } else { ("session is", "it") };
            format!("{working} {are} still working and will be stopped. You can resume {them} later.")
        }
    })
}

fn question(language: &str, working: u64, unsaved: &[String]) -> (&'static str, String, &'static str, &'static str) {
    let said = [unsaved_words(language, unsaved), working_words(language, working)];
    let detail = said.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
    if language == "fr" { ("Quitter Snowkite ?", detail, "Quitter", "Annuler") } else { ("Quit Snowkite?", detail, "Quit", "Cancel") }
}

/// What closing and quitting do, before the app runs.
pub fn setup(app: App<Snowkite>) -> App<Snowkite> {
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
    let app = asks_before_quitting(app.standard_menus());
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
        eprintln!("Snowkite cannot listen for SIGTERM: {why}");
    }
    #[cfg(not(target_os = "macos"))]
    install_tray(&handle, &tray, language);
    app.keep_running()
}

/// Another Snowkite runs already and was brought to the front: this one stops.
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
fn install_tray(handle: &AppHandle<Snowkite>, slot: &Arc<Mutex<Option<Arc<Tray>>>>, language: &'static str) {
    let icon = TrayIcon::from_png_resized(include_bytes!("../../../package/icon.png"), 32).expect("the bundled icon is a PNG");
    let spec = TraySpec::new(APP_ID, "Snowkite", icon).tooltip("Snowkite").menu(tray_items(language));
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
            "quit" => handle.request_quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => *lock(slot) = Some(Arc::new(tray)),
        Err(why) => eprintln!("Snowkite's tray is unavailable: {why}"),
    }
}

fn tray_items(language: &str) -> Vec<TrayItem> {
    let (open, quit) = if language == "fr" { ("Ouvrir Snowkite", "Quitter Snowkite") } else { ("Open Snowkite", "Quit Snowkite") };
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
pub(crate) fn view_items(language: &str) -> Vec<MenuItem<Snowkite>> {
    let (reset, zoom_in_text, zoom_out_text, full_screen) =
        if language == "fr" { ("Taille réelle", "Zoomer", "Dézoomer", "Basculer en mode plein écran") } else { ("Actual Size", "Zoom In", "Zoom Out", "Toggle Full Screen") };
    vec![
        accelerated(reset, "view-zoom-reset", zoom_reset, "cmd+0"),
        accelerated(zoom_in_text, "view-zoom-in", zoom_in, "cmd+="),
        // macOS matches the character typed, and + is not =. It shows this one only while Shift is held: it must directly follow Zoom In
        accelerated(zoom_in_text, "view-zoom-in-shift", zoom_in, "cmd+shift+=").alternate(),
        accelerated(zoom_out_text, "view-zoom-out", zoom_out, "cmd+-"),
        MenuItem::separator().menu("View"),
        accelerated(full_screen, "view-full-screen", toggle_full_screen, "ctrl+cmd+f"),
    ]
}

#[cfg(any(target_os = "macos", test))]
fn accelerated(title: &str, id: &str, action: fn(&mut Snowkite, &mut Tx), keys: &str) -> MenuItem<Snowkite> {
    MenuItem::new(title, action).id(id).menu("View").key_equivalent(keys.parse().expect("a valid menu shortcut"))
}

pub(crate) fn zoom_reset(app: &mut Snowkite, tx: &mut Tx) {
    if !zoom_page(app, "0", tx) {
        app.look.zoom_reset();
    }
}

pub(crate) fn zoom_in(app: &mut Snowkite, tx: &mut Tx) {
    if !zoom_page(app, "=", tx) {
        app.look.zoom_by(1);
    }
}

pub(crate) fn zoom_out(app: &mut Snowkite, tx: &mut Tx) {
    if !zoom_page(app, "-", tx) {
        app.look.zoom_by(-1);
    }
}

#[cfg(any(target_os = "macos", test))]
fn toggle_full_screen(_: &mut Snowkite, tx: &mut Tx) {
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

    use rune::{Env, Key, Label, QuitReason, QuitResponse, Shell, TrayItem, Tx};

    use super::*;
    use crate::desktop::server::Server;
    use crate::testing::{Window, nowhere};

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
        for (language, open, quit) in [("en", "Open Snowkite", "Quit Snowkite"), ("fr", "Ouvrir Snowkite", "Quitter Snowkite")] {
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
            ("en", "Save Image As…", "Copy Image", "Quit Snowkite", "Edit", "View"),
            ("fr", "Enregistrer l’image sous…", "Copier l’image", "Quitter Snowkite", "Édition", "Présentation"),
        ] {
            assert_eq!(text(language, Label::SaveImageAs), save);
            assert_eq!(text(language, Label::CopyImage), copy);
            assert_eq!(text(language, Label::Quit("Snowkite")), quit);
            assert_eq!(text(language, Label::Menu("Edit")), edit);
            assert_eq!(text(language, Label::Menu("View")), view);
        }
    }

    #[test]
    fn the_view_menu_zooms_and_resets_the_whole_window() {
        let (outbox, news) = nowhere();
        let mut app = Snowkite::new(outbox, news, None, None);
        let mut tx = Tx::default();
        let items = view_items("en");
        for id in ["view-zoom-in", "view-zoom-out", "view-zoom-reset", "view-full-screen"] {
            assert!(items.iter().any(|item| item.item_id() == id), "missing {id}");
        }
        let invoke = |id: &str, app: &mut Snowkite, tx: &mut Tx| {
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

    #[test]
    fn zoom_in_also_answers_the_shifted_key_right_beside_it() {
        let (outbox, news) = nowhere();
        let mut app = Snowkite::new(outbox, news, None, None);
        let mut tx = Tx::default();
        let items = view_items("en");
        let at = items.iter().position(|item| item.item_id() == "view-zoom-in").expect("zoom in");
        let twin = &items[at + 1];
        assert_eq!(twin.item_id(), "view-zoom-in-shift");
        assert!(twin.is_alternate(), "one line in the menu");
        assert_eq!(twin.key_equivalent_shortcut(), Some(&"cmd+shift+=".parse().unwrap()));
        assert!(items[at].invoke(&mut app, &mut tx));
        let one_step = app.look.zoom();
        app.look.zoom_reset();
        assert!(twin.invoke(&mut app, &mut tx));
        assert_eq!(app.look.zoom(), one_step);
    }

    /// The whole window as the app sets it up to quit, `working` sessions at work, its settings file holding `settings`.
    struct Quitting {
        window: Window,
        data: std::path::PathBuf,
    }

    impl Drop for Quitting {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.data);
        }
    }

    impl Quitting {
        fn new(name: &str, working: u64, settings: Option<&str>) -> Self {
            let data = std::env::temp_dir().join(format!("snowkite-quit-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&data).unwrap();
            if let Some(settings) = settings {
                std::fs::write(data.join("settings.json"), settings).unwrap();
            }
            let (outbox, news) = nowhere();
            let mut snowkite = Snowkite::new(outbox, news, None, None);
            snowkite.server = Server::of_a_test(&data, working);
            let app = asks_before_quitting(crate::app(snowkite).keep_running());
            let handle = app.handle();
            let held = handle.clone();
            handle.update(move |app, _| app.background.handle = Some(held));
            let mut window = Window { rt: app.headless_runtime((1200., 800.), Env { system_dark: true, scale: 1.0 }) };
            window.frame();
            Self { window, data }
        }

        fn asks(&mut self, reason: QuitReason) -> QuitResponse {
            let answer = self.window.rt.request_quit(reason);
            self.window.frame();
            answer
        }

        fn dialogs(&self) -> Vec<String> {
            self.window.names("dialog")
        }

        fn says(&self, words: &str) -> bool {
            self.window.rt.accessibility_json().to_string().contains(words)
        }
    }

    #[test]
    fn with_no_session_at_work_it_quits_and_asks_nothing() {
        let mut app = Quitting::new("none", 0, None);
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Quit);
        assert!(app.window.rt.quitted() && app.dialogs().is_empty());
    }

    #[test]
    fn the_cover_of_a_broken_server_leaves_room_for_the_question() {
        let mut app = Quitting::new("broken", 1, None);
        app.window.rt.update(|app, _| app.server.break_down());
        app.window.frame();
        assert_eq!(app.window.names("alert-dialog").len(), 1);
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        assert!(app.window.names("alert-dialog").is_empty() && app.dialogs().len() == 1);
        app.window.key(Key::Escape, false);
        assert!(app.window.names("alert-dialog").len() == 1 && app.dialogs().is_empty(), "back once it is given up");
    }

    #[test]
    fn with_a_session_at_work_it_asks_once_and_cancel_is_what_enter_and_escape_do() {
        words::follow(Some("en"));
        let mut app = Quitting::new("one", 1, None);
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        assert_eq!(app.dialogs(), ["Quit Snowkite?"]);
        assert!(app.says("1 session is still working and will be stopped. You can resume it later."));
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        assert_eq!(app.dialogs().len(), 1, "asked once");
        assert_eq!(app.window.rt.presented_focus_key(), Some("quit-cancel"));
        app.window.rt.update(|app, _| app.wsl.next = Some(None));
        app.window.key(Key::Enter, false);
        assert!(app.dialogs().is_empty() && !app.window.rt.quitted());
        app.window.rt.update(|app, _| assert_eq!(app.wsl.next, None, "nor does the server move at the next launch"));

        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        app.window.key(Key::Escape, false);
        assert!(app.dialogs().is_empty() && !app.window.rt.quitted());

        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        app.window.key(Key::Tab, false);
        assert_eq!(app.window.rt.presented_focus_key(), Some("quit-confirm"));
        app.window.key(Key::Enter, false);
        assert_eq!(app.window.rt.shell_request, Some(Shell::Quit));
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Quit, "asked for once more when it is to start again");
    }

    #[test]
    fn with_two_it_says_their_number_in_french() {
        words::follow(Some("fr"));
        let mut app = Quitting::new("two", 2, Some(r#"{"confirmQuit":true}"#));
        assert_eq!(app.asks(QuitReason::Unknown), QuitResponse::Defer);
        assert_eq!(app.dialogs(), ["Quitter Snowkite ?"]);
        assert!(app.says("2 sessions travaillent encore et seront arrêtées. Tu pourras les reprendre ensuite."));
        for name in ["Quitter", "Annuler"] {
            assert!(app.window.names("button").iter().any(|button| button == name), "{:?}", app.window.names("button"));
        }
        words::follow(Some("en"));
    }

    #[test]
    fn nothing_is_asked_when_the_computer_shuts_down_for_an_update_or_with_the_option_off() {
        for (name, reason) in [("shutdown", QuitReason::SessionEnd), ("update", QuitReason::Update)] {
            let mut app = Quitting::new(name, 2, None);
            assert_eq!(app.asks(reason), QuitResponse::Quit, "{name}");
        }
        let mut off = Quitting::new("off", 2, Some(r#"{"confirmQuit":false}"#));
        assert_eq!(off.asks(QuitReason::User), QuitResponse::Quit);
        let mut damaged = Quitting::new("damaged", 2, Some("{not json"));
        assert_eq!(damaged.asks(QuitReason::User), QuitResponse::Defer, "asked when in doubt");
    }

    #[test]
    fn a_file_not_saved_is_asked_about_even_with_the_option_off() {
        words::follow(Some("en"));
        let mut app = Quitting::new("unsaved", 0, Some(r#"{"confirmQuit":false}"#));
        app.window.rt.update(|app, _| {
            let ((), _) = app.state.edit(|state, effects| state.workspace.files.type_in("a", "src/menu.ts", "changed", effects));
        });
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        assert_eq!(app.dialogs().len(), 1);
        assert!(app.says("The file menu.ts is not saved: its changes will be lost."));
        assert_eq!(app.asks(QuitReason::SessionEnd), QuitResponse::Quit);
    }

    #[test]
    fn closing_the_window_asks_nothing_and_a_quit_asks_with_it_closed() {
        let mut app = Quitting::new("closed", 1, None);
        app.window.rt.request_close();
        app.window.frame();
        assert!(app.window.rt.window_closed() && !app.window.rt.quitted(), "closing asks nothing and quits nothing");
        assert!(app.window.rt.state.background.asking.is_none());
        assert_eq!(app.asks(QuitReason::User), QuitResponse::Defer);
        assert_eq!(app.window.rt.state.background.asking, Some(1));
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
        const CHILD: &str = "SNOWKITE_BACKGROUND_SIGNAL_CHILD";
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
