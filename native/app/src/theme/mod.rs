//! Colours, themes, fonts and sizes.
//!
//! A screen reads the colours of the style shown in `app.look.theme`, and the sizes and text styles in `sizes`. What the
//! user chose comes from their settings: `Choice::read`, then `choose`, and every window is drawn again.

mod colors;
pub mod files;
pub mod sizes;
pub mod style;
pub mod tags;
pub mod terminal;
#[cfg(test)]
mod tests;
pub mod wallpaper;

use std::sync::LazyLock;

use std::sync::{Arc, OnceLock};

use rune::tok::{Family, TextStyle};
use rune::{App, AppHandle, Color, ColorScheme, Cx, El, Shadow, Tx};
use serde_json::Value;
use snowkite_core::state::workspace::terminal::Palette;
use snowkite_core::state::{Change, store};

pub use colors::Colors;
use style::{Rgb, Style, built_in};
use wallpaper::{Light, Panes, Wallpaper, Wanted};

use crate::{Place, Snowkite};

const CLASSIC: &str = "classic";

/// `--destroy`: under white words, the same in every style.
pub static DESTROY: LazyLock<Color> = LazyLock::new(|| Color::srgb(0xcf3a41));

/// All that a window style gives.
#[derive(Debug, PartialEq)]
pub struct Theme {
    pub light: bool,
    /// `tagColors`: off, every tag is grey
    pub tag_colors: bool,
    pub colors: Colors,
    /// The shadows, all of a list to be given to `El::box_shadow`: of what is a little above, of what is over
    /// everything, of a pane, of a menu.
    pub raised: Vec<Shadow>,
    pub overlay: Vec<Shadow>,
    pub glass: Vec<Shadow>,
    pub menu: Vec<Shadow>,
    pub terminal: Palette,
    pub panes: Panes,
    solid_node: Color,
    /// under the rail: the floor, or a panel of its own over a picture
    pub side: Color,
    /// under what one works on: the one frame of a page, or of the sessions side by side
    pub page: Color,
    /// under a block of a page: nothing but its edge once panels are see-through
    pub block: Color,
    /// the colour the style gives the second usage series
    second_series: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Choice::default().theme()
    }
}

fn shadow(y: f32, blur: f32, color: Color) -> Shadow {
    Shadow { x: 0.0, y, blur, spread: 0.0, color, inset: false }
}

impl Theme {
    /// The theme of a style, named as the settings name it.
    pub fn of(name: &str, style: &Style) -> Self {
        Self::over(name, style, 1.0, None)
    }

    /// The same with panels of this opacity over a picture.
    fn over(name: &str, style: &Style, opacity: f32, picture: Option<&Light>) -> Self {
        let light = style.is_light();
        let plain = Colors::of(style, &[]);
        let [floor, nav, work, text] = [plain.floor, plain.nav, plain.work, plain.text].map(Rgb::of);
        let (panes, behind) = Panes::over(picture, opacity, floor, [nav, work], text);
        let colors = if behind.is_empty() { plain } else { Colors::of(style, &behind) };
        let dim = |alpha: f32| Color::srgb(0x18181b).alpha(alpha);
        let black = |alpha: f32| Color::BLACK.alpha(alpha);
        let (raised, overlay, glass) = if light {
            (vec![shadow(1.0, 2.0, dim(0.06)), shadow(4.0, 12.0, dim(0.06))], vec![shadow(12.0, 40.0, dim(0.14)), shadow(2.0, 6.0, dim(0.06))], vec![shadow(12.0, 32.0, dim(0.1))])
        } else {
            (
                vec![shadow(1.0, 2.0, black(0.5)), shadow(4.0, 16.0, black(0.35))],
                vec![shadow(12.0, 48.0, black(0.65))],
                vec![Shadow { inset: true, ..shadow(1.0, 0.0, Color::WHITE.alpha(0.07)) }, shadow(18.0, 50.0, Color::srgb(0x04050e).alpha(0.45))],
            )
        };
        Self {
            light,
            tag_colors: true,
            raised,
            overlay,
            glass,
            menu: vec![shadow(16.0, 40.0, colors.shade_3), shadow(2.0, 6.0, colors.shade_2)],
            terminal: terminal::palette(&colors),
            // its accent and its "at work" are two blues: two models would look the same
            panes,
            solid_node: colors.node,
            side: if picture.is_some() { colors.nav } else { colors.floor },
            page: if panes.see_through() { colors.work } else { colors.canvas },
            block: if panes.see_through() { Color::TRANSPARENT } else { colors.work },
            second_series: if name == "github" { Color::srgb(0xdb6d28) } else { colors.series_1 },
            colors: colors.on(panes),
        }
    }

    /// The colour of what is laid over the frame of a page, which lets as much through.
    pub fn sheet(&self) -> Color {
        if self.panes.see_through() { Color::TRANSPARENT } else { self.page }
    }

    /// The card of a step of a pipeline: always there, the links go under it.
    pub fn step(&self) -> Color {
        self.solid_node
    }

    /// A field that text is typed in over a panel: always there, however see-through the panel.
    pub fn typed_in(&self) -> Color {
        let field = self.colors.field;
        if self.panes.see_through() { field.alpha(0.45 + 0.55 * self.panes.opacity) } else { field }
    }

    /// The models of the usage charts, in the order of what they cost.
    pub fn series(&self) -> [Color; 4] {
        [self.colors.series_0, self.second_series, self.colors.series_2, self.colors.series_3]
    }

    /// The stops of a working card, from top to bottom.
    pub fn work_fill(&self) -> [(f32, Color); 2] {
        [(0.0, self.colors.work), (0.7, self.colors.work_low)]
    }

    /// The stops of the rail and of the bars at the side, from top to bottom.
    pub fn nav_fill(&self) -> [(f32, Color); 2] {
        [(0.0, self.colors.nav), (0.7, self.colors.nav_low)]
    }

    /// The dot of a tag, from where it falls in the colours (`tags::session_hues`).
    pub fn tag_dot(&self, hue: usize) -> Color {
        if self.tag_colors { self.tag_swatch(hue) } else { self.colors.text_faint }
    }

    /// The words of a tag and its outline, in its colour (`tags::session_hues`).
    pub fn tag_ink(&self, hue: usize) -> (Color, Color) {
        let c = &self.colors;
        if !self.tag_colors {
            return (c.text_secondary, c.tint_3);
        }
        let tag = tags::COLORS[hue % tags::COLORS.len()];
        let (words, edge) = if self.light { (0.62, 0.48) } else { (0.38, 0.32) };
        (Color::srgb(tag.mix(Rgb::of(c.text), words).packed()), Color::srgb(tag.packed()).alpha(edge))
    }

    /// One of the twelve colours of tags: deeper on a light style.
    pub fn tag_swatch(&self, hue: usize) -> Color {
        let tag = tags::COLORS[hue % tags::COLORS.len()];
        Color::srgb(if self.light { tag.mix(Rgb::of(self.colors.text), 0.3) } else { tag }.packed())
    }
}

/// What the user chose of the look.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    /// one of `style::built_ins`, or "custom"
    pub name: String,
    pub style: Style,
    /// what conversations are written in
    pub thread_font: Family,
    /// how large they are written
    pub thread_size: f32,
    /// the most their lines take, with the message box and what is asked over it; no end for the whole window
    pub thread_width: f32,
    /// conversations as lines of a terminal, closer together than bubbles
    pub terminal_thread: bool,
    pub reduce_motion: bool,
    pub wallpaper: Wanted,
    pub tag_colors: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self::read(&Value::Null)
    }
}

impl Choice {
    /// From the settings, as the server sends them. A style that is unknown, gone or unreadable is the classic one.
    pub fn read(preferences: &Value) -> Self {
        let text = |key: &str| preferences.get(key).and_then(Value::as_str).unwrap_or_default();
        let is = |key: &str| preferences.get(key).and_then(Value::as_bool).unwrap_or_default();
        let name = text("windowStyle");
        let saved = || preferences.get("customStyles")?.as_array()?.iter().find(|style| style["id"] == text("customStyleId"));
        let chosen = if name == "custom" {
            saved().and_then(|saved| Style::parse(&saved["colors"]))
        } else {
            built_in(name).map(|own| match preferences.get("styleOverrides").and_then(|all| Style::parse(all.get(name)?)) {
                Some(mut changed) => {
                    for (key, color) in own.more {
                        changed.more.entry(key).or_insert(color);
                    }
                    changed
                }
                None => own,
            })
        };
        let (name, style) = match chosen {
            Some(style) => (name, style),
            None => (CLASSIC, built_in(CLASSIC).expect("the classic style")),
        };
        Self {
            name: name.to_owned(),
            style,
            thread_font: match text("threadFont") {
                "inter" => Family::Named("Inter"),
                "jakarta" => Family::Named("Plus Jakarta Sans"),
                "system" => Family::Named(SYSTEM_FONT),
                "mono" => Family::Mono,
                _ => Family::Sans,
            },
            thread_size: match text("threadSize") {
                "small" => 13.0,
                "large" => 16.0,
                "larger" => 18.0,
                _ => sizes::TEXT_MD,
            },
            thread_width: match text("threadWidth") {
                "narrow" => 704.0,
                "medium" => 928.0,
                _ => f32::INFINITY,
            },
            terminal_thread: is("terminalThread"),
            reduce_motion: is("reduceMotion"),
            tag_colors: preferences.get("tagColors").and_then(Value::as_bool).unwrap_or(true),
            wallpaper: Wanted {
                id: text("wallpaper").to_owned(),
                version: text("wallpaperVersion").to_owned(),
                opacity: preferences.get("panelOpacity").and_then(Value::as_f64).map_or(1.0, |percent| (percent / 100.0).clamp(0.0, 1.0) as f32),
            },
        }
    }

    pub fn theme(&self) -> Theme {
        self.drawn(None)
    }

    fn drawn(&self, picture: Option<&Light>) -> Theme {
        Theme { tag_colors: self.tag_colors, ..Theme::over(&self.name, &self.style, self.wallpaper.opacity, picture) }
    }

    pub fn still(&self) -> bool {
        self.reduce_motion
    }

    /// What a conversation is written in.
    pub fn thread_text(&self) -> TextStyle {
        let size = if self.thread_font == Family::Mono { self.thread_size * 0.9375 } else { self.thread_size };
        TextStyle::new(size, sizes::REGULAR).lh(size * sizes::LEADING).family(self.thread_font)
    }
}

/// The system's own font: by the name Rune gives it on a Mac, on Windows, then on the usual Linux desktops.
const SYSTEM_FONT: &str = "System Font, Segoe UI, Adwaita Sans, Cantarell, Ubuntu, Noto Sans, DejaVu Sans";

/// The look of every window: there is one, as there is one state.
#[derive(Default)]
pub struct Look {
    pub theme: Theme,
    choice: Choice,
    wallpaper: Wallpaper,
    /// steps from the natural size
    zoom: i32,
    /// the app once it exists: its menus, title bars and system panels go light or dark with the style
    chrome: Arc<OnceLock<AppHandle<Snowkite>>>,
}

impl Look {
    pub fn choice(&self) -> &Choice {
        &self.choice
    }

    /// Shows a style, a font or a motion in every window at once: what the settings say, or one being tried.
    pub fn choose(&mut self, choice: Choice, tx: &mut Tx) {
        if choice == self.choice {
            return;
        }
        // one style after the other, not a fade between the two
        tx.instant();
        let restyled = (&self.choice.name, &self.choice.style) != (&choice.name, &choice.style);
        self.choice = choice;
        self.paint();
        if restyled {
            self.dress_chrome();
        }
    }

    fn paint(&mut self) {
        let light = self.wallpaper.shown.as_ref().map(|shown| &shown.light);
        self.theme = self.choice.drawn(light);
    }

    /// The picture behind everything. Its place is there without one: what comes after it would start again, scrolled to
    /// its top, each time a picture comes or goes.
    pub fn floor(&self) -> El {
        self.wallpaper.floor(self.theme.panes, self.theme.colors.floor).unwrap_or_else(|| rune::el().key("wallpaper").absolute(0.0, 0.0).size(0.0, 0.0))
    }

    /// Fills a panel of the window, whose `key` is its own there: call it before its first child.
    pub fn pane(&self, panel: El, key: &str, fill: [(f32, Color); 2]) -> El {
        let theme = &self.theme;
        if theme.panes.see_through() {
            panel.child(self.wallpaper.ground(key, fill, theme.panes, theme.colors.floor, wallpaper::PANEL_RADIUS))
        } else {
            panel.child(wallpaper::no_ground()).linear_gradient(std::f32::consts::PI, fill)
        }
    }

    /// The rail is laid on the floor. Over a picture it keeps a ground, to stay
    /// readable. `key`: its own in the window.
    pub fn side(&self, panel: El, key: &str) -> El {
        if self.wallpaper.shown.is_some() {
            self.pane(panel.border(1.0, self.theme.colors.border), key, self.theme.nav_fill())
        } else {
            panel.border(1.0, Color::TRANSPARENT).child(wallpaper::no_ground())
        }
    }

    /// The frame of a column: a list at the side, a session, or a page with its head, its blocks and what is beside them.
    pub fn page(&self, panel: El, key: &str) -> El {
        self.flat_pane(panel.border(1.0, self.theme.colors.border), key, self.theme.page)
    }

    #[cfg(test)]
    pub fn wear_a_test_wallpaper(&mut self) {
        self.choice.wallpaper.opacity = 0.6;
        self.wallpaper.wear_for_a_test();
        self.paint();
    }

    #[cfg(test)]
    pub fn wallpaper_seen_from(&self, key: &str) -> [f32; 4] {
        self.wallpaper.seen_by(key)
    }

    /// The same, of one colour.
    pub fn flat_pane(&self, panel: El, key: &str, fill: Color) -> El {
        if self.theme.panes.see_through() { self.pane(panel, key, [(0.0, fill), (1.0, fill)]) } else { panel.child(wallpaper::no_ground()).fill(fill) }
    }

    fn dress_chrome(&self) {
        if let Some(app) = self.chrome.get() {
            app.set_color_scheme(if self.theme.light { ColorScheme::Light } else { ColorScheme::Dark });
        }
    }

    /// How many times its natural size everything is, text included: the page's zoom, by the same steps.
    pub fn zoom(&self) -> f32 {
        1.2_f32.powf(self.zoom as f32 / 2.0)
    }

    /// Larger by `steps`, or smaller below zero, between a quarter and five times.
    pub fn zoom_by(&mut self, steps: i32) {
        self.zoom = self.zoom.saturating_add(steps).clamp(-15, 17);
    }

    pub fn zoom_reset(&mut self) {
        self.zoom = 0;
    }
}

impl Place for Look {
    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let look = &mut app.look;
        let changed = look.wallpaper.follow(&look.choice.wallpaper, look.theme.light, app.link.as_ref(), tx);
        if changed {
            tx.instant();
            look.paint();
        }
        changed
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if *change != Change::Store(store::Change::Preferences) {
            return;
        }
        app.look.wallpaper.retry();
        // this computer's, as the state keeps them: from the first words of the server, never a machine's
        if let Some(settings) = app.state.store.preferences().and_then(|settings| serde_json::to_value(settings).ok()) {
            app.look.choose(Choice::read(&settings), tx);
        }
    }
}

/// Makes the app of a state: its windows' menus and title bars follow the style of its `look`.
pub fn dressed(snowkite: Snowkite, make: impl FnOnce(Snowkite) -> App<Snowkite>) -> App<Snowkite> {
    let chrome = snowkite.look.chrome.clone();
    let app = make(snowkite);
    let handle = app.handle();
    // the style the state was made with
    handle.set_color_scheme(ColorScheme::Dark);
    // set once, just made
    let _ = chrome.set(handle);
    app
}

/// What every window does before it draws: its size, its motion, and what the controls share.
pub fn dress(app: &Snowkite, cx: &mut Cx<Snowkite>) {
    crate::kit::dress(&app.look.theme, cx);
    cx.zoom(app.look.zoom() * cx.system_text_scale());
    app.look.wallpaper.draws(cx.window_key().unwrap_or(crate::MAIN), [cx.window_width(), cx.window_height()]);
    // off, the system still decides
    if app.look.choice.reduce_motion {
        cx.reduced_motion(true);
    }
}
