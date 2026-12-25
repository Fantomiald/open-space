//! The picture of a server of the user's own (`src/command/OwnToolLogo.tsx`).

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use atrium_core::protocol::Preferences;
use atrium_core::state::store::scope::can_set;
use rune::{Cursor, El, FileDialogOptions, Tx, row, text};
use rune_kit::headless;

use super::read::{Page, preferences};
use super::{keep, words};
use crate::Atrium;
use crate::icons::picture::logo_picture;
use crate::kit::ring;
use crate::theme::sizes;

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

    pub fn forget_trouble(&mut self) {
        self.unreadable = false;
    }
}

fn set(app: &mut Atrium, name: &str, picture: Option<String>, tx: &mut Tx) {
    let mut logos = preferences(app).tool_logos.clone().unwrap_or_default();
    match picture {
        Some(picture) => logos.insert(name.to_owned(), picture),
        None => logos.remove(name),
    };
    keep(app, Preferences { tool_logos: Some(logos), ..Preferences::default() }, tx);
}

fn choose(name: String, tx: &mut Tx) {
    // any file, as the system's own list of pictures differs: what is not one says so
    tx.open_file(FileDialogOptions::default(), move |app: &mut Atrium, chosen, tx| match chosen {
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
pub fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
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
        app.tools_page.logo.unreadable = picture.is_none();
        if picture.is_some() {
            set(app, &name, picture, tx);
        }
    }
    changed
}

pub fn own_logo(page: &Page, name: &str) -> Option<El> {
    if !can_set(page.app.state.store.scope(), "toolLogos") {
        return None;
    }
    let c = &page.theme.colors;
    let said = &words().panel.logo;
    let link = |key: &str, words: &str| {
        let body = row().key(key.to_owned()).radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).hover_group();
        ring(body.child(text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).group_color(c.text).a11y_hidden()), page.theme)
    };
    let own = name.to_owned();
    let change = headless::Button::new(link("logo-change", said.change)).label(said.change).on_press(move |_: &mut Atrium, tx: &mut Tx| choose(own.clone(), tx)).build();
    let chosen = page.preferences.tool_logos.as_ref().is_some_and(|logos| logos.contains_key(name));
    let own = name.to_owned();
    let reset =
        chosen.then(|| headless::Button::new(link("logo-reset", said.reset)).label(said.reset).on_press(move |app: &mut Atrium, tx: &mut Tx| set(app, &own, None, tx)).build());
    let trouble = page.app.tools_page.logo.unreadable.then(|| text(said.unreadable).font(sizes::SMALL).color(c.error).wrap().shrink().role("alert"));
    Some(row().key("panel-own-logo").w_full().gap(12.0).items_center().child(change).children(reset).children(trouble))
}
