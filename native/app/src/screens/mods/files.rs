//! The files outside its folder a mod asks to read and change (`src/command/ModFiles.tsx`): the question in the place of
//! its page, which the mod never draws over, and the answer. Its settings list them (`windows/settings.rs`).

use rune::{Align, El, ScrollSpec, Tx, col, el, row, text};
use snowkite_core::protocol::{ClientMessage, Mod, ModFileAccess, ModFileAsked, ModFileState};
use snowkite_core::words::t;

use crate::Snowkite;
use crate::icons::tools::{Tile, mod_logo};
use crate::kit::{Button, Tone};
use crate::screens::mods::windows;
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};

/// How wide what is in the place of a page is.
const NARROW: f32 = 340.0;

/// Whether the question stands in the place of its page.
pub fn asks(app: &Snowkite, of: &Mod) -> bool {
    !of.draft && of.file_states.iter().any(|file| file.state == ModFileAccess::Ask) && can(&app.state.store, "allowModFiles", None)
}

/// The answer goes with each file as it is on screen: the server refuses it when one leads elsewhere by now.
pub fn answer(app: &mut Snowkite, id: &str, files: &[ModFileAsked], allow: bool, tx: &mut Tx) {
    let message = ClientMessage::AllowModFiles { id: id.to_owned(), files: files.to_vec(), allow };
    app.act(tx, |desk| desk.send(&message));
}

pub fn shown(file: &ModFileState) -> ModFileAsked {
    ModFileAsked { name: file.name.clone(), real: file.real.clone() }
}

/// A file by its real path, whole, and what is said of it.
pub fn line(real: &str, said: &[&str], theme: &Theme) -> El {
    let c = &theme.colors;
    let path = text(real.to_owned()).font(sizes::CODE).color(c.text).wrap_anywhere();
    let said = said.iter().filter(|said| !said.is_empty()).map(|said| text((*said).to_owned()).font(sizes::SMALL).color(c.text_muted).wrap());
    col().gap(2.0).min_w(0.0).child(path).children(said.collect::<Vec<_>>())
}

/// In the place of its page: may it read and change these files? Those never opened to a mod, or in a folder not there
/// yet, are shown too, and are no part of the answer.
pub fn choice(app: &Snowkite, of: &Mod) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.files);
    let c = &theme.colors;
    let asked: Vec<ModFileAsked> = of.file_states.iter().filter(|file| file.state == ModFileAccess::Ask).map(shown).collect();
    let count = asked.len() as f64;
    let listed = of.file_states.iter().filter(|file| matches!(file.state, ModFileAccess::Ask | ModFileAccess::Closed | ModFileAccess::Missing)).map(|file| {
        let label = of.files.iter().find(|each| each.name == file.name).map_or("", |each| each.label.as_str());
        let closed = match file.state {
            ModFileAccess::Closed => words.states.closed,
            ModFileAccess::Missing => words.states.missing,
            _ => "",
        };
        line(&file.real, &[label, closed], theme).key(format!("files-{}-{}", of.id, file.name))
    });
    let list = col().w_full().gap(sizes::SPACE_2).padding(10.0).radius(sizes::RADIUS_MD).fill(c.tint_1).role("list").children(listed.collect::<Vec<_>>());
    let title = text((words.title)(&of.name, count)).font(sizes::HEADING).color(c.text).wrap().align(Align::Center).role("heading").w_full();
    let said = text((words.text)(count)).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().align(Align::Center).w_full();
    let button = |end: &str, said: &'static str, allow: bool| {
        let (id, asked) = (of.id.clone(), asked.clone());
        let button = Button::new(format!("files-{}-{end}", of.id), said).on_press(move |app: &mut Snowkite, tx: &mut Tx| answer(app, &id, &asked, allow, tx));
        if allow { button.tone(Tone::Primary).build(theme) } else { button.build(theme) }
    };
    let ways = row().w_full().gap(sizes::SPACE_2).justify_center().child(button("later", words.not_now, false)).child(button("allow", words.allow, true));
    let logo = mod_logo(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), Tile::Normal, theme);
    let card = col().w_full().max_w(NARROW).gap(sizes::SPACE_2).items_center().child(logo).child(title).child(list).child(said).child(ways);
    let id = of.id.clone();
    let card = card.on_layout_tx(move |app: &mut Snowkite, [_, _, _, height], tx| {
        // with the room around it, and the lines of the window
        windows::asking(app, &id, f64::from(height + 2.0 * sizes::SPACE_4 + 2.0));
        tx.instant();
    });
    let ground = col().key(format!("files-{}", of.id)).w_full().grow(1.0).min_h(0.0).px(16.0).py(sizes::SPACE_4).items_center().scroll(ScrollSpec::default());
    // in the middle while there is room, whole from its top when there is not
    ground.child(el().grow(1.0)).child(card).child(el().grow(1.0))
}
