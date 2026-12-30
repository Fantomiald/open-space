//! Every control with real clicks and keys, in a window of its own, and what a screen reader hears of it.

mod buttons;
mod chart;
mod choices;
mod fields;
mod frames;
mod kept;
mod over;
mod qr;
mod shown;
mod tiles;

use rune::runtime::ElementInfo;
use rune::{AppSpec, Cx, El, Env, Key, KeyEvent, Mods, Runtime, TextEdit, col};

use crate::kit::autosave::Status;
use crate::kit::{Copied, Typed};
use crate::theme::{Theme, sizes};

/// What the controls of a test act on.
#[derive(Default)]
pub struct Desk {
    pub theme: Theme,
    pub pressed: Vec<&'static str>,
    pub off: bool,
    pub busy: bool,
    pub chosen: usize,
    pub on: bool,
    pub value: f32,
    pub name: TextEdit,
    pub note: TextEdit,
    pub typed: Typed,
    pub limit: Option<u64>,
    pub open: bool,
    pub place: (f32, f32),
    pub picked: String,
    pub copied: Copied,
    pub status: Option<Status>,
    pub hovered: Option<usize>,
}

pub type Drawn = fn(&Desk, &mut Cx<Desk>) -> El;

pub struct Bench {
    pub rt: Runtime<Desk>,
}

pub const WINDOW: (f32, f32) = (1000.0, 800.0);

impl Bench {
    pub fn of(desk: Desk, view: Drawn) -> Self {
        Self::sized(desk, WINDOW, view)
    }

    pub fn sized(desk: Desk, window: (f32, f32), view: Drawn) -> Self {
        let mut spec = AppSpec::<Desk>::without_init("Controls", window, view);
        spec.fonts = sizes::FONTS;
        spec.families = sizes::FAMILIES;
        spec.poll = Some(|desk, now, _| desk.copied.poll(now));
        let mut rt = spec.with_state(desk).headless_runtime(window, Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        let mut bench = Self { rt };
        bench.draw();
        bench
    }

    pub fn draw(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    /// Time goes by.
    pub fn wait(&mut self, seconds: f64) {
        for _ in 0..(seconds * 60.0).ceil() as usize {
            self.rt.frame(1.0 / 60.0);
        }
    }

    pub fn key(&mut self, key: Key) {
        self.with(key, Mods::default());
    }

    pub fn with(&mut self, key: Key, mods: Mods) {
        self.rt.key(KeyEvent { key, mods });
        self.draw();
    }

    pub fn space(&mut self) {
        self.key(Key::Text(" ".into()));
    }

    pub fn types(&mut self, words: &str) {
        for letter in words.chars() {
            self.key(Key::Text(letter.to_string()));
        }
    }

    pub fn click(&mut self, key: &str) {
        let [x, y, w, h] = self.element(key).rect;
        self.click_at(x + w / 2.0, y + h / 2.0);
    }

    pub fn click_at(&mut self, x: f32, y: f32) {
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.draw();
    }

    pub fn find(&self, key: &str) -> Option<ElementInfo> {
        self.rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting)
    }

    pub fn element(&self, key: &str) -> ElementInfo {
        self.find(key).unwrap_or_else(|| panic!("{key} is not drawn"))
    }

    /// The key of what has the keyboard.
    pub fn focused(&self) -> Option<String> {
        self.rt.elements().into_iter().find(|one| one.focused).and_then(|one| one.key)
    }

    /// What a screen reader hears of the first element with this role and name.
    pub fn heard(&self, role: &str, name: &str) -> serde_json::Value {
        fn walk(node: &serde_json::Value, role: &str, name: &str) -> Option<serde_json::Value> {
            if node["role"] == role && node["name"].as_str().unwrap_or_default() == name {
                return Some(node.clone());
            }
            node["children"].as_array().into_iter().flatten().find_map(|child| walk(child, role, name))
        }
        let tree = serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree");
        walk(&tree, role, name).unwrap_or_else(|| panic!("no {role} {name:?} in {tree:#}"))
    }
}

/// A page with these on it, one under the other.
pub fn page(children: impl IntoIterator<Item = El>) -> El {
    col().w_full().h_full().padding(40.0).gap(12.0).items_start().children(children)
}
