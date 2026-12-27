//! The apps of the Mac as the session's agent uses them: the picture of the app it is in, never clicked through (it is the
//! user's own screen), what it asks at the foot, and Stop. A linked phone watches and stops. `src/command/ComputerView.tsx`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune::{Cx, El, LiveRegion, Pixels, ScrollSpec, Shadow, SurfaceFit, Tx, col, el, row, text};
use snowkite_core::protocol::{ClientMessage, ComputerAsked, ComputerCommand, ComputerPhase, ComputerState, Session};
use snowkite_core::state::store::Connection;
use snowkite_core::state::workspace::computer::{ComputerView, computer_view, shows_picture};
use snowkite_core::state::workspace::picture::{Seen, Source, Watch, watch};
use snowkite_core::words::t;

use super::card::{ask_head, foot};
use super::icon::tile;
use super::{IconSize, NARROW, Spot, app_icon, card, command, guide, name_of, on_device, phase, send, session_of, state_of, stop};
use crate::kit::frames::{empty, view_bar};
use crate::kit::{Tone, icon_button};
use crate::screens::decoration::ground::{Halo, empty_in_halo};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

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
    /// how large the picture was when the view was last drawn, and the room it has
    drawn: (u32, u32),
    area: (f32, f32),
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
pub(super) fn follow(app: &mut Snowkite) {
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

fn start(app: &Snowkite, session: &str, used: String) -> Live {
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

pub(super) fn poll(app: &mut Snowkite) -> bool {
    let ended = app.computer.pictures.values_mut().filter(|live| !live.broken && live.ended.load(Ordering::Acquire)).fold(false, |_, live| {
        live.broken = true;
        true
    });
    // the light round the picture follows its size
    let resized = app.computer.pictures.values_mut().fold(false, |resized, live| resized | (std::mem::replace(&mut live.drawn, live.pixels.size()) != live.drawn));
    if ended {
        // another app came before the end was heard
        follow(app);
    }
    ended || resized
}

/// Where `size` shows in `area` as `object-fit: contain` draws it: its place, then its size.
fn contained(area: (f32, f32), size: (f32, f32)) -> [f32; 4] {
    if size.0 <= 0.0 || size.1 <= 0.0 {
        return [0.0, 0.0, area.0, area.1];
    }
    let scale = (area.0 / size.0).min(area.1 / size.1);
    let (width, height) = (size.0 * scale, size.1 * scale);
    [(area.0 - width) / 2.0, (area.1 - height) / 2.0, width, height]
}

/// Where the click of the card would land, lit on the picture: all but a circle is darker.
fn click_mark(asked: &ComputerAsked, area: (f32, f32), theme: &Theme) -> Option<El> {
    let ComputerAsked::Click { at: Some(at), .. } = asked else { return None };
    let size = (at.width as f32, at.height as f32);
    if !(size.0 > 0.0 && size.1 > 0.0) || area.0 <= 0.0 {
        return None;
    }
    let c = &theme.colors;
    let [left, top, width, height] = contained(area, size);
    let scale = width / size.0;
    let (x, y, radius) = (at.x as f32 * scale, at.y as f32 * scale, width.max(height) / 28.0);
    // the edge of a circle so large that it covers the rest
    let around = width + height;
    let ring = |radius: f32, edge: f32, color| el().absolute(x - radius, y - radius).size(radius * 2.0, radius * 2.0).radius(radius).border(edge, color);
    let mark = el().absolute(left, top).size(width, height).clip_rounded(0.0).a11y_hidden();
    Some(mark.child(ring(radius + around, around, c.shade_3)).child(ring(radius, 2.0, c.permission).key("computer-click")))
}

fn picture(app: &Snowkite, session: &Session, state: &ComputerState, view: ComputerView, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let c = &theme.colors;
    let used = state.app.as_ref().map(|app| app.name.as_str()).unwrap_or_default();
    let spot: Spot = (cx.window_key().map(str::to_owned), session.id.clone());
    let (left, sized) = (spot.clone(), spot.clone());
    let live = app.computer.pictures.get(&spot);
    let gone = app.state.store.connection() != Connection::Live || live.is_some_and(|live| live.broken);
    let shown = if gone || used.is_empty() {
        let shown = if let Some(card) = &state.card {
            let icon = app_icon(app, &session.id, Some(&card.app), IconSize::Large);
            Halo::new("computer-alone", 80.0, true).side(320.0).tone(c.permission).build(app, icon, cx).a11y_hidden()
        } else {
            let said = if used.is_empty() { words.ready_text } else { words.no_picture };
            empty_in_halo(app, "computer-empty", icons::cursor(), words.ready_title, Some(said), !used.is_empty(), cx)
        };
        col().w_full().h_full().items_center().justify_center().child(shown)
    } else {
        let area = live.map_or((0.0, 0.0), |live| live.area);
        let size = live.map_or((0, 0), |live| live.drawn);
        let [x, y, width, height] = contained(area, (size.0 as f32, size.1 as f32));
        let page = el().key("computer-picture").absolute(x, y).size(width, height).role("image").label((words.picture)(used));
        // filled: the light round it would show through
        let page = live.map_or_else(el, |live| page.fill(c.canvas).pixels_fit(&live.pixels, SurfaceFit::Fit));
        let page = if size == (0, 0) {
            page
        } else if state.phase == ComputerPhase::Acting {
            page.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 16.0, spread: 0.0, color: c.working.alpha(0.55), inset: false })
        } else {
            page.box_shadow(Shadow { x: 0.0, y: 8.0, blur: 32.0, spread: 0.0, color: c.shade_3, inset: false })
        };
        let page = if view == ComputerView::Paused { page.opacity(0.45) } else { page };
        let mark = state.card.as_ref().filter(|card| card.once).and_then(|card| click_mark(card.asked.as_ref()?, area, theme));
        let inside = el().key("computer-area").w_full().h_full().child(page).children(mark);
        let inside = inside.on_layout_tx(move |app: &mut Snowkite, [_, _, width, height], _| {
            if let Some(live) = app.computer.pictures.get_mut(&sized) {
                live.area = (width, height);
            }
        });
        col().w_full().h_full().padding(sizes::SPACE_4).child(inside)
    };
    // it is on screen from here, a picture or not: what is followed is let go of as it leaves
    col()
        .key("computer-screen")
        .w_full()
        .h_full()
        .on_mount(move |app: &mut Snowkite, _: &mut Tx| {
            app.computer.pictures.insert(spot.clone(), Live::default());
            follow(app);
        })
        .on_unmount(move |app: &mut Snowkite, _: &mut Tx| drop(app.computer.pictures.remove(&left)))
        .child(shown)
}

/// Why there is no picture: off, not ready, another session's turn, withheld, failed.
fn note(app: &Snowkite, session: &Session, view: ComputerView, state: Option<&ComputerState>, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let c = &theme.colors;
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
        ComputerView::Live => (words.ready_title, Some(words.ready_text.to_owned())),
    };
    let icon = match view {
        ComputerView::Waiting => icons::pause(),
        ComputerView::Hidden | ComputerView::Paused => icons::lock(),
        ComputerView::Failure => icons::alert(),
        _ => icons::mac_apps(),
    };
    let why = if matches!(view, ComputerView::Off | ComputerView::Live | ComputerView::Waiting) {
        empty_in_halo(app, "computer-note", icon, title, said.as_deref(), view == ComputerView::Waiting, cx)
    } else {
        empty(icon, title, said.as_deref(), theme)
    };
    let promise = |icon: El, said: &str| {
        let said = text(said.to_owned()).font(sizes::BODY).color(c.text_secondary).wrap().min_w(0.0).shrink();
        row().gap(sizes::SPACE_2).items_center().role("listitem").child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted)).child(said)
    };
    let promises = (view == ComputerView::Off).then(|| {
        let said = &words.promises;
        let list = [promise(icons::permission(), said.agree), promise(icons::preview(), said.watch), promise(icons::hand(), said.stop)];
        col().role("list").gap(sizes::SPACE_2).pb(sizes::SPACE_2).children(list)
    });
    let on = state.is_some_and(|state| state.on);
    let turn_on = (view == ComputerView::Off || (view == ComputerView::Failure && !on)).then(|| {
        if on_device(app) {
            text(words.turn_on_at_computer).font(sizes::BODY).color(c.text_muted).wrap()
        } else {
            command("computer", &session.id, ComputerCommand::On, words.turn_on).tone(Tone::Primary).build(theme)
        }
    });
    let body = col().w_full().items_center().gap(sizes::SPACE_2).child(why).children(promises).children(turn_on);
    col().w_full().min_h_frac(1.0).py(sizes::SPACE_4).items_center().justify_center().child(body)
}

/// The bar of the view: the app and where the agent stands, or the title of the guide, then off and Stop.
fn head(session: &Session, state: &ComputerState, guided: bool, app: &Snowkite, cx: &Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let strong = |said: &str| text(said.to_owned()).font(sizes::STRONG).color(theme.colors.text).truncate().min_w(0.0).shrink();
    let mut bar = vec![];
    if guided {
        bar.push(strong(words.guide.title).role("heading"));
    } else {
        if let Some(used) = &state.app {
            bar.extend([app_icon(app, &session.id, Some(used), IconSize::Small), strong(&used.name)]);
        }
        bar.push(row().px(4.0).shrink_by(0.0).child(phase(state, theme)));
    }
    bar.push(row().grow(1.0));
    if !on_device(app) {
        let (id, off) = (session.id.clone(), ComputerCommand::Off);
        let off = icon_button("computer-off", words.turn_off, icons::power()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            send(app, &ClientMessage::Computer { session_id: id.clone(), action: off.clone() }, tx);
        });
        bar.push(off.build(theme).shrink_by(0.0));
    }
    if !guided {
        bar.push(stop("computer-stop", &session.id, cx.window_width() < NARROW, theme));
    }
    view_bar(bar, theme)
}

/// The user is in that app: the agent waits, and goes on alone.
fn paused(state: &ComputerState, app: &Snowkite) -> El {
    let (theme, words) = (&app.look.theme, &t().computer);
    let hand = tile(app, icons::sized(icons::hand(), sizes::ICON_MD).color(theme.colors.text_secondary), IconSize::Medium);
    let used = state.app.as_ref().map_or("", |app| app.name.as_str());
    let said = ask_head(hand, &(words.paused)(used), words.paused_hint, theme);
    foot(col().key("computer-paused").role("status").live_region(LiveRegion::Polite).child(said), theme)
}

pub(super) fn view(app: &Snowkite, session: &Session, cx: &mut Cx<Snowkite>) -> El {
    let c = &app.look.theme.colors;
    let state = state_of(app, &session.id);
    let shown = computer_view(app.state.workspace.computers.support(), state);
    // a linked phone can do nothing about what is missing: it reads that something is
    let guided = shown == ComputerView::Setup && !on_device(app);
    let body = match state {
        Some(state) if shows_picture(shown, Some(state)) => picture(app, session, state, shown, cx),
        Some(state) if guided => {
            let guide = guide::guide(app, &session.id, state, cx);
            col().key("computer-setup").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(col().w_full().items_center().child(guide))
        }
        _ => col().key("computer-note").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(note(app, session, shown, state, cx)),
    };
    let head = state.filter(|state| state.on).map(|state| head(session, state, guided, app, cx));
    let waits = state.filter(|state| shown == ComputerView::Paused && state.card.is_none()).map(|state| paused(state, app));
    col()
        .key("computer")
        .role("region")
        .label(t().computer.tab)
        .w_full()
        .h_full()
        .min_h(0.0)
        .children(head)
        .child(col().w_full().grow(1.0).min_h(0.0).fill(c.canvas).child(body))
        .children(card::card(app, session, false))
        .children(waits)
}
