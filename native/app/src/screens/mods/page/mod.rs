//! The page of the mods (`src/command/ModsTab.tsx`, `MakingMod.tsx`, `DescribeField.tsx`): describe one, those being made,
//! yours, those ready to install; the settings of one beside it, with the choice of its icon (`ModIconPicker.tsx`).

mod describe;
pub mod list;
mod making;
mod picker;
pub mod picture;

#[cfg(test)]
mod tests;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx, col, el};
use snowkite_core::protocol::{ClientMessage, Mod};
use snowkite_core::rules::js;
use snowkite_core::state::desk::{AddonsPage, ModKind, View};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::making::{Made, making_of};
use snowkite_core::state::{Change, desk};
use snowkite_core::words::t;

pub use self::describe::{Asked, Describe, DescribeWords, describe, follow};
pub use self::making::steps;
pub use self::picker::{Picker, picker};
use crate::kit::{Button, Create, Field, Tone, frames, over};
use crate::screens::mods::windows;
use crate::screens::shared::marks::can;
use crate::screens::shared::place::{self, Example, Said};
use crate::{MAIN, Place, Snowkite, icons, keys};

/// `MAX_MOD_REQUEST`, shared/mods.ts.
pub const MAX_REQUEST: usize = 2000;
/// How often how long a mod has been in the making is written again.
const TICK: Duration = Duration::from_secs(1);

/// A mod being made, and how far it is.
type Making<'a> = (&'a Mod, Made<'a>);

#[derive(Default)]
pub struct ModsPage {
    request: TextEdit,
    query: TextEdit,
    /// what is asked for at length, in the panel of a new one
    wanted: Option<TextEdit>,
    /// the list of the orders is open
    sorting: bool,
    /// the mod the pointer is on, and the one that has the keyboard: their controls show
    pointed: Option<String>,
    focused: Option<String>,
    /// the tools were asked for, to name the account of each mod
    asked: bool,
    /// the second last drawn
    drawn: u64,
}

/// The time, in milliseconds since 1970.
fn clock() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |since| since.as_millis() as f64)
}

/// Whether the page is what the main window shows.
fn shows(app: &Snowkite) -> bool {
    let ui = app.state.desk.ui();
    ui.addons == Some(AddonsPage::Mods) && !ui.settings_open && ui.mod_page.is_none() && ui.view == View::Focus
}

/// The mods being made, the last one asked for first.
fn being_made(app: &Snowkite, now: f64) -> Vec<Making<'_>> {
    let mut being: Vec<Making> = app.state.mods().iter().filter_map(|of| Some((of, making_of(of, app.state.sessions(), now)?))).collect();
    being.sort_by(|(a, _), (b, _)| b.added_at.total_cmp(&a.added_at));
    being
}

fn request(app: &mut Snowkite, tx: &mut Tx) {
    let words = js::trim(&app.mods_page.request.text).to_owned();
    // not sent, the reason is said and the words stay
    if !words.is_empty() && app.act(tx, |desk| desk.describe_mod(&words, ModKind::Window)) {
        app.mods_page.request = TextEdit::default();
    }
}

/// Closes what is over the page.
fn close(app: &mut Snowkite, tx: &mut Tx) {
    app.mods_page.wanted = None;
    app.act(tx, |desk| desk.open_mod_settings(None));
}

fn ask_wanted(app: &mut Snowkite, tx: &mut Tx) {
    let words = app.mods_page.wanted.as_ref().map(|wanted| js::trim(&wanted.text).to_owned()).unwrap_or_default();
    // not sent, the reason is said and the words stay
    if !words.is_empty() && app.act(tx, |desk| desk.describe_mod(&words, ModKind::Window)) {
        close(app, tx);
    }
}

/// Where a mod is asked for at length; the field of the page does for a line.
fn new(app: &Snowkite, wanted: &TextEdit) -> El {
    let (theme, words) = (&app.look.theme, &t().addons.mods);
    let cancel = Button::new("mod-new-cancel", words.cancel).tone(Tone::Quiet).on_press(close).build(theme);
    let send = Button::new("mod-new-send", words.describe.send).tone(Tone::Primary).disabled(js::trim(&wanted.text).is_empty()).on_press(ask_wanted).build(theme);
    let field = Field::new("mod-wanted", words.wanted, wanted).placeholder(words.wanted_example).rows(6, 14);
    let field = field.on_edit(|app: &mut Snowkite| app.mods_page.wanted.get_or_insert_default());
    let field = field.on_change(|app: &mut Snowkite, _| windows::cut(app.mods_page.wanted.get_or_insert_default(), MAX_REQUEST)).build(theme);
    let whole = col().w_full().h_full().min_h(0.0).role("form").label(words.create).child(place::panel_head("mod-new", close, [cancel, send], theme));
    whole.child(place::panel_title(None, words.create, words.create_note, theme)).child(place::panel_body("mod-new", [place::panel_part(words.wanted, None, field, theme)]))
}

/// The card of a mod: its controls come with the pointer.
fn looks_elsewhere(card: El, id: &str) -> El {
    let id = id.to_owned();
    card.on_hover_change(move |app: &mut Snowkite, over, _: &mut Tx| {
        let page = &mut app.mods_page;
        if over {
            page.pointed = Some(id.clone());
            return;
        }
        if page.pointed.as_ref() == Some(&id) {
            page.pointed = None;
        }
    })
}

/// Escape closes the settings beside the page, unless something over it or in it has one of its own.
fn escapes(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let set =
        event.key == Key::Escape && tx.window_key().is_none_or(|key| key == MAIN) && shows(app) && (app.state.desk.ui().mod_settings.is_some() || app.mods_page.wanted.is_some());
    let closes = set && !app.mods_page.sorting && !windows::takes_escape(app) && !app.menus.is_open() && !keys::dialog(app);
    if closes {
        close(app, tx);
    }
    closes
}

impl Place for ModsPage {
    /// The whole page, in the place of the sessions (`AddonsPage::Mods`).
    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let (theme, words, now) = (&app.look.theme, &t().addons.mods, clock());
        let set = app.state.desk.ui().mod_settings.as_deref().filter(|id| app.state.mods().iter().any(|each| each.id == *id));
        // before the field typed in, which would only let the keyboard go
        let panel = set.map(|id| el().w_full().h_full().on_key_preview(escapes).child(windows::settings(app, id, cx)));
        let panel = panel.or_else(|| app.mods_page.wanted.as_ref().map(|wanted| el().w_full().h_full().on_key_preview(escapes).child(new(app, wanted))));
        let room = place::room("addons", cx);
        let creates = can(&app.state.store, "createMod", None);

        let mut content = col().key("mods-page").w_full();
        if creates {
            let said = &words.describe;
            let field = describe::Describe {
                key: "mod-describe",
                words: DescribeWords { title: said.title, label: Some(said.label), send: said.send, busy: said.busy, follow: said.follow, asking: said.asking, see: said.see },
                writer: None,
                value: &app.mods_page.request,
                edit: |app| &mut app.mods_page.request,
                send: request,
                named: false,
                most: MAX_REQUEST,
                idea: None,
            };
            let ideas: Vec<Example> = words.examples.iter().map(|each| Example { logo: Some(each.logo), words: each.words }).collect();
            content = content.child(field.build(app).mt(22.0)).child(place::examples("mod-describe", &ideas, |app| &mut app.mods_page.request, theme));
        }
        let mut layer = vec![];
        content = content.children(list::yours(app, &being_made(app, now), room, now, &mut layer, cx)).children(list::ready(app, room));
        let looked_for = js::trim(&app.mods_page.query.text);
        let found = list::offers(app).len() + app.state.mods().iter().filter(|of| list::is_wanted(app, of)).count();
        if !looked_for.is_empty() && found == 0 {
            let said = creates.then_some(words.none_found_text);
            content = content.child(col().w_full().py(48.0).items_center().child(frames::empty(icons::mods(), &(words.none_found)(looked_for), said, theme)));
        }
        let make = |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.open_mod_settings(None));
            app.mods_page.wanted = Some(TextEdit::default());
            tx.focus_when_shown("mod-wanted", false);
        };
        let action = creates.then(|| Create::new("mods-new", words.create).on_press(make, theme));
        let said = Said { key: "addons", title: t().addons.mods_title, note: if creates { words.intro } else { words.from_computer }, action };
        over(place::page(app, said, panel, close, content, cx), layer)
    }

    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        if matches!(change, Change::Desk(desk::Change::Pages)) && app.state.desk.ui().addons != Some(AddonsPage::Mods) {
            app.mods_page = Self::default();
            return;
        }
        let live = app.state.store.connection() == Connection::Live;
        let wanted = live && shows(app) && app.state.mods().iter().any(|each| each.uses.is_some());
        if std::mem::replace(&mut app.mods_page.asked, wanted) != wanted && wanted && can(&app.state.store, "tools", None) {
            app.act(tx, |desk| desk.send(&ClientMessage::Tools { again: false, list: true }));
        }
    }

    fn poll(app: &mut Snowkite, _: f64, tx: &mut Tx) -> bool {
        let now = clock();
        if tx.window_key().is_some_and(|key| key != MAIN) || !shows(app) || being_made(app, now).is_empty() {
            return false;
        }
        tx.wake_after(TICK);
        let second = (now / 1000.0) as u64;
        std::mem::replace(&mut app.mods_page.drawn, second) != second
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        escapes(app, event, tx)
    }
}
