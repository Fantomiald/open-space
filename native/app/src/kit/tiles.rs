//! What is chosen by its picture: a style, a wallpaper, a banner. One look for all of them, the tile that adds one
//! included.

use rune::{Cursor, El, col, el, row, text};
use rune_kit::headless;

use super::ring;
use crate::icons;
use crate::theme::{Theme, sizes};

/// Between two tiles side by side, and between two lines of them: the ring of the chosen one stays clear of the others.
pub const ACROSS: f32 = 12.0;
pub const DOWN: f32 = 16.0;

/// The narrowest a style or a wallpaper is.
pub const LEAST: f32 = 100.0;

/// How wide each tile is in `room`, none narrower than `least`.
pub fn width(room: f32, least: f32) -> f32 {
    let columns = ((room + ACROSS) / (least + ACROSS)).floor().max(2.0);
    ((room + ACROSS) / columns - ACROSS).floor()
}

pub fn container() -> El {
    row().w_full().flex_wrap().gaps(DOWN, ACROSS)
}

const NAME: f32 = 20.0;
const UNDER: f32 = 6.0;

/// The button a tile has of its own, at the end of the line of its name: `rank` is the one of the tile among those of
/// `container`, which this goes over. Beside the choice, not in it: a press of one is not a press of the other.
pub fn action(rank: usize, room: f32, (width, high): (f32, f32), button: El) -> El {
    let columns = (((room + ACROSS) / (width + ACROSS)).floor() as usize).max(1);
    let (left, top) = ((rank % columns) as f32 * (width + ACROSS), (rank / columns) as f32 * (high + UNDER + NAME + DOWN));
    row().absolute(left, top + high + UNDER - 2.0).size(width, NAME + 4.0).items_center().justify_end().child(button)
}

/// What an `action` leaves to the name.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Beside {
    #[default]
    Nothing,
    Icon,
}

pub struct Tile {
    key: String,
    name: String,
    width: f32,
    high: f32,
    on: bool,
    faint: bool,
    help: Option<String>,
    /// after the name
    after: Option<El>,
    /// the end of the line of the name is left to an `action`, or all of it
    beside: Beside,
    inside: Vec<El>,
}

impl Tile {
    pub fn new(key: impl Into<String>, name: impl Into<String>, (width, high): (f32, f32)) -> Self {
        Self { key: key.into(), name: name.into(), width, high, on: false, faint: false, help: None, after: None, beside: Beside::Nothing, inside: vec![] }
    }

    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    pub fn faint(mut self, faint: bool) -> Self {
        self.faint = faint;
        self
    }

    pub fn help(mut self, help: Option<impl Into<String>>) -> Self {
        self.help = help.map(Into::into);
        self
    }

    pub fn after(mut self, after: Option<El>) -> Self {
        self.after = after;
        self
    }

    pub fn beside(mut self, beside: Beside) -> Self {
        self.beside = beside;
        self
    }

    /// The picture, which fills the tile.
    pub fn picture(mut self, inside: impl IntoIterator<Item = El>) -> Self {
        self.inside.extend(inside);
        self
    }

    /// What adds one: its icon alone.
    pub fn icon(self, icon: El, theme: &Theme) -> Self {
        let c = &theme.colors;
        let icon = icons::sized(icon, sizes::ICON_MD).color(c.text_muted).group_color(c.text);
        self.picture([row().w_full().h_full().center().fill(c.tint_1).child(icon)])
    }

    fn face(&mut self, theme: &Theme) -> El {
        let c = &theme.colors;
        let edge = sizes::BORDER;
        // inside its edge, which a page of a mod would cover
        let picture = el().absolute(edge, edge).size(self.width - 2.0 * edge, self.high - 2.0 * edge).clip_rounded(sizes::RADIUS_MD - edge);
        let picture = picture.children(std::mem::take(&mut self.inside));
        let frame = el().w_full().h(self.high).radius(sizes::RADIUS_MD).border(edge, c.tint_3).group_border(c.tint_4).child(picture);
        let chosen = self.on.then(|| {
            let out = 4.0;
            el().absolute(-out, -out).size(self.width + 2.0 * out, self.high + 2.0 * out).radius(sizes::RADIUS_MD + out).border(2.0, c.accent).inert()
        });
        let name = text(self.name.clone()).font(sizes::LABEL).color(if self.on { c.text } else { c.text_muted }).group_color(c.text).truncate().shrink().a11y_hidden();
        let name = row().w_full().h(NAME).gap(4.0).items_center().child(name).children(self.after.take());
        let name = match self.beside {
            Beside::Nothing => name,
            Beside::Icon => name.pr(28.0),
        };
        let body = col().key(self.key.clone()).w(self.width).gap(UNDER).radius(sizes::RADIUS_MD).hover_group().child(frame.children(chosen)).child(name);
        let body = if self.faint { body.opacity(0.5) } else { body.cursor(Cursor::Pointer) };
        ring(if let Some(help) = self.help.take() { body.help(help) } else { body }, theme)
    }

    /// One of a group.
    pub fn choice(mut self, id: impl Into<String>, said: impl Into<String>, theme: &Theme) -> headless::RadioItem {
        let face = self.face(theme);
        headless::RadioItem::new(id, said).visual(face)
    }

    /// One that does something when pressed.
    pub fn button(mut self, theme: &Theme) -> headless::Button {
        let face = self.face(theme);
        headless::Button::new(face).label(self.name).disabled(self.faint)
    }
}
