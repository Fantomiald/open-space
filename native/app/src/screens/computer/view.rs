//! The apps of the Mac as the session's agent uses them: the picture of the app it is in, never clicked through (it is the
//! user's own screen), and Stop. A linked phone watches and stops. `src/command/ComputerView.tsx`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use atrium_core::protocol::{ComputerCommand, ComputerPhase, ComputerState, Session};
use atrium_core::state::store::Connection;
use atrium_core::state::workspace::computer::{ComputerView, computer_view, shows_picture};
use atrium_core::state::workspace::picture::{Seen, Source, Watch, watch};
use atrium_core::words::t;
use rune::{Color, Cx, El, LiveRegion, Pixels, ScrollSpec, Shadow, Span, SurfaceFit, TextStyle, Tx, col, el, rich, row, text};

use super::{Spot, card, command, guide, large_stop, name_of, on_device, phase_name, session_of, state_of};
use crate::kit::Tone;
use crate::kit::frames::{empty, line};
use crate::theme::{sizes, tags};
use crate::{Atrium, icons};

/// One picture being followed (`/computer/<session>/view`), from the moment it shows until it no longer does.
#[derive(Default)]
pub(super) struct Live {
    pixels: Pixels,
    /// the app it was asked for with: another one gives a new picture
    app: String,
    /// said by the stream
    ended: Arc<AtomicBool>,
    /// as it is drawn: nothing comes any more
    broken: bool,
    watch: Option<Watch>,
}

impl Live {
    #[cfg(test)]
    pub fn size(&self) -> (u32, u32) {
        self.pixels.size()
    }
}

/// Follows what is on screen while the server is there. One that ended is asked for again with the next app, or once the
/// server is back.
pub(super) fn follow(app: &mut Atrium) {
    let there = app.state.store.connection() == Connection::Live;
    let spots: Vec<Spot> = app.computer.pictures.keys().cloned().collect();
    for spot in spots {
        let used = state_of(app, &spot.1).and_then(|state| state.app.as_ref()).map(|app| app.name.clone()).unwrap_or_default();
        let live = &app.computer.pictures[&spot];
        if !there {
            // what it showed is old
            app.computer.pictures.insert(spot, Live::default());
        } else if live.watch.is_none() || (live.broken && live.app != used) {
            let next = start(app, &spot.1, used);
            app.computer.pictures.insert(spot, next);
        }
    }
}

fn start(app: &Atrium, session: &str, used: String) -> Live {
    let mut live = Live { app: used, ..Live::default() };
    let Some(link) = app.link.clone() else { return live };
    let (drawn, ended, waker) = (live.pixels.clone(), live.ended.clone(), app.waker.clone());
    live.watch = Some(watch(link, Source::Computer { session: session.to_owned() }, move |seen| match seen {
        // drawn by the next frame, without the view being built again
        Seen::Picture(frame) => drawn.replace(frame.width, frame.height, frame.rgba),
        Seen::Unreadable => Vec::new(),
        Seen::Ended(_) => {
            ended.store(true, Ordering::Release);
            if let Some(wake) = &waker {
                wake();
            }
            Vec::new()
        }
    }));
    live
}

pub(super) fn poll(app: &mut Atrium) -> bool {
    let ended = app.computer.pictures.values_mut().filter(|live| !live.broken && live.ended.load(Ordering::Acquire)).fold(false, |_, live| {
        live.broken = true;
        true
    });
    if ended {
        // another app came before the end was heard
        follow(app);
    }
    ended
}

fn picture(app: &Atrium, session: &Session, state: Option<&ComputerState>, cx: &mut Cx<Atrium>) -> El {
    let c = &app.look.theme.colors;
    let used = state.and_then(|state| state.app.as_ref()).map(|app| app.name.as_str()).unwrap_or_default();
    let spot: Spot = (cx.window_key().map(str::to_owned), session.id.clone());
    let left = spot.clone();
    let live = app.computer.pictures.get(&spot);
    let gone = app.state.store.connection() != Connection::Live || live.is_some_and(|live| live.broken);
    let shown = if gone || used.is_empty() {
        row().w_full().h_full().items_center().justify_center().child(text(t().computer.no_picture).font(sizes::BODY).color(c.text_muted))
    } else {
        let ink = Color::srgb(tags::dark_enough_for_white(tags::color(name_of(session))).packed());
        let acting = state.is_some_and(|state| state.phase == ComputerPhase::Acting);
        let page = el().key("computer-picture").w_full().h_full().role("image").label((t().computer.picture)(used));
        let page = live.map_or_else(el, |live| page.pixels_fit(&live.pixels, SurfaceFit::Fit));
        // filled: the light round it would show through
        let frame = col().w_full().h_full().padding(2.0).fill(c.canvas).radius(sizes::RADIUS_MD).clip_rounded(sizes::RADIUS_MD).child(page);
        let frame = if acting { frame.border(2.0, ink).box_shadow(Shadow { x: 0.0, y: 0.0, blur: 12.0, spread: 0.0, color: ink, inset: false }) } else { frame };
        col().w_full().h_full().padding(sizes::SPACE_2).child(frame)
    };
    // it is on screen from here, a picture or not: what is followed is let go of as it leaves
    col()
        .key("computer-screen")
        .w_full()
        .h_full()
        .on_mount(move |app: &mut Atrium, _: &mut Tx| {
            app.computer.pictures.insert(spot.clone(), Live::default());
            follow(app);
        })
        .on_unmount(move |app: &mut Atrium, _: &mut Tx| drop(app.computer.pictures.remove(&left)))
        .child(shown)
}

/// Why there is no picture: off, not ready, another session's turn, withheld, failed.
fn note(app: &Atrium, session: &Session, view: ComputerView, state: Option<&ComputerState>) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let failure = state.and_then(|state| state.failure.as_deref());
    let (title, said) = match view {
        ComputerView::OldMac => (words.old_mac_title, Some(words.old_mac_text.to_owned())),
        ComputerView::Off => (words.off_title, Some(words.off_text.to_owned())),
        ComputerView::Setup => (words.setup_title, Some(words.setup_text.to_owned())),
        ComputerView::Waiting => {
            let holder = state.and_then(|state| session_of(app, state.holder.as_deref()?));
            (words.phases.waiting, Some(holder.map_or(words.waiting_unknown.to_owned(), |holder| (words.waiting)(name_of(holder)))))
        }
        ComputerView::Failure => (words.failure_title, failure.map(str::to_owned)),
        // paused over a withheld picture
        ComputerView::Hidden | ComputerView::Paused => (words.hidden_title, Some(words.hidden_password.to_owned())),
        ComputerView::Live => (words.off_title, Some(words.no_picture.to_owned())),
    };
    let on = state.is_some_and(|state| state.on);
    let turn_on = (view == ComputerView::Off || (view == ComputerView::Failure && !on)).then(|| {
        if on_device(app) {
            text(words.turn_on_at_computer).font(sizes::BODY).color(theme.colors.text_muted).wrap()
        } else {
            command("computer", &session.id, ComputerCommand::On, words.turn_on).tone(Tone::Primary).build(theme)
        }
    });
    let body = col().w_full().items_center().child(empty(icons::mac_apps(), title, said.as_deref(), theme)).children(turn_on);
    col().w_full().min_h_frac(1.0).items_center().justify_center().child(body)
}

fn head(session: &Session, state: &ComputerState, app: &Atrium) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let c = &theme.colors;
    let letter = state.app.as_ref().and_then(|app| app.name.chars().next()).map(|letter| {
        let letter = text(letter.to_uppercase().to_string()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text);
        row().size(24.0, 24.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(c.field).a11y_hidden().child(letter)
    });
    let name = state.app.as_ref().map_or(words.no_app, |app| &app.name);
    let name = text(name.to_owned()).font(sizes::STRONG).color(c.text).truncate().min_w(0.0).shrink();
    let state_words = text(phase_name(state)).font(sizes::SMALL).color(c.text_muted).truncate().w_full().role("status").live_region(LiveRegion::Polite);
    let off = command("computer", &session.id, ComputerCommand::Off, words.turn_off).tone(Tone::Quiet).small().build(theme);
    let head = row().w_full().h(40.0).pl(sizes::SPACE_3).pr(sizes::SPACE_2).gap(sizes::SPACE_2).items_center();
    let head = head.children(letter).child(name).child(row().grow(1.0).min_w(0.0).child(state_words)).child(off);
    col().w_full().child(head).child(line(theme))
}

fn paused(session: &Session, app: &Atrium) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let here = !on_device(app);
    let used = state_of(app, &session.id).and_then(|state| state.app.as_ref()).map_or("", |app| app.name.as_str());
    let (strong, hint) = (format!("{}.", (words.paused)(used)), if here { format!(" {}", words.paused_hint) } else { String::new() });
    let end = strong.len();
    let said = rich(format!("{strong}{hint}"), vec![Span::new(0, end).weight(sizes::SEMIBOLD)]).font(sizes::BODY).color(theme.colors.text).wrap().min_w(0.0).shrink();
    let resume = here.then(|| command("computer", &session.id, ComputerCommand::Resume, words.resume).tone(Tone::Primary).small().build(theme));
    let notice = row().w_full().flex_wrap().px(sizes::SPACE_4).py(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().justify_between();
    col().w_full().role("alert").child(notice.child(said).children(resume)).child(line(theme))
}

pub(super) fn view(app: &Atrium, session: &Session, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let state = state_of(app, &session.id);
    let shown = computer_view(app.state.workspace.computers.support(), state);
    let on = state.filter(|state| state.on);
    let here = !on_device(app);
    let body = match state {
        _ if shows_picture(shown, state) => picture(app, session, state, cx),
        // a linked phone can do nothing about what is missing: it reads that something is
        Some(state) if shown == ComputerView::Setup && here => {
            let guide = guide::guide(app, &session.id, state, cx);
            col().key("computer-setup").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().items_center().child(guide))
        }
        _ => col().key("computer-note").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(note(app, session, shown, state)),
    };
    let foot = on.map(|_| {
        let stop = large_stop("computer-stop", &session.id, 48.0, theme).w_full();
        let stop = col().w_full().max_w(320.0).child(stop);
        col().w_full().child(line(theme)).child(row().w_full().px(sizes::SPACE_4).py(sizes::SPACE_2).justify_center().child(stop))
    });
    col()
        .key("computer")
        .role("region")
        .label(t().computer.tab)
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(on.filter(|_| here).map(|state| head(session, state, app)))
        .children((shown == ComputerView::Paused).then(|| paused(session, app)))
        .child(col().w_full().grow(1.0).min_h(0.0).fill(c.canvas).child(body))
        .children(card::card(app, session, false))
        .children(foot)
}
