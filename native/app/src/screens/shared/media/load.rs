//! Files of the server, fetched with the window's own link: what draws them never holds its cookie.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rune::{Image, ImageCache, Tx};
use snowkite_core::net::files::Answer;
use snowkite_core::net::link::Link;

use crate::Snowkite;

/// How often an answer is looked for while one is awaited.
const LOOK: Duration = Duration::from_millis(30);
/// How many files of a kind are fetched at once, as a browser does: a server asked for more refuses some.
const AT_ONCE: usize = 6;
/// The pictures kept once they are out of sight, those drawn last.
const KEPT: usize = 100;
/// How long what was drawn is never dropped, however much there is of it.
const REST: Duration = Duration::from_secs(60);
/// What the decoded pictures may weigh in all: some twenty screenshots of a Retina screen. Past it, the oldest out of
/// sight go, rested or not.
const BUDGET: usize = 384 << 20;
/// How long what was drawn may still be on a screen, whatever it weighs.
const SHOWN: Duration = Duration::from_secs(2);

/// Files by address, less those out of sight when there are many.
///
/// Room is made between two frames and never while one is drawn: what a view is about to show would be dropped, asked
/// for again, and drop the next in turn, for as long as the view shows more than is kept.
pub(super) struct Shelved<T> {
    all: HashMap<String, (Instant, T)>,
    /// something came in since room was last made
    grown: bool,
}

impl<T> Default for Shelved<T> {
    fn default() -> Self {
        Self { all: HashMap::new(), grown: false }
    }
}

impl<T> Shelved<T> {
    /// The one at `path`, made the first time it is drawn.
    pub fn draw(&mut self, path: &str, make: impl FnOnce() -> T) -> &mut T {
        if !self.all.contains_key(path) {
            self.all.insert(path.to_owned(), (Instant::now(), make()));
            self.grown = true;
        }
        let (drawn, one) = self.all.get_mut(path).expect("just put there");
        *drawn = Instant::now();
        one
    }

    /// Drops those drawn longest ago past `most`, once they rested. `busy` ones stay.
    pub fn make_room(&mut self, most: usize, now: Instant, busy: impl Fn(&T) -> bool) {
        if !std::mem::take(&mut self.grown) || self.all.len() <= most {
            return;
        }
        let mut rested: Vec<(Instant, String)> =
            self.all.iter().filter(|(_, (drawn, one))| now.saturating_duration_since(*drawn) > REST && !busy(one)).map(|(path, (drawn, _))| (*drawn, path.clone())).collect();
        rested.sort_unstable();
        for (_, path) in rested.into_iter().take(self.all.len() - most) {
            self.all.remove(&path);
        }
    }

    /// Drops those drawn longest ago until the rest weighs `budget` at most, leaving what was just drawn.
    pub fn keep_within(&mut self, budget: usize, now: Instant, weight: impl Fn(&T) -> usize) {
        let mut over = self.all.values().map(|(_, one)| weight(one)).sum::<usize>().saturating_sub(budget);
        if over == 0 {
            return;
        }
        let mut out: Vec<(Instant, String, usize)> =
            self.all.iter().filter(|(_, (drawn, _))| now.saturating_duration_since(*drawn) > SHOWN).map(|(path, (drawn, one))| (*drawn, path.clone(), weight(one))).collect();
        out.sort_unstable();
        for (_, path, weighs) in out {
            if over == 0 {
                break;
            }
            over = over.saturating_sub(weighs);
            self.all.remove(&path);
        }
    }

    /// Asks for those whose turn has come.
    pub fn fetch(&mut self, link: Option<&Link>, tx: &mut Tx, of: impl Fn(&mut T) -> &mut Fetch) {
        let mut free = AT_ONCE.saturating_sub(self.all.values_mut().map(|(_, one)| usize::from(matches!(of(one), Fetch::Waiting(_)))).sum());
        for (_, one) in self.all.values_mut() {
            let fetch = of(one);
            let Fetch::Queued(path) = fetch else { continue };
            if free == 0 {
                tx.wake_after(LOOK);
                return;
            }
            free -= 1;
            *fetch = link.map_or(Fetch::Failed, |link| Fetch::Waiting(link.fetch(std::mem::take(path))));
        }
    }

    pub fn get(&self, path: &str) -> Option<&T> {
        self.all.get(path).map(|(_, one)| one)
    }

    pub fn get_mut(&mut self, path: &str) -> Option<&mut T> {
        self.all.get_mut(path).map(|(_, one)| one)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&String, &mut T)> {
        self.all.iter_mut().map(|(path, (_, one))| (path, one))
    }

    pub fn retain(&mut self, keep: impl Fn(&T) -> bool) {
        self.all.retain(|_, (_, one)| keep(one));
    }

    #[cfg(test)]
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.all.values().map(|(_, one)| one)
    }

    #[cfg(test)]
    pub fn paths(&self) -> Vec<&str> {
        let mut all: Vec<&str> = self.all.keys().map(String::as_str).collect();
        all.sort_unstable();
        all
    }
}

pub(in crate::screens) enum Fetch {
    /// waits for its turn, among many
    Queued(String),
    Waiting(Answer<Vec<u8>>),
    Here(Arc<[u8]>),
    Failed,
}

impl Fetch {
    /// Asks the server for `path`, one of the addresses of `snowkite_core::net::files`.
    pub fn start(app: &Snowkite, path: &str) -> Self {
        // the window looks for the answer from its `poll`
        if let Some(wake) = &app.waker {
            wake();
        }
        match &app.link {
            Some(link) => Self::Waiting(link.fetch(path.to_owned())),
            None => Self::Failed,
        }
    }

    /// The same, in its turn: see [`Shelved::fetch`].
    pub fn queue(app: &Snowkite, path: &str) -> Self {
        if let Some(wake) = &app.waker {
            wake();
        }
        if app.link.is_some() { Self::Queued(path.to_owned()) } else { Self::Failed }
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

    /// What came of it; nothing until then.
    pub fn bytes(&self) -> Arc<[u8]> {
        if let Self::Here(bytes) = self { bytes.clone() } else { Arc::from(&[][..]) }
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
}

impl Kept {
    /// What it takes in memory: the file, and its pixels once decoded.
    fn bytes(&self) -> usize {
        let file = if let Fetch::Here(file) = &self.fetch { file.len() } else { 0 };
        let size = self.image.as_ref().and_then(|picture| picture.image.size());
        file + size.map_or(0, |[width, height]| width as usize * height as usize * 4)
    }
}

/// The pictures of the conversations, by address.
#[derive(Default)]
pub(super) struct Pictures {
    images: Option<ImageCache>,
    kept: Shelved<Kept>,
}

/// What there is of a picture.
pub(super) enum Shown {
    Waiting,
    Here(Image, Arc<[u8]>),
    Failed,
}

impl Pictures {
    /// The picture at `path`, asked for the first time it is drawn.
    pub fn get(&mut self, app: &Snowkite, path: &str) -> Shown {
        let kept = self.kept.draw(path, || Kept { fetch: Fetch::queue(app, path), image: None });
        match &kept.fetch {
            Fetch::Queued(_) | Fetch::Waiting(_) => Shown::Waiting,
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

    pub fn poll(&mut self, link: Option<&Link>, tx: &mut Tx) -> bool {
        self.kept.make_room(KEPT, Instant::now(), |_| false);
        self.kept.fetch(link, tx, |kept| &mut kept.fetch);
        let came = self.kept.iter_mut().fold(false, |changed, (_, kept)| kept.fetch.poll(tx) | kept.image.as_mut().is_some_and(|image| image.poll(tx)) | changed);
        // only what comes in adds weight
        if came {
            self.kept.keep_within(BUDGET, Instant::now(), Kept::bytes);
        }
        came
    }

    pub fn forget_failures(&mut self) {
        self.kept.retain(|kept| !kept.fetch.failed());
    }

    /// How many are decoded.
    #[cfg(test)]
    pub fn here(&self) -> usize {
        self.kept.values().filter(|kept| kept.image.as_ref().is_some_and(|picture| picture.image.is_ready())).count()
    }

    #[cfg(test)]
    pub fn asked(&self) -> Vec<&str> {
        self.kept.paths()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use std::sync::Arc;

    use rune::ImageCache;

    use super::{Decoding, Fetch, Kept, REST, SHOWN, Shelved};

    fn shelved(paths: &[&str]) -> Shelved<u8> {
        let mut shelved = Shelved::default();
        for path in paths {
            shelved.draw(path, || 0);
        }
        shelved
    }

    #[test]
    fn what_was_just_drawn_stays_however_much_there_is() {
        let mut shelved = shelved(&["a", "b", "c", "d"]);
        shelved.make_room(2, Instant::now(), |_| false);
        assert_eq!(shelved.paths(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn what_rested_makes_room_the_oldest_first_and_never_what_is_busy() {
        let later = || Instant::now() + REST + Duration::from_secs(1);
        let mut all = shelved(&["a", "b", "c", "d"]);
        *all.get_mut("a").unwrap() = 1;
        all.make_room(2, later(), |&one| one == 1);
        assert_eq!(all.paths(), ["a", "d"]);
        // a view at rest keeps what it shows: only something new asks for room
        all.make_room(0, later(), |_| false);
        assert_eq!(all.paths(), ["a", "d"]);
    }

    #[test]
    fn past_the_budget_in_bytes_the_oldest_out_of_sight_go_however_few_there_are() {
        let mut all = shelved(&["a", "b", "c", "d"]);
        all.keep_within(250, Instant::now(), |_| 100);
        assert_eq!(all.paths(), ["a", "b", "c", "d"], "all on screen a moment ago");
        all.keep_within(250, Instant::now() + SHOWN + Duration::from_secs(1), |_| 100);
        assert_eq!(all.paths(), ["c", "d"]);
    }

    #[test]
    fn a_picture_weighs_what_it_takes_decoded() {
        let image = ImageCache::new(Arc::new(|| {})).rgba(300, 200, vec![0; 300 * 200 * 4]);
        let until = Instant::now() + Duration::from_secs(10);
        while !image.is_ready() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        let kept = Kept { fetch: Fetch::Here(vec![0; 10].into()), image: Some(Decoding::new(image)) };
        assert_eq!(kept.bytes(), 300 * 200 * 4 + 10);
        assert_eq!(Kept { fetch: Fetch::Failed, image: None }.bytes(), 0);
    }
}
