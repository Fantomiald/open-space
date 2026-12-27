//! Snowkite's own copy of a page, in the system's web view: no cookie, no sign-in, nothing kept.

use rune::{El, NativeView, Tx, el};

use crate::Snowkite;
use crate::desktop::webview::{Heard, why_not};
use crate::screens::shared::media::{Fetch, Holds, Shelf, Web, What};

use super::Seat;

pub(super) struct Copy {
    path: String,
    fetch: Fetch,
    // before the slot, which holds it
    web: Option<Web>,
    shelf: Option<Shelf>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
    /// it cannot be shown
    pub failed: bool,
}

impl Copy {
    pub fn new(app: &Snowkite, path: &str) -> Self {
        // the files of a page kept with them come as the web view asks
        let fetch = match (&app.link, path.starts_with("/pages/")) {
            (Some(_), true) => Fetch::Here([][..].into()),
            _ => Fetch::start(app, path),
        };
        Self { path: path.to_owned(), fetch, web: None, shelf: None, slot: NativeView::new(), size: (1, 1), awaited: false, failed: why_not().is_some() }
    }

    pub fn of(&self, path: &str) -> bool {
        self.path == path
    }

    fn open(&mut self, app: &Snowkite) -> Result<(), String> {
        let Fetch::Here(bytes) = &self.fetch else { return Ok(()) };
        let holds = match &app.link {
            Some(link) if self.path.starts_with("/pages/") => Holds::Bundle(link.clone(), self.path.clone()),
            _ => Holds::File(What::Page, bytes.clone()),
        };
        let shelf = Shelf::open(holds).map_err(|error| error.to_string())?;
        self.web = Some(Web::open(&self.slot, &shelf.url(), self.size, app.waker.clone()).map_err(|error| error.to_string())?);
        self.shelf = Some(shelf);
        Ok(())
    }

    /// True when what is shown changed.
    pub fn poll(&mut self, app: &Snowkite, at: &Seat, tx: &mut Tx) -> bool {
        if self.failed {
            return false;
        }
        let mut changed = self.fetch.poll(tx);
        self.failed = self.fetch.failed();
        if self.web.is_none() && matches!(self.fetch, Fetch::Here(_)) {
            if self.slot.in_window() {
                self.failed = self.open(app).is_err();
                changed = true;
            } else if !std::mem::replace(&mut self.awaited, true) {
                // its holder is in the window once a frame was drawn, which wakes nobody
                let at = at.clone();
                tx.after_presented(move |app: &mut Snowkite, _, _| {
                    if let Some(copy) = app.pages.copy(&at) {
                        copy.awaited = false;
                        if copy.slot.in_window()
                            && let Some(wake) = &app.waker
                        {
                            wake();
                        }
                    }
                });
            }
        }
        while let Some(heard) = self.web.as_ref().and_then(Web::heard) {
            match heard {
                // a page that asks for a bad address is not worth a word
                Heard::Left(url) => drop(tx.open_url(&url)),
                Heard::Stopped => {
                    (self.web, self.failed) = (None, true);
                    changed = true;
                }
                Heard::Said(_) | Heard::Loaded => {}
            }
        }
        changed | self.failed
    }

    pub fn view(&self, key: String, title: &str, at: &Seat) -> El {
        let at = at.clone();
        el().key(key).role("document").label(title.to_owned()).absolute(0.0, 0.0).w_full().h_full().native_view(&self.slot).on_layout_tx(
            move |app: &mut Snowkite, [_, _, width, height], tx| {
                let pixels = |points: f32| ((points * tx.scale()).round() as u32).max(1);
                if let Some(copy) = app.pages.copy(&at) {
                    copy.size = (pixels(width), pixels(height));
                    if let Some(web) = &copy.web {
                        web.resize(copy.size);
                    }
                }
            },
        )
    }
}
