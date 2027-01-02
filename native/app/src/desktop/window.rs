//! The app's windows and their look: size, place, title bar.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune::{App, ColorScheme, Cx, Display, SharedWindowSpec, Tx, WindowHandle, WindowPlacement};
use serde_json::{Value, json};

#[cfg(target_os = "macos")]
use rune::Chrome;

use crate::screens::composer::dictation;
use crate::{MAIN, Place, Snowkite};

use super::old_data;

const MAIN_MIN: (f32, f32) = (380.0, 520.0);
const OUT_MIN: (f32, f32) = (280.0, 160.0);
const FLOATING_LEVEL: isize = 3;
const JOIN_ALL_SPACES: usize = 1 << 0;
/// macOS leaves a window above the others out of cmd + backtick unless told.
const PARTICIPATES_IN_CYCLE: usize = 1 << 5;
const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
const ON_TOP_BEHAVIOR: usize = JOIN_ALL_SPACES | PARTICIPATES_IN_CYCLE | FULL_SCREEN_AUXILIARY;

/// How long the window manager has to fill the screen with the window again before its place is saved as it is.
const ANSWER: Duration = Duration::from_secs(2);

/// How the main window fills the screen, kept over a close: on X11 a hidden window loses it for its window manager, and
/// comes back at its normal size.
#[derive(Default)]
pub struct MainWindow {
    fill: Fill,
    back: Option<Back>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fill {
    maximized: bool,
    full_screen: bool,
}

/// The window was closed.
enum Back {
    Closed,
    /// shown again, and asked at that time to fill the screen as before
    Asked(Instant),
}

impl Place for MainWindow {}

impl From<WindowPlacement> for Fill {
    fn from(placement: WindowPlacement) -> Self {
        Self { maximized: placement.maximized, full_screen: placement.full_screen }
    }
}

impl Fill {
    /// What `self` has and `other` lacks.
    fn without(self, other: Self) -> Self {
        Self { maximized: self.maximized && !other.maximized, full_screen: self.full_screen && !other.full_screen }
    }
}

impl MainWindow {
    fn closed(&mut self) {
        self.back = Some(Back::Closed);
    }

    /// The window is on the screen: what to ask for so that it fills it as before, once after a close.
    fn shown(&mut self, fill: Fill, now: Instant) -> Fill {
        if !matches!(self.back, Some(Back::Closed)) {
            return Fill::default();
        }
        let ask = self.fill.without(fill);
        self.back = (ask != Fill::default()).then_some(Back::Asked(now));
        ask
    }

    /// The window has a new place: whether to save it.
    fn placed(&mut self, fill: Fill, now: Instant) -> bool {
        let answered = self.fill.without(fill) == Fill::default();
        if !answered && matches!(self.back, Some(Back::Asked(at)) if now.duration_since(at) < ANSWER) {
            return false;
        }
        self.back = None;
        self.fill = fill;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    maximized: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Restore {
    position: Option<(f64, f64)>,
    size: (f32, f32),
    maximized: bool,
    scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
}

/// Who draws what is at the top of the window, where the page goes up to its edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TitleBar {
    /// the three buttons of the system are over the page
    Inset,
    /// the window fills the screen: they are gone until the pointer looks for them
    Full,
}

/// None where the system draws the bar itself, and for a picture.
pub fn title_bar(cx: &Cx<Snowkite>) -> Option<TitleBar> {
    // a window without a screen has the buttons of macOS on every system
    let ours = cfg!(any(target_os = "macos", test));
    match (cx.titlebar_inset() > 0.0, cx.is_full_screen()) {
        _ if super::background::headless() => None,
        (_, true) => ours.then_some(TitleBar::Full),
        (true, false) => Some(TitleBar::Inset),
        _ => None,
    }
}

/// The main window, before it runs.
pub fn setup(app: App<Snowkite>) -> App<Snowkite> {
    setup_in(app, data_folder().map(Path::to_path_buf))
}

fn setup_in(app: App<Snowkite>, folder: Option<PathBuf>) -> App<Snowkite> {
    let mut app = app.on_key_capture(dictation::capture).on_close(main_closed).on_visibility(main_visible);
    app.spec.size = (1440.0, 900.0);
    app.spec.min_size = Some(MAIN_MIN);
    app.color_scheme = ColorScheme::Dark;
    app.handle().set_color_scheme(ColorScheme::Dark);
    #[cfg(target_os = "macos")]
    {
        app.chrome = Chrome { full_size_content: true, traffic_lights: Some((14.0, 13.0)), drag_regions: true };
    }
    app.placement.on_placement = Some(placed);
    let displays = app.handle();
    app = app.on_displays(move |_, _| displays.update(|app, _| app.notch.displays_changed()));

    let mut first = true;
    let mut previous_window = app.on_window.take();
    app.on_window = Some(Box::new(move |handle| {
        if let Some(previous) = previous_window.as_mut() {
            previous(handle);
        }
        register(handle);
        if first {
            first = false;
            if let Some(saved) = folder.as_deref().and_then(|folder| main_restore(folder, &screens())) {
                restore(handle, &saved);
            }
        }
    }));
    let mut previous_released = app.on_window_released.take();
    app.on_window_released = Some(Box::new(move |handle| {
        save_current(handle);
        if let Some(previous) = previous_released.as_mut() {
            previous(handle);
        }
        unregister(handle.key());
    }));
    app
}

/// A window taken out of the main one, before it opens.
pub fn dress(spec: SharedWindowSpec<Snowkite>) -> SharedWindowSpec<Snowkite> {
    dress_in(spec, data_folder().map(Path::to_path_buf))
}

fn dress_in(mut spec: SharedWindowSpec<Snowkite>, folder: Option<PathBuf>) -> SharedWindowSpec<Snowkite> {
    spec.min_size = Some(OUT_MIN);
    spec.color_scheme = ColorScheme::Dark;
    spec.placement.on_placement = Some(placed);
    spec.on_close = Some(closed);
    spec.on_key_capture = Some(dictation::capture);
    let key = spec.key.clone();
    let on_top = !folder.as_deref().is_some_and(|folder| out_behind(folder, &key));
    spec.options.always_on_top = on_top;
    spec.macos_window.level = on_top.then_some(FLOATING_LEVEL);
    spec.macos_window.collection_behavior = Some(if on_top { ON_TOP_BEHAVIOR } else { 0 });
    spec.on_created = Some(Box::new(move |handle| {
        register(&handle);
        if let Some(saved) = folder.as_deref().and_then(|folder| out_restore(folder, &key, &screens())) {
            restore(&handle, &saved);
        }
        hide_buttons(&handle);
    }));
    spec
}

/// Keeps a taken-out window above the others and on every desktop, and remembers the choice.
pub fn keep_on_top(key: &str, handle: &WindowHandle, on_top: bool) {
    handle.set_always_on_top(on_top);
    handle.set_collection_behavior(Some(if on_top { ON_TOP_BEHAVIOR } else { 0 }));
    if let Some(folder) = data_folder() {
        save_on_top(folder, key, on_top);
    }
}

fn main_closed(app: &mut Snowkite, tx: &mut Tx) {
    dictation::window_closed(app, tx);
    if cfg!(target_os = "linux") {
        app.main_window.closed();
    }
}

fn main_visible(app: &mut Snowkite, visible: bool, tx: &mut Tx) {
    if let Some(placement) = handle(MAIN).filter(|_| visible).and_then(|handle| handle.placement()) {
        fill_again(app, placement.into(), tx);
    }
}

fn fill_again(app: &mut Snowkite, now: Fill, tx: &mut Tx) {
    let ask = app.main_window.shown(now, Instant::now());
    if ask.maximized
        && let Some(handle) = handle(MAIN)
    {
        handle.zoom();
    }
    if ask.full_screen {
        tx.set_full_screen(true);
    }
}

fn placed(app: &mut Snowkite, placement: WindowPlacement, tx: &mut Tx) -> bool {
    let key = tx.window_key().unwrap_or(MAIN).to_owned();
    if key == MAIN {
        fill_again(app, placement.into(), tx);
        if !app.main_window.placed(placement.into(), Instant::now()) {
            return false;
        }
    }
    if let Some(handle) = handle(&key) {
        save(&handle, placement);
    }
    false
}

fn closed(app: &mut Snowkite, tx: &mut Tx) {
    dictation::window_closed(app, tx);
    let key = tx.window_key().unwrap_or(MAIN).to_owned();
    if let Some(handle) = handle(&key) {
        save_current(&handle);
    }
    unregister(&key);
}

fn save_current(handle: &WindowHandle) {
    // on Linux the window is already hidden here, and the window manager no longer says it was maximized: `placed`
    // kept its last place while it was shown
    if cfg!(target_os = "linux") {
        return;
    }
    if let Some(placement) = handle.placement() {
        save(handle, placement);
    }
}

fn save(handle: &WindowHandle, placement: WindowPlacement) {
    // on Linux the frame is the window manager's: the size kept is the one inside it, as `restore` gives it back
    let size = if cfg!(target_os = "linux") { Some(placement.logical_content_size()) } else { handle.outer_size() };
    let (Some(folder), Some(size)) = (data_folder(), size) else { return };
    if handle.key() == MAIN {
        save_main(folder, placement, size);
    } else {
        save_out(folder, handle.key(), placement, size);
    }
}

fn data_folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER.get_or_init(old_data::own_folder).as_deref()
}

fn handles() -> &'static Mutex<HashMap<String, WindowHandle>> {
    static HANDLES: OnceLock<Mutex<HashMap<String, WindowHandle>>> = OnceLock::new();
    HANDLES.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register(handle: &WindowHandle) {
    handles().lock().unwrap_or_else(|error| error.into_inner()).insert(handle.key().to_owned(), handle.clone());
}

pub(crate) fn handle(key: &str) -> Option<WindowHandle> {
    handles().lock().unwrap_or_else(|error| error.into_inner()).get(key).cloned()
}

fn unregister(key: &str) {
    handles().lock().unwrap_or_else(|error| error.into_inner()).remove(key);
}

fn screens() -> Vec<Screen> {
    rune::displays().iter().map(screen).collect()
}

fn screen(display: &Display) -> Screen {
    let ((x, y), (width, height)) = display.work_area();
    let scale = valid_scale(display.scale);
    Screen { x: f64::from(x) / scale, y: f64::from(y) / scale, width: f64::from(width) / scale, height: f64::from(height) / scale, scale }
}

fn valid_scale(scale: f64) -> f64 {
    if scale > 0.0 && scale.is_finite() { scale } else { 1.0 }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write_json(path: &Path, value: &Value) {
    let Some(folder) = path.parent() else { return };
    if fs::create_dir_all(folder).is_err() {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(value) {
        let _ = fs::write(path, bytes);
    }
}

fn number(value: Option<&Value>) -> Option<f64> {
    value?.as_f64().filter(|number| number.is_finite())
}

fn parse_bounds(value: &Value) -> Option<Bounds> {
    Some(Bounds {
        x: number(value.get("x"))?,
        y: number(value.get("y"))?,
        width: number(value.get("width"))?,
        height: number(value.get("height"))?,
        maximized: value.get("maximized").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn seen(bounds: &Bounds, screen: &Screen) -> bool {
    bounds.x + bounds.width > screen.x + 100.0 && bounds.x < screen.x + screen.width - 100.0 && bounds.y >= screen.y - 10.0 && bounds.y < screen.y + screen.height - 40.0
}

fn restore_value(value: &Value, screens: &[Screen], drop_offscreen: bool) -> Option<Restore> {
    let bounds = parse_bounds(value)?;
    let seen = screens.iter().find(|screen| seen(&bounds, screen));
    let position = (!drop_offscreen || seen.is_some()).then_some((bounds.x, bounds.y));
    let scale = seen.or_else(|| screens.first()).map_or(1.0, |screen| valid_scale(screen.scale));
    Some(Restore { position, size: (bounds.width as f32, bounds.height as f32), maximized: bounds.maximized, scale })
}

fn read_bounds(value: &Value, screens: &[Screen]) -> Option<Restore> {
    restore_value(value, screens, true)
}

fn main_restore(folder: &Path, screens: &[Screen]) -> Option<Restore> {
    read_bounds(&read_json(&folder.join("window.json"))?, screens)
}

fn out_restore(folder: &Path, key: &str, screens: &[Screen]) -> Option<Restore> {
    let saved = read_json(&folder.join("out-windows.json"))?;
    restore_value(saved.get("bounds")?.get(key)?, screens, false)
}

fn out_behind(folder: &Path, key: &str) -> bool {
    read_json(&folder.join("out-windows.json"))
        .and_then(|saved| saved.get("behind").and_then(Value::as_array).cloned())
        .is_some_and(|behind| behind.iter().any(|each| each.as_str() == Some(key)))
}

fn restore(handle: &WindowHandle, saved: &Restore) {
    if let Some((x, y)) = saved.position.filter(|_| !cfg!(target_os = "macos")) {
        handle.set_position(((x * saved.scale).round() as i32, (y * saved.scale).round() as i32));
    }
    let position = saved.position.or_else(|| handle.placement().map(|placement| placement.logical_position()));
    match position.filter(|_| !cfg!(target_os = "linux")) {
        Some(position) => handle.set_outer_frame(position, saved.size),
        None => handle.resize_instant(saved.size),
    }
    if saved.maximized {
        handle.zoom();
    }
}

fn bounds_json(position: (f64, f64), size: (f32, f32), maximized: bool) -> Value {
    json!({
        "x": position.0.round() as i64,
        "y": position.1.round() as i64,
        "width": f64::from(size.0).round() as i64,
        "height": f64::from(size.1).round() as i64,
        "maximized": maximized,
    })
}

fn save_main(folder: &Path, placement: WindowPlacement, size: (f32, f32)) {
    if placement.minimized {
        return;
    }
    let path = folder.join("window.json");
    if placement.maximized || placement.full_screen {
        let Some(mut saved) = read_json(&path) else { return };
        if parse_bounds(&saved).is_none() {
            return;
        }
        saved["maximized"] = Value::Bool(placement.maximized);
        write_json(&path, &saved);
        return;
    }
    write_json(&path, &bounds_json(placement.logical_position(), size, false));
}

fn update_out(folder: &Path, change: impl FnOnce(&mut Value)) {
    let path = folder.join("out-windows.json");
    let mut saved = read_json(&path).filter(Value::is_object).unwrap_or_else(|| json!({"open": [], "bounds": {}, "behind": []}));
    change(&mut saved);
    write_json(&path, &saved);
}

fn save_out(folder: &Path, key: &str, placement: WindowPlacement, size: (f32, f32)) {
    if placement.minimized || placement.maximized || placement.full_screen {
        return;
    }
    let bounds = bounds_json(placement.logical_position(), size, false);
    let Value::Object(mut bounds) = bounds else { return };
    bounds.remove("maximized");
    update_out(folder, |saved| {
        if !saved.get("bounds").is_some_and(Value::is_object) {
            saved["bounds"] = json!({});
        }
        saved["bounds"][key] = Value::Object(bounds);
    });
}

fn save_on_top(folder: &Path, key: &str, on_top: bool) {
    update_out(folder, |saved| {
        let mut behind = saved.get("behind").and_then(Value::as_array).cloned().unwrap_or_default();
        behind.retain(|each| each.as_str() != Some(key));
        if !on_top {
            behind.push(Value::String(key.to_owned()));
        }
        saved["behind"] = Value::Array(behind);
    });
}

#[cfg(target_os = "macos")]
fn hide_buttons(handle: &WindowHandle) {
    use objc2_app_kit::{NSView, NSWindowButton};
    use rune::raw_window_handle::RawWindowHandle;

    let _ = handle.with_raw_handle(|handle| {
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else { return };
        // SAFETY: AppKit gave this live view pointer to the raw handle, borrowed only in this callback on the UI thread.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let Some(window) = view.window() else { return };
        for button in [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton] {
            if let Some(button) = window.standardWindowButton(button) {
                button.setHidden(true);
            }
        }
    });
}

#[cfg(not(target_os = "macos"))]
fn hide_buttons(_: &WindowHandle) {}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use rune::WindowPlacement;
    use serde_json::{Value, json};

    use super::{
        ANSWER, FLOATING_LEVEL, Fill, MAIN_MIN, MainWindow, OUT_MIN, Restore, Screen, bounds_json, dress_in, main_restore, out_restore, read_bounds, save_main, save_on_top,
        save_out, screen, setup_in,
    };

    const NORMAL: Fill = Fill { maximized: false, full_screen: false };
    const MAXIMIZED: Fill = Fill { maximized: true, full_screen: false };
    const FULL_SCREEN: Fill = Fill { maximized: false, full_screen: true };
    const BOTH: Fill = Fill { maximized: true, full_screen: true };

    fn folder() -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!("snowkite-window-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn screen_at(x: f64, y: f64, width: f64, height: f64, scale: f64) -> Screen {
        Screen { x, y, width, height, scale }
    }

    fn placement(x: i32, y: i32, width: u32, height: u32) -> WindowPlacement {
        WindowPlacement { position: (x, y), content_size: (width, height), scale: 1.0, ..WindowPlacement::default() }
    }

    #[test]
    fn the_electron_file_is_read_case_by_case() {
        let screens = [screen_at(0.0, 0.0, 1440.0, 900.0, 1.0)];
        let saved = json!({"x": 120, "y": 80, "width": 1280, "height": 820, "maximized": true});
        assert_eq!(read_bounds(&saved, &screens), Some(Restore { position: Some((120.0, 80.0)), size: (1280.0, 820.0), maximized: true, scale: 1.0 }));
        for invalid in [
            json!(null),
            json!({"x": 120, "y": 80, "width": 1280}),
            json!({"x": "120", "y": 80, "width": 1280, "height": 820}),
            json!({"x": 120, "y": null, "width": 1280, "height": 820}),
        ] {
            assert_eq!(read_bounds(&invalid, &screens), None, "{invalid}");
        }
        assert!(!read_bounds(&json!({"x": 120, "y": 80, "width": 1280, "height": 820, "maximized": 1}), &screens).unwrap().maximized);
    }

    #[test]
    fn a_place_no_screen_shows_is_dropped_but_the_size_and_full_size_are_kept() {
        let screens = [screen_at(0.0, 0.0, 1440.0, 900.0, 1.0)];
        let saved = json!({"x": 2000, "y": 80, "width": 1280, "height": 820, "maximized": true});
        assert_eq!(read_bounds(&saved, &screens), Some(Restore { position: None, size: (1280.0, 820.0), maximized: true, scale: 1.0 }));
        assert_eq!(read_bounds(&saved, &[]).unwrap().position, None);
    }

    #[test]
    fn a_half_out_window_keeps_exactly_the_old_grabbable_title_bar_rules() {
        let screens = [screen_at(0.0, 0.0, 1440.0, 900.0, 1.0)];
        let at = |x, y| json!({"x": x, "y": y, "width": 1200, "height": 820});
        for (x, y, seen) in [(-1000, 80, true), (-1100, 80, false), (1300, 80, true), (1340, 80, false), (120, -10, true), (120, -11, false), (120, 859, true), (120, 860, false)] {
            assert_eq!(read_bounds(&at(x, y), &screens).unwrap().position.is_some(), seen, "x={x}, y={y}");
        }
    }

    #[test]
    fn a_screen_at_another_scale_gives_logical_bounds_and_its_own_scale() {
        let display = rune::Display { id: None, name: None, position: (2560, 100), size: (2560, 1440), scale: 2.0, primary: false };
        let screens = [screen(&display)];
        assert_eq!(screens[0], screen_at(1280.0, 50.0, 1280.0, 720.0, 2.0));
        let saved = json!({"x": 1300, "y": 80, "width": 1000, "height": 600});
        assert_eq!(read_bounds(&saved, &screens), Some(Restore { position: Some((1300.0, 80.0)), size: (1000.0, 600.0), maximized: false, scale: 2.0 }));
    }

    #[test]
    fn the_saved_main_file_is_still_read_by_the_old_app() {
        let folder = folder();
        let mut current = placement(240, 160, 1200, 800);
        current.maximized = false;
        save_main(&folder, current, (1200.0, 800.0));
        let value: Value = serde_json::from_str(&fs::read_to_string(folder.join("window.json")).unwrap()).unwrap();
        assert_eq!(value, json!({"x": 240, "y": 160, "width": 1200, "height": 800, "maximized": false}));
        assert_eq!(main_restore(&folder, &[screen_at(0.0, 0.0, 1440.0, 900.0, 1.0)]).unwrap().position, Some((240.0, 160.0)));

        current.maximized = true;
        save_main(&folder, current, (1440.0, 900.0));
        let value: Value = serde_json::from_str(&fs::read_to_string(folder.join("window.json")).unwrap()).unwrap();
        assert_eq!(value, json!({"x": 240, "y": 160, "width": 1200, "height": 800, "maximized": true}), "maximizing keeps the normal bounds");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn taken_out_bounds_and_the_topmost_choice_keep_the_other_saved_fields() {
        let folder = folder();
        fs::write(folder.join("out-windows.json"), json!({"open": ["session:made-up"], "bounds": {}, "behind": [], "future": 7}).to_string()).unwrap();
        save_out(&folder, "session:made-up", placement(40, 60, 520, 720), (520.0, 720.0));
        save_on_top(&folder, "session:made-up", false);
        let value: Value = serde_json::from_str(&fs::read_to_string(folder.join("out-windows.json")).unwrap()).unwrap();
        assert_eq!(
            value,
            json!({"open": ["session:made-up"], "bounds": {"session:made-up": {"x": 40, "y": 60, "width": 520, "height": 720}}, "behind": ["session:made-up"], "future": 7})
        );
        assert_eq!(out_restore(&folder, "session:made-up", &[screen_at(0.0, 0.0, 1440.0, 900.0, 1.0)]).unwrap().position, Some((40.0, 60.0)));
        save_on_top(&folder, "session:made-up", true);
        let value: Value = serde_json::from_str(&fs::read_to_string(folder.join("out-windows.json")).unwrap()).unwrap();
        assert_eq!(value["behind"], json!([]));
        assert_eq!(value["future"], json!(7));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_window_closed_maximized_is_maximized_again_once_and_not_saved_small_meanwhile() {
        let start = Instant::now();
        let mut window = MainWindow::default();
        assert!(window.placed(MAXIMIZED, start));
        window.closed();
        assert_eq!(window.shown(NORMAL, start), MAXIMIZED, "asked when it is shown");
        assert_eq!(window.shown(NORMAL, start), NORMAL, "asked once: a second request would make it small");
        assert!(!window.placed(NORMAL, start), "not saved small while the answer is awaited");
        assert_eq!(window.shown(NORMAL, start), NORMAL);
        assert!(window.placed(MAXIMIZED, start), "the answer");
        assert!(window.placed(NORMAL, start), "made small by the user right after");
        window.closed();
        assert_eq!(window.shown(NORMAL, start), NORMAL, "closed small");
        assert!(window.placed(NORMAL, start));
    }

    #[test]
    fn a_window_closed_in_full_screen_is_asked_for_what_it_lacks() {
        let start = Instant::now();
        let mut window = MainWindow::default();
        window.placed(FULL_SCREEN, start);
        window.closed();
        assert_eq!(window.shown(NORMAL, start), FULL_SCREEN);
        assert!(!window.placed(NORMAL, start));
        assert!(window.placed(FULL_SCREEN, start));
        assert!(window.placed(BOTH, start));
        window.closed();
        assert_eq!(window.shown(MAXIMIZED, start), FULL_SCREEN);
        assert!(!window.placed(MAXIMIZED, start), "half of the answer");
        assert!(window.placed(BOTH, start));
        window.closed();
        assert_eq!(window.shown(NORMAL, start), BOTH);
    }

    #[test]
    fn a_window_that_is_not_maximized_again_is_saved_as_it_is_after_a_short_time() {
        let start = Instant::now();
        let mut window = MainWindow::default();
        window.placed(MAXIMIZED, start);
        window.closed();
        assert_eq!(window.shown(NORMAL, start), MAXIMIZED);
        assert!(!window.placed(NORMAL, start));
        window.closed();
        assert_eq!(window.shown(NORMAL, start), MAXIMIZED, "closed before the answer, it is still to be maximized");
        assert!(!window.placed(NORMAL, start));
        assert!(!window.placed(NORMAL, start + ANSWER - Duration::from_millis(1)));
        assert!(window.placed(NORMAL, start + ANSWER));
        window.closed();
        assert_eq!(window.shown(NORMAL, start), NORMAL);
    }

    #[test]
    fn a_window_hidden_without_a_close_or_back_maximized_by_itself_is_asked_nothing() {
        let start = Instant::now();
        let mut window = MainWindow::default();
        window.placed(MAXIMIZED, start);
        assert_eq!(window.shown(NORMAL, start), NORMAL, "minimized or covered, not closed");
        window.closed();
        assert_eq!(window.shown(MAXIMIZED, start), NORMAL, "maximized already");
        assert_eq!(window.shown(NORMAL, start), NORMAL);
        assert!(window.placed(NORMAL, start), "made small by the user");
    }

    #[test]
    fn native_chrome_minimum_sizes_and_the_topmost_default_are_set() {
        fn view(_: &crate::Snowkite, _: &mut rune::Cx<crate::Snowkite>) -> rune::El {
            rune::el()
        }
        fn spec() -> rune::SharedWindowSpec<crate::Snowkite> {
            rune::SharedWindowSpec::new("session:made-up", "Snowkite", (720.0, 800.0), view)
        }

        let (outbox, news) = crate::testing::nowhere();
        let app = setup_in(crate::app(crate::Snowkite::new(outbox, news, None, None)), None);
        assert_eq!(app.spec.size, (1440.0, 900.0));
        assert_eq!(app.spec.min_size, Some(MAIN_MIN));
        assert_eq!(app.color_scheme, rune::ColorScheme::Dark);
        assert!(app.placement.on_placement.is_some());
        #[cfg(target_os = "macos")]
        {
            assert_eq!(app.chrome.traffic_lights, Some((14.0, 13.0)));
            assert!(app.chrome.drag_regions, "macOS would move the window by the tabs carried along its top");
        }

        let dressed = dress_in(spec(), None);
        assert_eq!(dressed.min_size, Some(OUT_MIN));
        assert_eq!(dressed.color_scheme, rune::ColorScheme::Dark);
        assert!(dressed.options.always_on_top);
        assert_eq!(dressed.macos_window.level, Some(FLOATING_LEVEL));
        assert_eq!(dressed.macos_window.collection_behavior, Some(1 | 1 << 5 | 1 << 8));

        let folder = folder();
        fs::write(folder.join("out-windows.json"), json!({"behind": ["session:made-up"]}).to_string()).unwrap();
        let dressed = dress_in(spec(), Some(folder.clone()));
        assert!(!dressed.options.always_on_top);
        assert_eq!(dressed.macos_window.level, None);
        assert_eq!(dressed.macos_window.collection_behavior, Some(0));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn saved_numbers_are_finite_integers_the_old_app_accepts() {
        assert_eq!(bounds_json((120.4, 80.6), (1280.4, 820.6), true), json!({"x": 120, "y": 81, "width": 1280, "height": 821, "maximized": true}));
    }
}
