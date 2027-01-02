//! Small pictures of the files that are no pictures: the first page of a PDF or of a document, a frame of a video, a
//! page as it opens. Made once, on this computer; where the system makes none, a file keeps its icon.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::task::Poll;
use std::time::{Duration, Instant};

use rune::{Image, ImageCache, PageImage, PdfPreview, Tx, Waker};
use snowkite_core::net::link::Link;

use super::Kind;
use super::load::{Decoding, Fetch, Shelved};
use super::reading::{MAX_DOCUMENT_BYTES, extension};
use super::shelf::{Holds, Shelf, What};
use crate::Snowkite;
use crate::desktop::preview::{Copy, DOCUMENTS, PageShot, thumbnail};

const LOOK: Duration = Duration::from_millis(60);
/// The longest side of the first page of a PDF, in pixels.
const PDF_SIDE: u32 = 1100;
const KEPT: usize = 60;
const BUDGET: usize = 96 << 20;

enum Made {
    Png(Vec<u8>),
    Pixels(PageImage),
}

enum Step {
    /// its file is on its way
    Fetching,
    Making(Receiver<Option<Made>>),
    /// pages are drawn one at a time
    Queued,
    Here(Decoding),
    Nothing,
}

struct Thumb {
    kind: Kind,
    ending: String,
    fetch: Fetch,
    step: Step,
}

impl Thumb {
    fn bytes(&self) -> usize {
        let Step::Here(picture) = &self.step else { return 0 };
        picture.image.size().map_or(0, |[width, height]| width as usize * height as usize * 4)
    }
}

#[derive(Default)]
pub(super) struct Thumbs {
    images: Option<ImageCache>,
    kept: Shelved<Thumb>,
    /// the page being drawn, by its address
    page: Option<(String, PageShot, Shelf)>,
}

/// The small picture of the file at `path`, once it is made; asked for the first time it is drawn.
pub fn thumb(app: &Snowkite, path: &str, name: &str, kind: Kind, size: u64) -> Option<Image> {
    let made = matches!(kind, Kind::Pdf | Kind::Video | Kind::Document | Kind::Page);
    if !DOCUMENTS || !made || size > MAX_DOCUMENT_BYTES {
        return None;
    }
    let mut thumbs = app.media.thumbs.borrow_mut();
    let thumb = thumbs.kept.draw(path, || {
        let bundle = path.starts_with("/pages/");
        // its files come as it asks for them
        let fetch = if bundle { Fetch::Here(Arc::from(&[][..])) } else { Fetch::queue(app, path) };
        if let Some(wake) = app.waker.as_ref().filter(|_| bundle) {
            wake();
        }
        Thumb { kind, ending: extension(name), fetch, step: Step::Fetching }
    });
    match &thumb.step {
        Step::Here(picture) if picture.image.is_ready() && picture.image.size().is_some() => Some(picture.image.clone()),
        _ => None,
    }
}

fn make(kind: Kind, ending: &str, bytes: Arc<[u8]>, waker: Option<Waker>) -> Receiver<Option<Made>> {
    let (done, making) = channel();
    let ending = ending.to_owned();
    std::thread::spawn(move || {
        let made = match kind {
            Kind::Pdf => PdfPreview::open(bytes).and_then(|pdf| pdf.rasterize(0, PDF_SIDE)).ok().map(Made::Pixels),
            _ => Copy::new(&bytes, &format!("file.{ending}")).ok().and_then(|copy| thumbnail(&copy.file)).map(Made::Png),
        };
        // the window may be closed since
        let _ = done.send(made);
        if let Some(wake) = waker {
            wake();
        }
    });
    making
}

impl Thumbs {
    /// True when one came.
    pub fn poll(&mut self, link: Option<&Link>, waker: Option<Waker>, tx: &mut Tx) -> bool {
        let now = Instant::now();
        let busy = self.page.as_ref().map(|(path, ..)| path.clone());
        self.kept.make_room(KEPT, now, |thumb| matches!(thumb.step, Step::Making(_) | Step::Queued));
        self.kept.fetch(link, tx, |thumb| &mut thumb.fetch);
        let images = self.images.take().unwrap_or_else(|| ImageCache::new(waker.clone().unwrap_or_else(|| Arc::new(|| {}))));
        let (mut came, mut waits, mut next) = (false, false, None);
        for (path, thumb) in self.kept.iter_mut() {
            thumb.fetch.poll(tx);
            match &mut thumb.step {
                Step::Fetching => {
                    thumb.step = match &thumb.fetch {
                        Fetch::Failed => Step::Nothing,
                        Fetch::Here(_) if thumb.kind == Kind::Page => Step::Queued,
                        Fetch::Here(bytes) => {
                            let making = make(thumb.kind, &thumb.ending, bytes.clone(), waker.clone());
                            // the file is no longer of use, and may be large
                            thumb.fetch = Fetch::Here(Arc::from(&[][..]));
                            Step::Making(making)
                        }
                        Fetch::Queued(_) | Fetch::Waiting(_) => continue,
                    };
                    waits = true;
                }
                Step::Making(making) => match making.try_recv() {
                    Err(TryRecvError::Empty) => waits = true,
                    made => thumb.step = made.ok().flatten().map_or(Step::Nothing, |made| decode(&images, made)),
                },
                Step::Queued if busy.is_none() && next.is_none() => next = Some((path.clone(), thumb.fetch.bytes())),
                Step::Queued | Step::Nothing => {}
                Step::Here(picture) => came |= picture.poll(tx),
            }
        }
        if let Some((path, bytes)) = next {
            self.draw_page(path, bytes, link);
            waits = true;
        }
        if let Some((path, shot, _)) = &mut self.page {
            waits = true;
            if let Poll::Ready(png) = shot.poll() {
                if let Some(thumb) = self.kept.get_mut(path) {
                    thumb.step = png.map_or(Step::Nothing, |png| decode(&images, Made::Png(png)));
                    thumb.fetch = Fetch::Here(Arc::from(&[][..]));
                }
                self.page = None;
            }
        }
        self.images = Some(images);
        if waits {
            tx.wake_after(LOOK);
        }
        if came {
            self.kept.keep_within(BUDGET, now, Thumb::bytes);
        }
        came
    }

    fn draw_page(&mut self, path: String, bytes: Arc<[u8]>, link: Option<&Link>) {
        let holds = match link {
            Some(link) if path.starts_with("/pages/") => Some(Holds::Bundle(link.clone(), path.clone())),
            _ if path.starts_with("/pages/") => None,
            _ => Some(Holds::File(What::Page, bytes)),
        };
        let shelf = holds.and_then(|holds| Shelf::open(holds).ok());
        match shelf.and_then(|shelf| Some((PageShot::start(&shelf.url())?, shelf))) {
            Some((shot, shelf)) => self.page = Some((path, shot, shelf)),
            None => {
                if let Some(thumb) = self.kept.get_mut(&path) {
                    thumb.step = Step::Nothing;
                }
            }
        }
    }

    pub fn forget_failures(&mut self) {
        self.kept.retain(|thumb| !thumb.fetch.failed());
    }
}

fn decode(images: &ImageCache, made: Made) -> Step {
    Step::Here(Decoding::new(match made {
        Made::Png(png) => images.load(Arc::<[u8]>::from(png)),
        Made::Pixels(page) => images.rgba(page.width, page.height, page.rgba),
    }))
}
