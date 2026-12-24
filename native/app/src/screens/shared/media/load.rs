//! Files of the server, fetched with the window's own link: what draws them never holds its cookie.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use atrium_core::net::files::Answer;
use rune::{Image, ImageCache, Tx};

use crate::Atrium;

/// How often an answer is looked for while one is awaited.
const LOOK: Duration = Duration::from_millis(30);
/// The pictures kept, those drawn last: more than a conversation shows at once.
const KEPT: usize = 100;

pub(super) enum Fetch {
    Waiting(Answer<Vec<u8>>),
    Here(Arc<[u8]>),
    Failed,
}

impl Fetch {
    /// Asks the server for `path`, one of the addresses of `atrium_core::net::files`.
    pub fn start(app: &Atrium, path: &str) -> Self {
        // the window looks for the answer from its `poll`
        if let Some(wake) = &app.waker {
            wake();
        }
        match &app.link {
            Some(link) => Self::Waiting(link.fetch(path.to_owned())),
            None => Self::Failed,
        }
    }

    /// True when the answer has just come.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        let Self::Waiting(answer) = self else { return false };
        *self = match answer.try_recv() {
            Ok(None) => {
                tx.wake_after(LOOK);
                return false;
            }
            Ok(Some(Ok(bytes))) => Self::Here(bytes.into()),
            Ok(Some(Err(_))) | Err(_) => Self::Failed,
        };
        true
    }

    pub fn failed(&self) -> bool {
        matches!(self, Self::Failed)
    }
}

/// A picture being decoded, on a thread of its own.
pub(super) struct Decoding {
    pub image: Image,
    drawn: bool,
}

impl Decoding {
    pub fn new(image: Image) -> Self {
        Self { image, drawn: false }
    }

    /// True once, when it can be shown or never will: nothing else has the window drawn again.
    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        if self.drawn {
            return false;
        }
        self.drawn = self.image.is_ready() || self.image.error().is_some();
        if !self.drawn {
            tx.wake_after(LOOK);
        }
        self.drawn
    }
}

struct Kept {
    fetch: Fetch,
    image: Option<Decoding>,
    used: u64,
}

/// The pictures of the conversations, by address.
#[derive(Default)]
pub(super) struct Pictures {
    images: Option<ImageCache>,
    kept: HashMap<String, Kept>,
    used: u64,
}

/// What there is of a picture.
pub(super) enum Shown {
    Waiting,
    Here(Image, Arc<[u8]>),
    Failed,
}

impl Pictures {
    /// The picture at `path`, asked for the first time it is drawn.
    pub fn get(&mut self, app: &Atrium, path: &str) -> Shown {
        self.used += 1;
        if !self.kept.contains_key(path) {
            self.kept.insert(path.to_owned(), Kept { fetch: Fetch::start(app, path), image: None, used: self.used });
            // ponytail: looks at each to drop one, there are a hundred
            if self.kept.len() > KEPT
                && let Some(oldest) = self.kept.iter().min_by_key(|(_, kept)| kept.used).map(|(path, _)| path.clone())
            {
                self.kept.remove(&oldest);
            }
        }
        let Some(kept) = self.kept.get_mut(path) else { return Shown::Waiting };
        kept.used = self.used;
        match &kept.fetch {
            Fetch::Waiting(_) => Shown::Waiting,
            Fetch::Failed => Shown::Failed,
            Fetch::Here(bytes) => {
                let images = self.images.get_or_insert_with(|| ImageCache::new(app.waker.clone().unwrap_or_else(|| Arc::new(|| {}))));
                let image = kept.image.get_or_insert_with(|| Decoding::new(images.load(bytes.clone()))).image.clone();
                match image.error() {
                    Some(_) => Shown::Failed,
                    None if image.is_ready() && image.size().is_some() => Shown::Here(image, bytes.clone()),
                    None => Shown::Waiting,
                }
            }
        }
    }

    pub fn poll(&mut self, tx: &mut Tx) -> bool {
        self.kept.values_mut().fold(false, |changed, kept| kept.fetch.poll(tx) | kept.image.as_mut().is_some_and(|image| image.poll(tx)) | changed)
    }

    pub fn forget_failures(&mut self) {
        self.kept.retain(|_, kept| !kept.fetch.failed());
    }

    #[cfg(test)]
    pub fn asked(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.kept.keys().map(String::as_str).collect();
        all.sort_unstable();
        all
    }
}
