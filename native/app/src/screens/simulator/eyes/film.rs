//! The films of a device's screen: the one being made with its time, and the last one, played, saved or thrown away.
//! `Filming`, `FilmCard` and `FilmPlayer` of `src/command/SimulatorEyes.tsx`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rune::{Cx, El, Key, KeyEvent, NativeView, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{Locale, size};
use snowkite_core::net::files::Answer;
use snowkite_core::protocol::{FilmPhase, SimulatorAction, SimulatorVideo};
use snowkite_core::words::t;

use super::{Attach, Draft, act};
use crate::desktop::files::save_as;
use crate::desktop::webview::{Heard, why_not};
use crate::kit::frames::line;
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::menus::Item;
use crate::screens::shared::marks::can;
use crate::screens::shared::media::{Fetch, Holds, Shelf, Web, What};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// What the page around the film says when Escape is pressed in it (`shared/media/shelf.rs`).
const ESCAPE: &str = "\"open-space:escape\"";

const CLOSE: &str = "simulator-player-close";

/// "0:14", "12:05": how long a film runs.
fn film_time(ms: f64) -> String {
    let seconds = (ms.max(0.0) / 1000.0).floor() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn address(id: &str, video: &SimulatorVideo) -> String {
    format!("/simulator/{id}/film?v={}", video.id)
}

fn file_name() -> String {
    format!("{}.mp4", t().session.simulator.film.name)
}

/// A film on its way to a message box: it comes from the server, then is written in a file of its own.
pub(super) struct Attaching {
    draft: String,
    attach: Attach,
    step: Step,
}

enum Step {
    Coming(Answer<Vec<u8>>),
    Written(Receiver<std::io::Result<PathBuf>>),
}

/// How often what is awaited is looked for.
const LOOK: Duration = Duration::from_millis(30);

/// The film in a new folder nobody else on the computer can read. It stays there: the message box reads it from there,
/// again when its message changes computer.
fn write(bytes: &[u8], name: &str) -> std::io::Result<PathBuf> {
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir().join(format!("snowkite-film-{}-{unique}", std::process::id()));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&folder)?;
    let file = folder.join(name);
    if let Err(error) = std::fs::write(&file, bytes) {
        // half a film is of no use
        let _ = std::fs::remove_dir_all(&folder);
        return Err(error);
    }
    Ok(file)
}

fn attach(app: &mut Snowkite, id: &str, video: &SimulatorVideo, draft: (&str, Attach), tx: &mut Tx) {
    let Some(link) = &app.link else {
        app.warn(t().session.simulator.film.failed, tx);
        return;
    };
    let step = Step::Coming(link.fetch(address(id, video)));
    app.simulator_eyes.attaching.insert(id.to_owned(), Attaching { draft: draft.0.to_owned(), attach: draft.1, step });
    tx.wake_after(LOOK);
}

/// Hands over the films that came; true when one did, or could not be read.
pub(super) fn take_attached(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut over = vec![];
    app.simulator_eyes.attaching.retain(|_, film| {
        if let Step::Coming(answer) = &mut film.step {
            match answer.try_recv() {
                Ok(None) => return true,
                Ok(Some(Ok(bytes))) => {
                    let (done, written) = channel();
                    let name = file_name();
                    // a long film is not written while the window waits
                    std::thread::spawn(move || done.send(write(&bytes, &name)));
                    film.step = Step::Written(written);
                }
                _ => {
                    over.push(None);
                    return false;
                }
            }
        }
        let Step::Written(written) = &film.step else { return true };
        match written.try_recv() {
            Err(TryRecvError::Empty) => return true,
            Ok(Ok(file)) => over.push(Some((film.attach, std::mem::take(&mut film.draft), file))),
            _ => over.push(None),
        }
        false
    });
    let changed = !over.is_empty();
    for film in over {
        match film {
            Some((attach, draft, file)) => attach(app, &draft, file, tx),
            None => app.warn(t().session.simulator.film.failed, tx),
        }
    }
    if !app.simulator_eyes.attaching.is_empty() {
        tx.wake_after(LOOK);
    }
    changed
}

/// Films the screen of the device `id`.
pub(super) fn start(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    act(app, id, SimulatorAction::Film, tx);
}

pub(super) fn item(app: &Snowkite, id: &str) -> Option<Item> {
    app.state.simulators.all().get(id).filter(|device| device.film.is_none())?;
    let of = id.to_owned();
    Some(Item::new(t().session.simulator.film.start).key("simulator-film-start").icon(icons::film()).on_select(move |app, tx| start(app, &of, tx)))
}

/// The film being played, in the system's web view.
pub(super) struct Player {
    window: Option<String>,
    /// which one: another is not played by itself
    video: String,
    fetch: Fetch,
    // before the slot, which holds it
    web: Option<Web>,
    shelf: Option<Shelf>,
    slot: NativeView,
    size: (u32, u32),
    awaited: bool,
    failed: bool,
}

impl Player {
    #[cfg(test)]
    pub fn here(&self) -> bool {
        matches!(self.fetch, Fetch::Here(_))
    }

    fn open(&mut self, waker: Option<rune::Waker>) -> Option<()> {
        let Fetch::Here(bytes) = &self.fetch else { return None };
        let shelf = Shelf::open(Holds::File(What::Video("video/mp4"), bytes.clone())).ok()?;
        self.web = Some(Web::open(&self.slot, &shelf.url(), self.size, waker).ok()?);
        self.shelf = Some(shelf);
        Some(())
    }
}

/// The key of the button that films, which has the keyboard once a film ends or goes: the menu of the device.
fn film_key(id: &str) -> String {
    format!("simulator-more-{id}-trigger")
}

fn play_key(id: &str) -> String {
    format!("simulator-film-play-{id}")
}

fn play(app: &mut Snowkite, id: &str, video: &SimulatorVideo, tx: &mut Tx) {
    let player = Player {
        window: tx.window_key().map(str::to_owned),
        video: video.id.clone(),
        fetch: Fetch::start(app, &address(id, video)),
        web: None,
        shelf: None,
        slot: NativeView::new(),
        size: (1, 1),
        awaited: false,
        failed: why_not().is_some(),
    };
    app.simulator_eyes.players.insert(id.to_owned(), player);
    tx.focus_when_shown(CLOSE, tx.by_keys());
}

fn close(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    if app.simulator_eyes.players.remove(id).is_some() {
        tx.focus_when_shown(play_key(id), tx.by_keys());
    }
}

/// The film being played, while it is still the last one of its device.
fn playing<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Player> {
    let video = app.state.simulators.all().get(id)?.video.as_ref()?;
    app.simulator_eyes.players.get(id).filter(|player| player.video == video.id)
}

pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let window = tx.window_key().map(str::to_owned);
    let ids: Vec<String> = app.simulator_eyes.players.iter().filter(|(_, player)| player.window == window).map(|(id, _)| id.clone()).collect();
    let mut changed = false;
    for id in ids {
        if playing(app, &id).is_none() {
            app.simulator_eyes.players.remove(&id);
            changed = true;
            continue;
        }
        let waker = app.waker.clone();
        let Some(player) = app.simulator_eyes.players.get_mut(&id) else { continue };
        changed |= player.fetch.poll(tx);
        if player.fetch.failed() && !player.failed {
            player.failed = true;
            changed = true;
        }
        if !player.failed && player.web.is_none() && matches!(player.fetch, Fetch::Here(_)) {
            if player.slot.in_window() {
                player.failed = player.open(waker).is_none();
                changed = true;
            } else if !std::mem::replace(&mut player.awaited, true) {
                // its holder is in the window once a frame was drawn, which wakes nobody
                let of = id.clone();
                tx.after_presented(move |app: &mut Snowkite, _, _| {
                    if let Some(player) = app.simulator_eyes.players.get_mut(&of) {
                        player.awaited = false;
                        if player.slot.in_window()
                            && let Some(wake) = &app.waker
                        {
                            wake();
                        }
                    }
                });
            }
        }
        while let Some(heard) = app.simulator_eyes.players.get(&id).and_then(|player| player.web.as_ref()).and_then(Web::heard) {
            match heard {
                Heard::Said(message) if message == ESCAPE => close(app, &id, tx),
                Heard::Stopped => {
                    if let Some(player) = app.simulator_eyes.players.get_mut(&id) {
                        (player.web, player.failed) = (None, true);
                    }
                }
                _ => continue,
            }
            changed = true;
        }
    }
    changed
}

/// Over the screen while it is filmed: for how long, and its end. `width`: of the place it is in the middle of.
pub(super) fn filming(app: &Snowkite, id: &str, width: f32, cx: &mut Cx<Snowkite>) -> Option<El> {
    let film = app.state.simulators.all().get(id)?.film.as_ref().filter(|_| can(&app.state.store, "simulator", None) && playing(app, id).is_none())?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.film);
    let c = &theme.colors;
    let on = film.phase == FilmPhase::On;
    let said = if on {
        let ran = (cx.unix_ms() as f64 - film.since).max(0.0);
        // until the next second is told
        cx.wake_at_unix((film.since + ((ran / 1000.0).floor() + 1.0) * 1000.0) as i64);
        film_time(ran)
    } else {
        words.phases.get(film.phase.as_str()).unwrap_or_default().to_owned()
    };
    let of = id.to_owned();
    let stop = Button::new("simulator-film-stop", words.stop_short).icon(icons::square_stop()).help(words.stop).disabled(!on).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        act(app, &of, SimulatorAction::Cut, tx);
        tx.focus_when_shown(film_key(&of), tx.by_keys());
    });
    let mut bar = row().key("simulator-filming").h(36.0).pl(12.0).pr(4.0).gap(10.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.line);
    for shadow in &theme.overlay {
        bar = bar.box_shadow(*shadow);
    }
    let bar = bar
        .role("group")
        .label(words.filming)
        .child(el().size(6.0, 6.0).radius(3.0).fill(c.error))
        .child(digits(text(said).font(sizes::BODY)).color(c.text).nowrap())
        .child(stop.build(theme));
    Some(row().absolute(0.0, 12.0).w(width).justify_center().child(bar))
}

/// The film just made: played, given to the next message, saved, or thrown away.
pub(super) fn card(app: &Snowkite, id: &str, draft: Option<Draft>) -> Option<El> {
    let video = app.state.simulators.all().get(id)?.video.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.film);
    let c = &theme.colors;
    let locale = if snowkite_core::words::locale() == "fr-FR" { Locale::Fr } else { Locale::En };
    let (of, played) = (id.to_owned(), video.clone());
    let body = row().key(play_key(id)).size(36.0, 36.0).shrink_by(0.0).center().radius(sizes::RADIUS_MD).fill(c.tint_2).hover_fill(c.tint_3).focus_ring(2.0, 2.0, c.focus);
    let body = body.help(words.play).child(icons::sized(icons::play(), sizes::ICON_MD).color(c.text));
    let play = headless::Button::new(body).label(words.play).on_press(move |app: &mut Snowkite, tx: &mut Tx| play(app, &of, &played, tx)).build();
    let about = digits(text(format!("{} · {}", film_time(video.ms), size(locale, video.size))).font(sizes::SMALL)).color(c.text_muted).nowrap();
    let named = col().grow(1.0).flex_basis(96.0).min_w(0.0).gap(2.0).child(text(words.title).font(sizes::BODY).color(c.text).truncate()).child(about);
    let attach = draft.map(|draft| {
        let (of, film, to, how) = (id.to_owned(), video.clone(), draft.id.to_owned(), draft.attach);
        let button = Button::new("simulator-film-attach", words.attach).icon(icons::paperclip()).tone(Tone::Primary).disabled(app.simulator_eyes.attaching.contains_key(id));
        button.on_press(move |app: &mut Snowkite, tx: &mut Tx| attach(app, &of, &film, (&to, how), tx)).build(theme)
    });
    let from = address(id, video);
    let save = Button::new("simulator-film-save", words.save).icon(icons::download()).on_press(move |_: &mut Snowkite, tx: &mut Tx| save_as(from.clone(), &file_name(), tx));
    let of = id.to_owned();
    let drop = icon_button("simulator-film-drop", words.drop, icons::remove()).small();
    let asks = &t().common.sure;
    let drops = move |app: &mut Snowkite, tx: &mut Tx| {
        act(app, &of, SimulatorAction::DropVideo, tx);
        tx.focus_when_shown(film_key(&of), tx.by_keys());
    };
    let drop = sure::button(drop, Ask::new(asks.film, asks.film_yes).said(asks.film_text), drops, theme);
    let body = row().w_full().flex_wrap().px(12.0).py(10.0).gap(12.0).items_center().child(play).child(named).children(attach).child(save.build(theme)).child(drop);
    Some(col().key("simulator-film").w_full().shrink_by(0.0).role("region").label(words.title).child(line(theme)).child(body))
}

pub(super) fn player(app: &Snowkite, id: &str) -> Option<El> {
    let player = playing(app, id)?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.film);
    let c = &theme.colors;
    let (crossed, escaped, left, laid) = (id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
    let cross = icon_button(CLOSE, words.close, icons::close()).on_press(move |app: &mut Snowkite, tx: &mut Tx| close(app, &crossed, tx));
    let place = el().key("simulator-player-film").w_full().grow(1.0).min_h(0.0).radius(sizes::RADIUS_MD);
    let film = if player.failed {
        place.center().role("status").label(words.failed).child(text(words.failed).font(sizes::BODY).color(c.text_muted).wrap())
    } else if !matches!(player.fetch, Fetch::Here(_)) {
        place.center().child(icons::sized(icons::starting(), sizes::ICON_LG).color(c.text_muted))
    } else {
        place.role("document").label(words.title).native_view(&player.slot).on_layout_tx(move |app: &mut Snowkite, [_, _, width, height], tx| {
            let pixels = |points: f32| ((points * tx.scale()).round() as u32).max(1);
            if let Some(player) = app.simulator_eyes.players.get_mut(&laid) {
                player.size = (pixels(width), pixels(height));
                if let Some(web) = &player.web {
                    web.resize(player.size);
                }
            }
        })
    };
    crate::keys::modal_drawn();
    let body = col().key(format!("simulator-player-{id}")).absolute(0.0, 0.0).w_full().h_full().padding(8.0).gap(8.0).fill(c.canvas).role("dialog").label(words.title);
    let body = body
        .on_key(move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
            let escape = event.key == Key::Escape;
            if escape {
                close(app, &escaped, tx);
            }
            escape
        })
        // it does not start again by itself once its panel comes back
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| drop(app.simulator_eyes.players.remove(&left)));
    Some(body.child(row().w_full().justify_end().child(cross.build(theme))).child(film))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// says how long a film runs
    #[test]
    fn says_how_long_a_film_runs() {
        assert_eq!([0.0, 14_999.0, 60_000.0, 725_000.0, -5.0].map(film_time), ["0:00", "0:14", "1:00", "12:05", "0:00"]);
    }
}
