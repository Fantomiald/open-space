//! What the four sections have that the rows of the settings ([`super::super::main::look`]) do not: steps, tables that
//! become lists, questions asked in place of a line, values to copy.

use rune::{Color, Cursor, Cx, El, IntoPressHandler, LiveRegion, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless;

use atrium_core::rules::js;

use super::Links;
use crate::Atrium;
use crate::icons;
use crate::kit::{Button, Copied, Field, ring, shown};
use crate::screens::settings::main::look::{PHONE, PHONE_SIDE, Row};
use crate::theme::{Theme, sizes};

/// The widest a section is for its table to become a list.
const NARROW: f32 = 640.0;
/// `MAX_DEVICE_NAME`, shared/devices.ts, and `MAX_MESSENGER_NAME`.
pub const MAX_NAME: usize = 40;

/// The theme, and how much room there is.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    pub theme: &'a Theme,
    pub phone: bool,
    /// its tables are lists
    pub narrow: bool,
}

impl<'a> Look<'a> {
    pub fn new(app: &'a Atrium, key: &str, cx: &Cx<Atrium>) -> Self {
        let room = cx.layout_size(key).map_or_else(|| cx.window_width() - 346.0, |[width, _]| width);
        Self { theme: &app.look.theme, phone: cx.window_width() <= PHONE, narrow: room <= NARROW }
    }

    /// On each side of what is written: on a phone the lines go to the edges.
    pub fn side(self) -> f32 {
        if self.phone { PHONE_SIDE } else { 0.0 }
    }

    /// The title of a group, what is at its right, and before it the number of a step.
    pub fn title(self, said: &str, first: bool, step: Option<&str>, action: Option<El>) -> El {
        let c = &self.theme.colors;
        let above = match (self.phone, first) {
            (true, _) => 24.0,
            (_, true) => 32.0,
            _ => 40.0,
        };
        let number = step.map(|step| {
            let step = text(step.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text);
            row().size(18.0, 18.0).center().radius(9.0).border(1.0, c.line).child(step).a11y_hidden()
        });
        let title = text(said.to_owned()).font(sizes::HEADING.lh(24.0)).color(c.text).truncate().shrink().role("heading");
        let line = row().w_full().gap(8.0).items_center().children(number).child(title);
        let line = match action {
            Some(action) => line.child(el().grow(1.0)).child(action),
            None => line,
        };
        line.pt(above).px(self.side())
    }

    /// Words under a title.
    pub fn note(self, said: &str) -> El {
        row().w_full().pt(4.0).pb(8.0).px(self.side()).child(self.small(said).w_full())
    }

    /// What is under a title, from its hairline.
    pub fn card(self, body: impl IntoIterator<Item = El>) -> El {
        col().w_full().pt(12.0).child(self.line(self.theme.colors.tint_4)).children(body)
    }

    fn line(self, color: Color) -> El {
        el().w_full().h(1.0).fill(color)
    }

    /// Settings with a hairline between them, always the same ones.
    pub fn rows(self, rows: impl IntoIterator<Item = Row>) -> Vec<El> {
        self.lines(rows.into_iter().enumerate().map(|(at, one)| (at.to_string(), self.built(one))))
    }

    /// Rows that come and go, each under a key of its own.
    pub fn lines(self, rows: impl IntoIterator<Item = (String, El)>) -> Vec<El> {
        let above = |at: usize| (at > 0).then(|| self.line(self.theme.colors.tint_1));
        rows.into_iter().enumerate().map(|(at, (key, one))| col().key(format!("{key}-line")).w_full().children(above(at)).child(one)).collect()
    }

    pub fn small(self, said: &str) -> El {
        text(said.to_owned()).font(sizes::SMALL.lh(18.0)).color(self.theme.colors.text_muted).wrap()
    }

    pub fn body(self, said: &str) -> El {
        text(said.to_owned()).font(BODY).color(self.theme.colors.text).wrap()
    }

    /// An icon, and words that wrap beside it.
    pub fn told(self, icon: El, said: El, ink: Color) -> El {
        row().w_full().gap(8.0).child(icons::sized(icon, sizes::ICON_MD).color(ink)).child(said.shrink().min_w(0.0))
    }

    /// A line under a list: how the keys are kept, what a device may do.
    pub fn kept(self, icon: El, said: &str, ink: Color) -> El {
        self.told(icon, self.small(said), ink).items_center().px(self.side())
    }

    /// Something to set right, in amber.
    pub fn warning(self, key: &str, said: &str, alert: bool) -> El {
        let ink = self.theme.colors.permission;
        let words = self.small(said).color(ink);
        let line = self.told(icons::alert(), words, ink).key(key.to_owned()).label(said.to_owned());
        if alert { line.role("alert").live_region(LiveRegion::Assertive) } else { line.role("status").live_region(LiveRegion::Polite) }
    }

    /// What went wrong, in its red box.
    pub fn error(self, key: &str, said: &str) -> El {
        let c = &self.theme.colors;
        let words = text(said.to_owned()).font(BODY).color(c.error).wrap().w_full();
        let body = row().key(key.to_owned()).w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error);
        body.role("alert").label(said.to_owned()).live_region(LiveRegion::Assertive).child(words)
    }

    /// Nothing yet, and what to do about it.
    pub fn empty(self, icon: El, title: &str, said: &str, action: Option<El>) -> El {
        let c = &self.theme.colors;
        let tile = row().size(40.0, 40.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.line);
        let tile = tile.mb(4.0).child(icons::sized(icon, sizes::ICON_LG).color(c.text_secondary));
        let title = text(title.to_owned()).font(sizes::STRONG).color(c.text).wrap();
        let said = self.small(said).max_w(288.0).align(rune::Align::Center);
        col().w_full().py(40.0).px(16.0).gap(8.0).items_center().child(tile).child(title).child(said).children(action.map(|action| row().pt(8.0).child(action)))
    }

    /// What is under way, or typed, inside a card.
    pub fn inside(self) -> El {
        col().w_full().padding(16.0).gap(12.0)
    }

    /// A setting, with its control beside it.
    pub fn built(self, row: Row) -> El {
        row.build(self.theme, self.phone, false)
    }

    /// The rows of a table under the names of its columns, each under a key of its own. One of a single cell takes it all.
    pub fn table(self, key: &str, name: &str, columns: &[Column], rows: impl IntoIterator<Item = (String, Vec<El>)>) -> El {
        let c = &self.theme.colors;
        let line = |cells: Vec<El>, role: &'static str| {
            let cells = columns.iter().zip(cells).map(|(column, cell)| {
                let body = row().min_w(0.0).px(12.0).items_center().role(role).child(cell);
                let body = if column.end { body.justify_end() } else { body };
                if column.share > 0.0 { body.grow(column.share).flex_basis(0.0).shrink() } else { body.w(column.width) }
            });
            row().w_full().px(12.0).items_center().role("row").children(cells)
        };
        let titles = columns.iter().map(|column| {
            // the one of the buttons is only read out
            let title = if column.end { el().label(column.name) } else { text(column.name).font(sizes::LABEL).color(c.text_muted).truncate().shrink() };
            title.min_w(0.0)
        });
        let titles = line(titles.collect(), "columnheader").h(35.0);
        let rows = rows.into_iter().map(|(key, mut cells)| {
            let drawn = if cells.len() == columns.len() { line(cells, "cell").py(8.0) } else { cells.remove(0) };
            col().key(format!("{key}-line")).w_full().child(self.line(c.border)).child(drawn)
        });
        col().key(key.to_owned()).w_full().role("table").label(name.to_owned()).child(titles).children(rows)
    }

    /// The question asked in place of a line, and its answers on the right.
    pub fn question(self, id: &str, said: &str, yes: Button, no: Button) -> El {
        let asked = self.body(said).shrink();
        let answers = row().gap(8.0).child(yes.build(self.theme)).child(no.build(self.theme));
        row().key(id.to_owned()).w_full().flex_wrap().gap(12.0).px(if self.narrow { 12.0 } else { 24.0 }).py(8.0).items_center().justify_end().child(asked).child(answers)
    }

    /// Words with one that opens a page.
    pub fn linked(self, before: &str, link: &str, after: &str, url: String) -> El {
        let c = &self.theme.colors;
        let place = before.len()..before.len() + link.len();
        let span = Span::new(place.start, place.end).color(c.accent).underline(c.accent);
        rich(format!("{before}{link}{after}"), vec![span]).font(sizes::SMALL.lh(18.0)).color(c.text_muted).wrap().link(rune::Link::new(place, url)).on_link(
            |_: &mut Atrium, url, tx: &mut Tx| {
                // refused by the system: the address is written there to be read
                let _ = tx.open_url(url);
            },
        )
    }

    /// A line that folds what is under it.
    pub fn fold<M>(self, key: &str, said: &str, open: bool, press: impl IntoPressHandler<M>, inside: impl FnOnce() -> El) -> El {
        let c = &self.theme.colors;
        let mark = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_XS).color(c.text_secondary);
        let line = row().key(key.to_owned()).gap(2.0).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).child(mark);
        let line = line.child(text(said.to_owned()).font(sizes::SMALL.lh(18.0)).color(c.text_secondary).wrap().shrink().a11y_hidden());
        let line = headless::Button::new(ring(line, self.theme)).label(said.to_owned()).on_press(press).build().expanded(open);
        col().w_full().items_start().gap(8.0).child(line).children(open.then(inside))
    }
}

/// The place of what comes and goes, so that what follows keeps its own.
pub fn slot(one: Option<El>) -> El {
    col().w_full().children(one)
}

/// A column of a table.
pub struct Column {
    name: &'static str,
    share: f32,
    width: f32,
    end: bool,
}

impl Column {
    pub const fn share(name: &'static str, share: f32) -> Self {
        Self { name, share, width: 0.0, end: false }
    }

    pub const fn wide(name: &'static str, width: f32) -> Self {
        Self { name, share: 0.0, width, end: false }
    }

    /// The buttons of the row, against its end.
    pub const fn actions(name: &'static str, width: f32) -> Self {
        Self { name, share: 0.0, width, end: true }
    }
}

/// `text-sm` as the page's lines are.
pub const BODY: TextStyle = sizes::BODY.lh(sizes::TEXT_SM * sizes::LEADING);

/// A value to copy whole. `block`: all of it is shown.
pub fn copyable(app: &Atrium, key: &str, words: &str, block: bool) -> El {
    shown::copyable(words, block, copy(app, key, words), &app.look.theme)
}

/// The same with its button under it, for an address longer than its line.
pub fn copyable_below(app: &Atrium, key: &str, words: &str) -> El {
    let c = &app.look.theme.colors;
    let value = text(words.to_owned()).font(sizes::SMALL.mono().lh(18.0)).color(c.text).wrap_anywhere().w_full().selectable(true);
    let ground = col().w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).border(1.0, c.border).fill(c.canvas).child(value);
    col().w_full().gap(8.0).items_start().child(ground).child(copy(app, key, words).build(&app.look.theme))
}

fn copy(app: &Atrium, key: &str, words: &str) -> Button {
    let other = Copied::default();
    let copied = app.links.open.copied.as_ref().filter(|(ours, _)| ours == key).map_or(&other, |(_, copied)| copied);
    let id = key.to_owned();
    shown::copy_button(key, words, copied, returns(move |app| kept(&mut app.links, &id)))
}

/// Lets a closure be known to give back what it is given.
fn returns<F: for<'a> Fn(&'a mut Atrium) -> &'a mut Copied + Clone>(kept: F) -> F {
    kept
}

/// The mark of the button that copies: one at a time says that it did.
fn kept<'a>(links: &'a mut Links, key: &str) -> &'a mut Copied {
    let copied = &mut links.open.copied;
    if copied.as_ref().is_none_or(|(ours, _)| ours != key) {
        *copied = None;
    }
    &mut copied.get_or_insert_with(|| (key.to_owned(), Copied::default())).1
}

/// The field of a name, kept to `MAX_NAME`.
pub fn name_field(key: &str, label: &str, edit: &TextEdit, of: impl for<'a> Fn(&'a mut Atrium) -> &'a mut TextEdit + Clone + 'static) -> Field {
    let cut = of.clone();
    Field::new(key, label, edit).on_edit(of).on_change(move |app: &mut Atrium, _: &mut Tx| {
        let edit = cut(app);
        if js::len(&edit.text) > MAX_NAME {
            let short = js::slice(&edit.text, 0, MAX_NAME);
            edit.replace_text(short);
        }
    })
}
