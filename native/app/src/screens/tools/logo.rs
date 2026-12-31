//! The picture of a server of the user's own (`src/command/OwnToolLogo.tsx`).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{Color, Cursor, El, FileDialogOptions, Shadow, Tx, row, text};
use rune_kit::headless;
use snowkite_core::protocol::Preferences;
use snowkite_core::state::store::scope::can_set;
use snowkite_core::state::tools::ShownTool;

use super::read::{self, Page, preferences};
use super::{keep, words};
use crate::icons::picture::logo_picture;
use crate::icons::tools::Tile;
use crate::kit::ring;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The picture on its way from the disk.
#[derive(Default)]
pub struct Reading {
    /// for which server, and its answer
    coming: Vec<(String, Receiver<Option<String>>)>,
    unreadable: bool,
}

impl Reading {
    /// What is still to come once the page is left.
    pub fn left(self) -> Self {
        Self { unreadable: false, ..self }
    }

    #[cfg(test)]
    pub fn reads(&self) -> bool {
        !self.coming.is_empty()
    }

    pub fn forget_trouble(&mut self) {
        self.unreadable = false;
    }
}

fn set(app: &mut Snowkite, name: &str, picture: Option<String>, tx: &mut Tx) {
    let mut logos = preferences(app).tool_logos.clone().unwrap_or_default();
    match picture {
        Some(picture) => logos.insert(name.to_owned(), picture),
        None => logos.remove(name),
    };
    keep(app, Preferences { tool_logos: Some(logos), ..Preferences::default() }, tx);
}

fn choose(name: String, tx: &mut Tx) {
    // any file, as the system's own list of pictures differs: what is not one says so
    tx.open_file(FileDialogOptions::default(), move |app: &mut Snowkite, chosen, tx| match chosen {
        Ok(Some(path)) => {
            let (tell, told) = channel();
            let waker = app.waker.clone();
            std::thread::spawn(move || {
                let _ = tell.send(std::fs::read(path).ok().and_then(logo_picture));
                if let Some(wake) = waker {
                    wake();
                }
            });
            app.tools_page.logo.coming.push((name.clone(), told));
        }
        Ok(None) => {}
        Err(error) => app.warn(&error.to_string(), tx),
    });
}

/// Keeps the pictures that are read.
pub fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut read = vec![];
    app.tools_page.logo.coming.retain(|(name, told)| match told.try_recv() {
        Err(TryRecvError::Empty) => true,
        answer => {
            read.push((name.clone(), answer.ok().flatten()));
            false
        }
    });
    let changed = !read.is_empty();
    for (name, picture) in read {
        // said in the panel it was chosen in, or nowhere
        if app.tools_page.opened.as_deref().is_some_and(|key| read::Page::new(app).shown(key).is_some_and(|one| one.server_name() == name)) {
            app.tools_page.logo.unreadable = picture.is_none();
        }
        if picture.is_some() {
            set(app, &name, picture, tx);
        }
    }
    changed
}

/// The logo of a server Snowkite does not know: a pencil over it changes it, a cross takes the chosen one away. With what
/// went wrong, to say under it.
pub fn own_logo(page: &Page, one: &ShownTool) -> (El, Option<El>) {
    let shown = page.logo(one, Tile::Large);
    if !can_set(page.app.state.store.scope(), "toolLogos") {
        return (shown, None);
    }
    let c = &page.theme.colors;
    let said = &words().panel.logo;
    let name = one.server_name().to_owned();
    let veil = row().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().radius(sizes::RADIUS_LG).fill(Color::BLACK.alpha(0.6));
    let veil = veil.child(icons::sized(icons::pencil(), sizes::ICON_LG).color(Color::WHITE)).a11y_hidden();
    let veil = veil.group_opacity(0.0, 1.0).group_focus_within("logo-change").group_motion(sizes::ease(0.14), sizes::ease(0.14));
    let change = row().key("logo-change").radius(sizes::RADIUS_LG).cursor(Cursor::Pointer).child(shown).child(veil);
    let own = name.clone();
    let change = headless::Button::new(ring(change, page.theme)).label(said.change).on_press(move |_: &mut Snowkite, tx: &mut Tx| choose(own.clone(), tx)).build();
    let reset = page.mark(one).is_some().then(|| {
        let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_4, inset: false };
        let cross = row().key("logo-reset").size(20.0, 20.0).center().radius(10.0).fill(c.panel_raised).box_shadow(edge).cursor(Cursor::Pointer).help(said.reset);
        let cross = cross.child(icons::sized(icons::close(), sizes::ICON_XS).color(c.text));
        let cross = cross.group_opacity(0.0, 1.0).group_focus_within("own-logo").group_motion(sizes::ease(0.14), sizes::ease(0.14));
        let cross = headless::Button::new(ring(cross, page.theme)).label(said.reset).on_press(move |app: &mut Snowkite, tx: &mut Tx| set(app, &name, None, tx)).build();
        row().pin(None, Some(-6.0), Some(-6.0), None).child(cross)
    });
    let trouble = page.app.tools_page.logo.unreadable.then(|| {
        let words = text(said.unreadable).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(c.permission).wrap().w_full();
        words.key("logo-trouble").role("alert")
    });
    (row().key("own-logo").shrink_by(0.0).hover_group_pointer().child(change).children(reset), trouble)
}
