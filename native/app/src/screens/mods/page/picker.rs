//! The choice of what a mod wears (`src/command/ModIconPicker.tsx`): one of the pictures, a logo, or the user's own, with
//! a search over them.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{Cursor, Cx, El, FileDialogOptions, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::rules::js;
use snowkite_core::words::{language, t};

use crate::Snowkite;
use crate::icons::picture::logo_picture;
use crate::icons::search::{Cell, cell_reached, icon_label, icons_named, logo_label, logos_named};
use crate::icons::tools::{is_logo_picture, mod_mark};
use crate::kit::{Button, ring};
use crate::theme::sizes;

const CELL: f32 = 36.0;
const GAP: f32 = 4.0;
const HEIGHT: f32 = 172.0;
/// How wide the choices are, until they were laid out once.
const WIDTH: f32 = 340.0;

/// What a mod wears: a picture by its name, and the logo shown in its place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub icon: String,
    pub logo: Option<String>,
}

/// The state of a choice, kept by the form it is in.
#[derive(Default)]
pub struct Picker {
    pub look: Look,
    search: TextEdit,
    /// the pictures chosen here, the last one first
    imported: Vec<String>,
    unreadable: bool,
    /// the picture on its way from the disk
    coming: Option<Receiver<Option<String>>>,
}

/// Where the state of the choice is.
pub type Kept = fn(&mut Snowkite) -> &mut Picker;

struct Choice {
    key: String,
    name: String,
    look: Look,
}

impl Picker {
    pub fn new(icon: &str, logo: Option<&str>) -> Self {
        Self { look: Look { icon: icon.to_owned(), logo: logo.map(str::to_owned) }, ..Self::default() }
    }

    /// Something is searched: Escape empties the field first.
    pub fn searching(&self) -> bool {
        !self.search.text.is_empty()
    }

    /// Takes the picture that was read, if any: true when something changed.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let read = match self.coming.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return false,
            Some(read) => read.ok().flatten(),
        };
        self.coming = None;
        self.unreadable = read.is_none();
        if let Some(picture) = read {
            self.search = TextEdit::default();
            self.imported.insert(0, picture.clone());
            self.look.logo = Some(picture);
            self.show_picked(tx);
        }
        true
    }

    /// Brings what is worn into view.
    pub fn show_picked(&self, tx: &mut Tx) {
        if let Some(logo) = self.look.logo.as_deref().filter(|logo| !is_logo_picture(logo)) {
            tx.scroll_into_view(format!("mod-icon-logo-{logo}"));
        } else if self.look.logo.is_none() {
            tx.scroll_into_view(format!("mod-icon-{}", self.look.icon));
        }
    }
}

/// Reads the picture at `path` away from the window.
pub(super) fn read(app: &mut Snowkite, path: PathBuf, kept: Kept) {
    let (tell, told) = channel();
    let waker = app.waker.clone();
    std::thread::spawn(move || {
        let _ = tell.send(std::fs::read(path).ok().and_then(logo_picture));
        if let Some(wake) = waker {
            wake();
        }
    });
    kept(app).coming = Some(told);
}

fn import(kept: Kept, tx: &mut Tx) {
    // any file, as the system's own list of pictures differs: what is not one says so
    tx.open_file(FileDialogOptions::default(), move |app: &mut Snowkite, chosen, tx| match chosen {
        Ok(Some(path)) => read(app, path, kept),
        Ok(None) => {}
        Err(error) => app.warn(&error.to_string(), tx),
    });
}

/// The pictures of the user's own there are to choose from: those chosen here, those of the mods, those of the tools.
fn pictures(app: &Snowkite, picker: &Picker) -> Vec<String> {
    let tools = app.state.store.preferences().and_then(|preferences| preferences.tool_logos.as_ref());
    let all = picker.imported.iter().chain(app.state.mods().iter().filter_map(|each| each.logo.as_ref())).chain(tools.into_iter().flat_map(|logos| logos.values()));
    let mut once: Vec<String> = vec![];
    for logo in all.filter(|logo| is_logo_picture(logo)) {
        if !once.contains(logo) {
            once.push(logo.clone());
        }
    }
    once
}

/// The choice, under its name. `picker` is what `kept` gives.
pub fn picker(app: &Snowkite, picker: &Picker, kept: Kept, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = theme.colors;
    let words = &t().mods.settings_view;
    let (asked, look) = (js::trim(&picker.search.text), &picker.look);

    let search = TextField::input(&picker.search, sizes::BODY).key("mod-icon-search").label(words.icon_search).placeholder(words.icon_search, c.text_faint);
    let search = search.on_edit(move |app: &mut Snowkite| &mut kept(app).search).on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let search = &mut kept(app).search;
        let empties = event.key == Key::Escape && search.preedit().is_none() && !search.text.is_empty();
        if empties {
            *search = TextEdit::default();
            kept(app).show_picked(tx);
        }
        empties
    });
    let search = search.on_submit(|_: &mut Snowkite, _: &mut Tx| {}).build().role("searchbox").color(c.text).no_focus_ring().spellcheck(false).grow(1.0).min_w(0.0);
    let search = row()
        .grow(1.0)
        .min_w(0.0)
        .h(sizes::HEIGHT_LARGE)
        .px(10.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .fill(c.field)
        .border(1.0, c.line)
        .focus_within_ring(1.0, -1.0, c.accent.alpha(0.6))
        .child(search);
    let import = Button::new("mod-icon-import", words.icon_import).on_press(move |_: &mut Snowkite, tx: &mut Tx| import(kept, tx)).build(theme);
    let find = row().w_full().gap(sizes::SPACE_2).items_center().child(search).child(import.h(sizes::HEIGHT_LARGE).shrink_by(0.0));

    let icons = icons_named(asked).into_iter().map(|icon| Choice {
        key: format!("mod-icon-{icon}"),
        name: icon_label(icon, language()).to_owned(),
        look: Look { icon: icon.to_owned(), logo: None },
    });
    let logo = |key: String, name: String, logo: String| Choice { key, name, look: Look { icon: look.icon.clone(), logo: Some(logo) } };
    let own = if asked.is_empty() { pictures(app, picker) } else { vec![] };
    let own = own.into_iter().enumerate().map(|(at, each)| logo(format!("mod-icon-own-{at}"), words.icon_picture.to_owned(), each));
    let logos = own.chain(logos_named(asked).into_iter().map(|each| logo(format!("mod-icon-logo-{each}"), logo_label(each), each.to_owned())));
    let groups: Vec<(&str, Vec<Choice>)> =
        [(words.icons, icons.collect()), (words.logos, logos.collect::<Vec<_>>())].into_iter().filter(|(_, choices)| !choices.is_empty()).collect();

    let width = cx.layout_size("mod-icon-choices").map_or(WIDTH, |[width, _]| width).max(CELL);
    let columns = ((width + GAP) / (CELL + GAP)).floor().max(1.0) as usize;
    let wide = (width - GAP * (columns - 1) as f32) / columns as f32;
    // where each cell is, a group under the other
    let (mut cells, mut line): (Vec<Cell>, usize) = (vec![], 0);
    for (_, choices) in &groups {
        cells.extend((0..choices.len()).map(|at| ((at % columns) as f32, (line + at / columns) as f32)));
        line += choices.len().div_ceil(columns);
    }
    let all: std::rc::Rc<[(String, Look)]> = groups.iter().flat_map(|(_, choices)| choices).map(|one| (one.key.clone(), one.look.clone())).collect();
    let cells: std::rc::Rc<[Cell]> = cells.into();
    let picked = |one: &Look| if look.logo.is_some() { one.logo == look.logo } else { one.logo.is_none() && one.icon == look.icon };
    let reachable = all.iter().position(|(_, one)| picked(one)).unwrap_or(0);

    let mut at = 0;
    let none = groups.is_empty();
    let drawn = groups.into_iter().map(|(title, choices)| {
        let head = text(title.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text_muted).role("heading");
        let mut grid = row().w_full().flex_wrap().gap(GAP);
        for one in choices {
            let on = picked(&one.look);
            let ink = if on { c.accent } else { c.text_muted };
            let mark = mod_mark(None, &one.look.icon, one.look.logo.as_deref(), sizes::ICON_MD, ink).group_color(if on { c.accent } else { c.text });
            let cell = row().key(one.key).size(wide, CELL).center().radius(sizes::RADIUS_MD).hover_group().fill(if on { c.accent_soft } else { c.shade_2 }).cursor(Cursor::Pointer);
            let cell = ring(cell.border(1.0, if on { c.accent } else { c.tint_2 }).hover_border(if on { c.accent } else { c.tint_3 }), theme);
            let (all, cells, own) = (all.clone(), cells.clone(), at);
            let cell = cell.role("radio").checked(on).label(one.name.clone()).help(one.name).focusable(at == reachable).on_key(
                move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
                    let Some(to) = cell_reached(&event.key, own, &cells) else { return false };
                    let (key, look) = &all[to];
                    kept(app).look = look.clone();
                    tx.focus_when_shown(key.clone(), true);
                    true
                },
            );
            let look = one.look;
            grid = grid.child(cell.on_press(move |app: &mut Snowkite, _: &mut Tx| kept(app).look = look.clone()).child(mark));
            at += 1;
        }
        col().key(title.to_owned()).w_full().gap(GAP).role("group").label(title.to_owned()).child(head).child(grid)
    });
    let drawn: Vec<El> = drawn.collect();
    let choices = col().key("mod-icon-choices").w_full().gap(sizes::SPACE_3).role("radiogroup").label(words.icon).children(drawn);
    let nothing = none.then(|| text(words.icon_none).font(sizes::SMALL).color(c.text_muted));
    let said = row().w_full().role("status").children(nothing);
    // another search starts at its top
    let area = col().key(format!("mod-icon-area-{asked}")).w_full().h(HEIGHT).scroll(ScrollSpec::default()).child(choices).child(said);
    let trouble = picker.unreadable.then(|| text(t().addons.panel.logo.unreadable).font(sizes::SMALL).color(c.error).wrap().role("alert"));
    let name = text(words.icon).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_muted).a11y_hidden();
    col().w_full().gap(sizes::SPACE_2).child(name).child(find).children(trouble).child(el().w_full().child(area))
}
