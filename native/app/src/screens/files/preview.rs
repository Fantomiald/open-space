//! A picture, a sound, a PDF or a video of the folder, shown in place of its text.

use std::sync::Arc;
use std::time::Duration;

use rune::{El, Image, ImageCache, ImageMenu, MediaStream, NativeView, Player, PlayerState, Shadow, SurfaceFit, Tx, Waker, canvas_with, col, el, row, text};
use snowkite_core::net::files::{Answer, preview as address};
use snowkite_core::net::link::Link;
use snowkite_core::state::workspace::files::{OpenFile, Preview as Kind};
use snowkite_core::words::t;

use super::file::{tile, weigh};
use super::tree::kind_icon;
use crate::desktop::webview::{Heard, why_not};
use crate::kit::{Slider, digits, icon_button};
use crate::screens::shared::media::{Holds, Shelf, Web, What, audio_player};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How often an answer is looked for while one is awaited.
const LOOK: Duration = Duration::from_millis(30);

enum Got {
    Waiting(Answer<Vec<u8>>),
    Picture(Image, Arc<[u8]>),
    /// and what was last drawn of it
    Video(Player, Option<(PlayerState, u64)>),
    Pdf(Pdf),
    /// drawn by another, or not to be had
    Nothing,
    Failed,
}

/// A PDF, drawn by the system's web view as a browser would: from an address that serves it alone.
struct Pdf {
    bytes: Arc<[u8]>,
    // before the slot, which holds it
    web: Option<Web>,
    shelf: Option<Shelf>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
}

impl Pdf {
    /// Opens the web view once its holder is in the window; an error when it cannot be, or no longer is.
    fn poll(&mut self, id: &str, waker: Option<Waker>, tx: &mut Tx) -> Result<bool, ()> {
        if why_not().is_some() {
            return Err(());
        }
        while let Some(heard) = self.web.as_ref().and_then(Web::heard) {
            match heard {
                Heard::Left(url) => drop(tx.open_url(&url)),
                Heard::Stopped => return Err(()),
                Heard::Said(_) | Heard::Loaded => {}
            }
        }
        if self.web.is_some() {
            return Ok(false);
        }
        if self.slot.in_window() {
            let shelf = Shelf::open(Holds::File(What::Pdf, self.bytes.clone())).map_err(drop)?;
            self.web = Some(Web::open(&self.slot, &shelf.url(), self.size, waker).map_err(drop)?);
            self.shelf = Some(shelf);
            return Ok(true);
        }
        if !std::mem::replace(&mut self.awaited, true) {
            // it is there once a frame was drawn, which wakes nobody
            let id = id.to_owned();
            tx.after_presented(move |app: &mut Snowkite, _, _| {
                if let Some(pdf) = pdf(app, &id) {
                    pdf.awaited = false;
                    if pdf.slot.in_window()
                        && let Some(wake) = &app.waker
                    {
                        wake();
                    }
                }
            });
        }
        Ok(false)
    }
}

fn pdf<'a>(app: &'a mut Snowkite, id: &str) -> Option<&'a mut Pdf> {
    match &mut super::view(app, id).preview.as_mut()?.got {
        Got::Pdf(pdf) => Some(pdf),
        _ => None,
    }
}

pub(super) struct Preview {
    /// where the server gives it
    address: String,
    path: String,
    loaded: u64,
    kind: Kind,
    got: Got,
    waker: Option<Waker>,
    /// a picture still being decoded
    decoding: bool,
}

impl Preview {
    pub fn new(session: &str, path: &str, loaded: u64, kind: Kind, link: Option<&Link>, waker: Option<Waker>) -> Self {
        let address = address(session, path, loaded);
        let got = match (kind, link) {
            // the player fetches it
            (Kind::Audio, _) => Got::Nothing,
            (_, Some(link)) => Got::Waiting(link.fetch(address.clone())),
            (_, None) => Got::Failed,
        };
        Self { address, path: path.to_owned(), loaded, kind, got, waker, decoding: false }
    }

    pub fn is_of(&self, path: &str, loaded: u64) -> bool {
        self.path == path && self.loaded == loaded
    }

    /// True when what is shown changed.
    pub fn poll(&mut self, id: &str, tx: &mut Tx) -> bool {
        match &mut self.got {
            Got::Waiting(answer) => {
                self.got = match answer.try_recv() {
                    Ok(None) => {
                        tx.wake_after(LOOK);
                        return false;
                    }
                    Ok(Some(Ok(bytes))) => {
                        let bytes: Arc<[u8]> = bytes.into();
                        if self.kind == Kind::Video {
                            let (mime, end) = video_type(&self.path);
                            self.got = Got::Video(Player::new(MediaStream::from_bytes(bytes, mime, end).into()), None);
                            tx.wake_after(LOOK);
                            return true;
                        }
                        if self.kind == Kind::Pdf {
                            self.got = Got::Pdf(Pdf { bytes, web: None, shelf: None, slot: NativeView::new(), size: (1, 1), awaited: false });
                            return true;
                        }
                        self.decoding = true;
                        tx.wake_after(LOOK);
                        let images = ImageCache::new(self.waker.clone().unwrap_or_else(|| Arc::new(|| {})));
                        Got::Picture(images.load(bytes.clone()), bytes)
                    }
                    Ok(Some(Err(_))) | Err(_) => Got::Failed,
                };
                true
            }
            Got::Picture(image, _) if self.decoding => {
                self.decoding = !image.is_ready() && image.error().is_none();
                if self.decoding {
                    tx.wake_after(LOOK);
                } else if image.error().is_some() {
                    self.got = Got::Failed;
                }
                !self.decoding
            }
            Got::Pdf(pdf) => match pdf.poll(id, self.waker.clone(), tx) {
                Ok(changed) => changed,
                Err(()) => {
                    self.got = Got::Failed;
                    true
                }
            },
            Got::Video(player, drawn) => {
                let state = player.state();
                if matches!(state, PlayerState::Loading | PlayerState::Playing) {
                    tx.wake_after(Duration::from_millis(100));
                }
                let now = Some((state, (player.time() * 10.0) as u64));
                std::mem::replace(drawn, now.clone()) != now
            }
            _ => false,
        }
    }

    pub fn view(&self, app: &Snowkite, id: &str, file: &OpenFile) -> El {
        let theme = &app.look.theme;
        let c = &theme.colors;
        let name = self.path.rsplit('/').next().unwrap_or_default();
        let stage = col().w_full().grow(1.0).min_h(0.0).items_center().justify_center().gap(sizes::SPACE_3).padding(sizes::SPACE_4);
        let shadow = Shadow { x: 0.0, y: 6.0, blur: 24.0, spread: 0.0, color: c.shade_2, inset: false };
        let mut shape = None;
        let stage = match &self.got {
            Got::Picture(image, bytes) if image.is_ready() => {
                let [width, height] = image.size().unwrap_or([1, 1]);
                shape = Some((width, height));
                let menu = ImageMenu::new(image).save_bytes(bytes.clone()).file_name(name.to_owned());
                let picture = el().role("img").label(name.to_owned()).w_full().h_full().max_w(width as f32).max_h(height as f32);
                let picture = picture.pixels_fit(image.pixels(), SurfaceFit::Fit).image_menu(menu);
                let squares = c.tint_2;
                // the squares under what is see-through
                let ground = canvas_with(move |[width, height], _| {
                    let mut shape = rune::Shape::new();
                    for line in 0..(height / 8.0).ceil() as usize {
                        for at in (line % 2..(width / 8.0).ceil() as usize).step_by(2) {
                            shape = shape.rect([at as f32 * 8.0, line as f32 * 8.0, 8.0, 8.0], squares);
                        }
                    }
                    shape
                });
                el().w_full().grow(1.0).min_h(0.0).clip_rounded(0.0).child(ground.absolute(0.0, 0.0).w_full().h_full().a11y_hidden().inert()).child(stage.h_full().child(picture))
            }
            Got::Video(player, _) if !matches!(player.state(), PlayerState::Failed(_)) => {
                let (width, height) = player.natural_size().unwrap_or((16, 9));
                shape = player.natural_size();
                let video = el()
                    .role("img")
                    .label(name.to_owned())
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .max_w(width as f32)
                    .max_h(height as f32)
                    .video(player, SurfaceFit::Fit)
                    .box_shadow(shadow);
                stage.child(video).child(self.controls(player, id, theme))
            }
            Got::Pdf(pdf) => {
                let of = id.to_owned();
                // as the page: the document takes it all, with no line of facts
                return el().key("files-pdf").role("document").label(name.to_owned()).w_full().grow(1.0).min_h(0.0).fill(c.work).native_view(&pdf.slot).on_layout_tx(
                    move |app: &mut Snowkite, [_, _, width, height]: [f32; 4], tx: &mut Tx| {
                        let pixels = |points: f32| ((points * tx.scale()).round() as u32).max(1);
                        if let Some(pdf) = self::pdf(app, &of) {
                            pdf.size = (pixels(width), pixels(height));
                            if let Some(web) = &pdf.web {
                                web.resize(pdf.size);
                            }
                        }
                    },
                );
            }
            Got::Nothing if self.kind == Kind::Audio => {
                let player = audio_player(app, &format!("files-{id}-sound"), &self.address, &self.address, name, file.disk.size.unwrap_or_default());
                stage.child(tile(kind_icon(name, sizes::ICON_LG, theme), theme)).child(row().max_w(352.0).w_full().child(player))
            }
            Got::Waiting(_) | Got::Picture(..) => stage.role("status").label(t().session.explorer.loading),
            _ => return super::file::unreadable(app, id, file),
        };
        let mut facts: Vec<String> = shape.map(|(width, height)| format!("{width} × {height}")).into_iter().collect();
        facts.extend(file.disk.size.map(weigh));
        let line = el().w_full().h(sizes::BORDER).fill(c.border);
        let facts = digits(text(facts.join(" · ")).font(sizes::SMALL)).color(c.text_muted);
        col().key("files-preview").w_full().grow(1.0).min_h(0.0).child(stage).child(line).child(row().w_full().justify_center().px(sizes::SPACE_3).py(sizes::SPACE_1).child(facts))
    }

    /// What a browser has under a video: play, where it is, its sound.
    fn controls(&self, player: &Player, id: &str, theme: &crate::theme::Theme) -> El {
        let words = &t().session.feed.files;
        let playing = player.is_playing();
        let (played, sought, heard) = (player.clone(), player.clone(), player.clone());
        let icon = if playing { icons::pause() } else { icons::play() };
        let play = icon_button(format!("files-{id}-play"), if playing { words.pause } else { words.listen }, icon)
            .on_press(move |_: &mut Snowkite, _: &mut Tx| if played.is_playing() { played.pause() } else { played.play() });
        let long = player.duration().filter(|long| long.is_finite() && *long > 0.0);
        let seek = Slider::new(&format!("files-{id}-seek"), words.seek, player.time() as f32, 0.0..=long.unwrap_or(1.0) as f32).step(0.1).disabled(long.is_none()).wide();
        let seek = seek.on_change(move |_: &mut Snowkite, at, _| sought.seek(f64::from(at)));
        let muted = player.muted();
        let sound = icon_button(format!("files-{id}-sound"), if muted { t().search.actions.sound_on } else { t().search.actions.sound_off }, icons::sound(muted))
            .pressed(!muted)
            .on_press(move |_: &mut Snowkite, _: &mut Tx| heard.set_muted(!heard.muted()));
        row().w_full().max_w(480.0).items_center().gap(sizes::SPACE_2).child(play.build(theme)).child(seek.build(theme).grow(1.0)).child(sound.build(theme))
    }
}

/// As a browser names it, and its end.
fn video_type(path: &str) -> (&'static str, &'static str) {
    match path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase().as_str() {
        "webm" => ("video/webm", "webm"),
        "mov" => ("video/quicktime", "mov"),
        "m4v" => ("video/x-m4v", "m4v"),
        _ => ("video/mp4", "mp4"),
    }
}
