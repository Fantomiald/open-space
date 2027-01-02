//! Markdown, pictures, sounds and the file viewer.
//!
//! What a conversation draws of the words and files it holds: [`Prose`], [`gallery`], [`sent_pictures`],
//! [`user_pictures`], [`picture`], [`audio_player`], and [`open`], which shows one of them large over the window ([`open_among`]: with others).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use rune::{Cx, El, KeyEvent, Tx};
use rune_kit::CopyButtonState;

use crate::{Place, Snowkite};

mod audio;
mod load;
mod pictures;
mod prose;
mod reading;
mod shelf;
mod thumbs;
mod viewer;
mod web;

// for Snowkite's copy of a published page (`screens::pages`)
pub(in crate::screens) use load::Fetch;
pub(in crate::screens) use shelf::{Holds, Shelf, What};
pub(in crate::screens) use web::Web;

pub use audio::audio_player;
pub use pictures::{gallery, picture, pixels, sent_pictures, size_of, user_picture, user_picture_lost, user_pictures};
pub use prose::{Mark, Prose, copied, has_table, texts};
pub use reading::{extension, reading};
pub use thumbs::thumb;
pub use viewer::{Kind, Original, Source, Viewed, open, open_among};

/// A shell block to paste into the terminal of its session, and to run there too when `run`.
#[derive(Debug, Clone, PartialEq)]
pub struct Paste {
    pub session: String,
    pub text: String,
    pub run: bool,
}

#[derive(Default)]
pub struct Media {
    /// the sections opened, by the key of their message, their place and their title
    sections: HashSet<String>,
    /// the code just copied, by the key of its button
    copies: HashMap<String, CopyButtonState>,
    /// how wide the texts with a table are, by the key of their block: Rune wraps a table in a width it is told
    widths: HashMap<String, f32>,
    pictures: RefCell<load::Pictures>,
    sounds: RefCell<audio::Sounds>,
    thumbs: RefCell<thumbs::Thumbs>,
    viewer: Option<viewer::Viewer>,
    /// the server was there at the last frame
    connected: bool,
    /// what the terminal panel takes in its `poll` (`Option::take`): it is never kept for later by it
    pub paste: Option<Paste>,
}

impl Media {
    pub fn is_viewing(&self) -> bool {
        self.viewer.is_some()
    }
}

impl Place for Media {
    fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
        viewer::overlay(app, cx)
    }

    fn key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
        viewer::key(app, event, tx)
    }

    fn poll(app: &mut Snowkite, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        app.media.copies.retain(|_, copied| {
            changed |= copied.poll(now);
            copied.is_copied()
        });
        // what failed while the server was away is asked again once it is back
        if std::mem::replace(&mut app.media.connected, app.connected) != app.connected && app.connected {
            app.media.pictures.get_mut().forget_failures();
            app.media.sounds.get_mut().forget_failures();
            app.media.thumbs.get_mut().forget_failures();
            changed = true;
        }
        changed |= app.media.pictures.get_mut().poll(app.link.as_ref(), tx);
        changed |= app.media.sounds.get_mut().poll(app.link.as_ref(), tx);
        changed |= app.media.thumbs.get_mut().poll(app.link.as_ref(), app.waker.clone(), tx);
        changed | viewer::poll(app, tx)
    }
}

fn locale() -> snowkite_core::help::format::Locale {
    use snowkite_core::help::format::Locale;
    if snowkite_core::words::locale() == "fr" { Locale::Fr } else { Locale::En }
}

#[cfg(test)]
pub(in crate::screens) mod testing;
