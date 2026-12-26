//! Colours, themes, fonts and sizes.
//!
//! A screen reads the colours of the style shown in `app.look.theme`, and the sizes and text styles in `sizes`. What the
//! user chose comes from their settings: `Choice::read`, then `choose`, and every window is drawn again.

mod colors;
pub mod sizes;
pub mod style;
pub mod tags;
pub mod terminal;
#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::sync::{Arc, OnceLock};

use atrium_core::state::workspace::terminal::Palette;
use atrium_core::state::{Change, store};
use rune::tok::{Family, TextStyle};
use rune::{App, AppHandle, Color, ColorScheme, Cx, Shadow, Tx};
use serde_json::Value;

pub use colors::Colors;
use style::{Rgb, Style, built_in};

use crate::{Atrium, MAIN, Place};

const CLASSIC: &str = "classic";

/// All that a window style gives.
#[derive(Debug, PartialEq)]
pub struct Theme {
    pub light: bool,
    pub colors: Colors,
    /// The shadows, all of a list to be given to `El::box_shadow`: of what is a little above, of what is over
    /// everything, of a pane, of a menu.
    pub raised: Vec<Shadow>,
    pub overlay: Vec<Shadow>,
    pub glass: Vec<Shadow>,
    pub menu: Vec<Shadow>,
    pub terminal: Palette,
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
        let (light, colors) = (style.is_light(), Colors::of(style));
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
            raised,
            overlay,
            glass,
            menu: vec![shadow(16.0, 40.0, colors.shade_3), shadow(2.0, 6.0, colors.shade_2)],
            terminal: terminal::palette(&colors),
            // its accent and its "at work" are two blues: two models would look the same
            second_series: if name == "github" { Color::srgb(0xdb6d28) } else { colors.series_1 },
            colors,
        }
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

    /// The dot of a tag, from where it falls in the colours (`tags::session_hues`): deeper on a light style.
    pub fn tag_dot(&self, hue: usize) -> Color {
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
        }
    }

    pub fn theme(&self) -> Theme {
        Theme::of(&self.name, &self.style)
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
    /// steps from the natural size
    zoom: i32,
    /// the app once it exists: its menus, title bars and system panels go light or dark with the style
    chrome: Arc<OnceLock<AppHandle<Atrium>>>,
    sight: Cell<Sight>,
}

/// Whether anyone sees the main window. Rune can panic planning how the room of a removed node closes, in the first commit
/// after a window nobody draws has rested, and plans nothing with reduced motion: so the window asks for it while it is
/// closed or out of sight, and for the commit it comes back with, which can run while it already counts as visible.
#[derive(Clone, Copy, Default, PartialEq)]
enum Sight {
    #[default]
    Seen,
    Unseen,
    /// visible again, not committed yet
    Back,
    /// committed once since: the next poll gives the motion back
    Drawn,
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
        self.theme = choice.theme();
        self.choice = choice;
        self.dress_chrome();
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

/// `App::on_visibility`, which only the main window has.
pub fn seen(app: &mut Atrium, visible: bool, _: &mut Tx) {
    app.look.sight.set(if visible { Sight::Back } else { Sight::Unseen });
}

impl Place for Look {
    fn poll(app: &mut Atrium, _: f64, tx: &mut Tx) -> bool {
        let back = tx.window_key().is_none_or(|key| key == MAIN) && app.look.sight.get() == Sight::Drawn;
        if back {
            app.look.sight.set(Sight::Seen);
        }
        back
    }

    fn changed(app: &mut Atrium, change: &Change, tx: &mut Tx) {
        if *change != Change::Store(store::Change::Preferences) {
            return;
        }
        // this computer's, as the state keeps them: from the first words of the server, never a machine's
        if let Some(settings) = app.state.store.preferences().and_then(|settings| serde_json::to_value(settings).ok()) {
            app.look.choose(Choice::read(&settings), tx);
        }
    }
}

/// Makes the app of a state: its windows' menus and title bars follow the style of its `look`.
pub fn dressed(atrium: Atrium, make: impl FnOnce(Atrium) -> App<Atrium>) -> App<Atrium> {
    let chrome = atrium.look.chrome.clone();
    let app = make(atrium);
    let handle = app.handle();
    // the style the state was made with
    handle.set_color_scheme(ColorScheme::Dark);
    // set once, just made
    let _ = chrome.set(handle);
    app
}

/// What every window does before it draws: its size, its motion, and what the controls share.
pub fn dress(app: &Atrium, cx: &mut Cx<Atrium>) {
    crate::kit::dress(&app.look.theme, cx);
    cx.zoom(app.look.zoom() * cx.system_text_scale());
    let unseen = cx.window_key().is_none_or(|key| key == MAIN) && app.look.sight.get() != Sight::Seen;
    if unseen && app.look.sight.get() == Sight::Back {
        app.look.sight.set(Sight::Drawn);
        // for the poll that gives the motion back
        if let Some(wake) = &app.waker {
            wake();
        }
    }
    // off, the system still decides
    if unseen || app.look.choice.reduce_motion {
        cx.reduced_motion(true);
    }
}
