//! The tiles of Settings > Devices (`src/command/DeviceTiles.tsx`): a small drawing of each computer or phone with the
//! real states of its first sessions, what it is, and its menu; a dotted one for what is not linked yet. What the menu
//! asks opens in a dialog.

use std::f32::consts::PI;

use rune::time::LocalTime;
use rune::{Color, Cx, El, LiveRegion, Shadow, Shape, TextStyle, Tx, col, el, row, text};
use snowkite_core::help::format::{Locale, ago};
use snowkite_core::protocol::{AccessState, ClientMessage, DeviceInfo, DeviceKind, Machine, MachineState, TimeFormat};
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::list::machines::on_computer;
use snowkite_core::state::list::status::{SessionPlace, Status, session_status, state_groups};
use snowkite_core::words::t;

use super::link::{self, Goal};
use super::look::{Look, name_field};
use super::{Asked, Of, clock, locale, send, version};
use crate::kit::{Button, Dialog, Tone, digits, icon_button};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The narrowest a tile is, and what is between two.
const TILE: f32 = 200.0;
const GAP: f32 = 12.0;
const STAGE: f32 = 144.0;
const NARROW: f32 = 220.0;
/// How many sessions a screen shows.
const ROWS: usize = 5;
/// Of the frame of a screen, and the list at its left.
const FRAME: f32 = 3.0;
const LIST: f32 = 42.0;

#[derive(Clone, Copy, PartialEq)]
enum Drawn {
    Laptop,
    Display,
    Phone,
}

/// The light before a state.
#[derive(Clone, Copy, PartialEq)]
pub enum Light {
    On,
    Wait,
    Off,
}

/// How many sessions of a computer the list shows, and where the first ones are; none for one that rests.
pub fn sessions(app: &Snowkite, machine: Option<&str>) -> (usize, Vec<Option<Status>>) {
    let store = &app.state.store;
    let listed: Vec<_> = state_groups(on_computer(store.sessions(), machine), store.seen(), SessionPlace::Active).concat();
    (listed.len(), listed.iter().take(ROWS).map(|session| session_status(session, store.seen())).collect())
}

fn pin(status: Option<Status>, theme: &Theme) -> Option<Color> {
    let c = &theme.colors;
    match status? {
        Status::Working | Status::Compacting => Some(c.working),
        Status::Permission | Status::Question => Some(c.permission),
        Status::Finished => Some(c.reply),
        Status::Error => Some(c.error),
        Status::Paused => None,
    }
}

/// What is on a screen: its sessions, and for a computer the conversation beside them.
fn on_screen(shape: Shape, drawn: Drawn, [width, height]: [f32; 2], rows: &[Option<Status>], off: bool, theme: &Theme) -> Shape {
    let c = &theme.colors;
    let paint = |color: Color| if off { color.alpha(color.a * 0.25) } else { color };
    let (line, soft) = (paint(c.text.alpha(0.26)), paint(c.text.alpha(0.14)));
    let phone = drawn == Drawn::Phone;
    let (left, top, room, gap) = if phone { (FRAME + 8.0, FRAME + 18.0, width - 2.0 * FRAME - 16.0, 8.0) } else { (FRAME + 6.0, FRAME + 8.0, LIST - 13.0, 7.0) };
    let mut shape = shape;
    if !phone {
        shape = shape.rect([FRAME, FRAME, LIST, height - 2.0 * FRAME], paint(c.nav)).rect([FRAME + LIST - 1.0, FRAME, 1.0, height - 2.0 * FRAME], paint(c.tint_2));
        let (left, room) = (FRAME + LIST + 10.0, width - 2.0 * FRAME - LIST - 20.0);
        for (at, (share, color)) in [(0.46, line), (0.92, soft), (0.7, soft)].into_iter().enumerate() {
            shape = shape.rounded_rect([left, FRAME + 10.0 + at as f32 * 9.0, room * share, 3.0], 1.5, color);
        }
        let field = [left, height - FRAME - 22.0, room, 14.0];
        let [x, y, w, h] = field;
        shape = shape.rounded_rect(field, 4.0, paint(c.tint_3)).rounded_rect([x + 1.0, y + 1.0, w - 2.0, h - 2.0], 3.0, paint(c.field));
    }
    for (at, status) in rows.iter().enumerate() {
        let top = top + at as f32 * (4.0 + gap);
        let width = (room * if at % 2 == 0 { 0.8 } else { 0.55 }).min(room - 8.0);
        shape = shape.rounded_rect([left, top, 4.0, 4.0], 2.0, pin(*status, theme).map_or(line, paint)).rounded_rect([left + 8.0, top + 0.5, width, 3.0], 1.5, line);
    }
    shape
}

/// The drawing of a computer or a phone; with no `rows`, only where one would be, with a plus in it.
fn art(drawn: Drawn, rows: Option<&[Option<Status>]>, off: bool, narrow: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let size @ [width, height] = match drawn {
        Drawn::Laptop => [164.0, 104.0],
        Drawn::Display => [168.0, 100.0],
        Drawn::Phone => [76.0, 128.0],
    };
    let corners = match drawn {
        Drawn::Laptop => [8.0, 8.0, 0.0, 0.0],
        Drawn::Display => [8.0; 4],
        Drawn::Phone => [14.0, 14.0, 0.0, 0.0],
    };
    let notch = [width / 2.0 - 10.0, 8.0, 20.0, 4.0];
    let screen = el().size(width, height).corners(corners);
    let screen = match rows {
        Some(rows) => {
            // a phone goes under the edge of its stage: no frame there
            let below = if drawn == Drawn::Phone { 0.0 } else { FRAME };
            let within = corners.map(|corner| (corner - FRAME).max(0.0));
            let shape = Shape::new().rounded_rect_corners([FRAME, FRAME, width - 2.0 * FRAME, height - FRAME - below], within, c.work);
            let shape = on_screen(shape, drawn, size, rows, off, theme);
            let shape = if drawn == Drawn::Phone { shape.rounded_rect([notch[0], FRAME + 5.0, notch[2], notch[3]], 2.0, c.floor) } else { shape };
            let ring = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_4, inset: false };
            screen.fill(c.floor).box_shadow(ring).box_shadow(Shadow { y: 10.0, blur: 20.0, spread: 0.0, color: c.shade_2, ..ring }).shape(shape)
        }
        None => {
            let screen = screen.fill(c.tint_1).border(1.0, c.tint_4).center();
            let screen = if drawn == Drawn::Phone { screen.shape(Shape::new().rounded_rect(notch, 2.0, c.tint_3)) } else { screen };
            screen.child(icons::sized(icons::plus(), sizes::ICON_LG).color(c.text_muted))
        }
    };
    let ink = |share: f32| c.text.alpha(share);
    let base = match drawn {
        Drawn::Laptop => {
            Some(el().size(if narrow { 180.0 } else { 196.0 }, 7.0).mb(16.0).corners([0.0, 0.0, 8.0, 8.0]).fill(c.field).linear_gradient(PI, [(0.0, ink(0.42)), (1.0, ink(0.18))]))
        }
        Drawn::Display => Some(el().size(56.0, 18.0).mb(12.0).shape(Shape::new().rect([18.0, 0.0, 20.0, 15.0], ink(0.2)).rect([0.0, 15.0, 56.0, 3.0], ink(0.36)))),
        Drawn::Phone => None,
    };
    col().items_center().child(screen).children(base).a11y_hidden()
}

pub struct Tile {
    pub key: String,
    pub art: El,
    pub name: String,
    pub light: Light,
    pub state: String,
    /// one line, cut when it is too long
    pub meta: String,
    pub note: Option<String>,
    pub more: Option<El>,
    pub below: Option<El>,
    /// what is not linked yet: dotted, with no state
    pub ghost: bool,
}

#[derive(Clone, Copy)]
enum Laid {
    /// its words under its drawing
    Under,
    /// its words beside its drawing, this wide in all
    Beside(f32),
    /// the same, for the only tile of its list
    Alone(f32),
}

/// How many tiles each line has, or none when each takes a line, its words beside its drawing (`tileRows`, src/state/tile-rows.ts).
pub fn tile_rows(count: usize, room: f32) -> Option<Vec<usize>> {
    let across = (((room + GAP) / (TILE + GAP)) as usize).max(1);
    if across == 1 {
        return Some(vec![1; count]);
    }
    if count == 1 || across == 2 && count % 2 == 1 {
        return None;
    }
    let lines = count.div_ceil(across);
    Some((0..lines).map(|line| count / lines + usize::from(line < count % lines)).collect())
}

fn stage(art: El) -> El {
    col().w_full().h(STAGE).items_center().justify_end().clip_rounded(0.0).child(art)
}

/// The ground of a drawing, `width` points wide: lit in its middle.
pub fn lit(stage: El, [width, height]: [f32; 2], theme: &Theme) -> El {
    let c = &theme.colors;
    stage.fill(c.field).radial_gradient([0.5, 0.45], [width * 0.6, height * 0.85], [(0.0, c.tint_4), (1.0, c.tint_4.alpha(0.0))])
}

fn strong(name: &str, theme: &Theme) -> El {
    text(name.to_owned()).font(sizes::STRONG).color(theme.colors.text).truncate().shrink()
}

fn under(theme: &Theme, words: &str) -> El {
    text(words.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(theme.colors.text_muted).wrap().w_full()
}

impl Tile {
    fn build(self, laid: Laid, theme: &Theme) -> El {
        let c = &theme.colors;
        let (ink, halo) = match self.light {
            Light::On => (c.reply, Some(c.reply)),
            Light::Wait => (c.permission, Some(c.permission)),
            Light::Off => (c.text_faint, None),
        };
        let state = (!self.ghost).then(|| {
            let dot = el().size(7.0, 7.0).radius(3.5).fill(ink);
            let dot = halo.map_or(dot.clone(), |halo| dot.box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: halo.alpha(0.16), inset: false }));
            let words = text(self.state.clone()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_secondary).wrap().shrink();
            let state = row().key(format!("{}-state", self.key)).w_full().gap(7.0).items_center().child(dot).child(words);
            state.role("status").label(self.state).live_region(LiveRegion::Polite)
        });
        let meta = (!self.meta.is_empty()).then(|| {
            let line = text(self.meta.clone()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).truncate();
            row().w_full().child(digits(line).shrink().min_w(0.0).help_when_truncated(self.meta))
        });
        let alone = matches!(laid, Laid::Alone(_));
        let name = strong(&self.name, theme).help_when_truncated(self.name.clone());
        let name = if alone { name.font(TextStyle::new(sizes::TEXT_LG, sizes::SEMIBOLD)) } else { name };
        let name = row().w_full().pr(if self.ghost { 0.0 } else { 28.0 }).child(name);
        let said = col().w_full().gap(4.0).items_start().child(name).children(state).children(meta);
        let said = said.children(self.note.map(|note| under(theme, &note)));
        let below = self.below.map(|below| row().pt(8.0).child(below));
        let more = |top: f32, right: f32| self.more.map(|more| row().pin(None, Some(top), Some(right), None).child(more));
        let tile = if matches!(laid, Laid::Under) { col().h_full() } else { row() };
        let tile = tile.key(self.key).w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).role("listitem").label(self.name);
        let tile = if self.ghost { tile.border(1.0, c.tint_4).border_dash(4.0, 4.0) } else { tile.fill(c.node).border(1.0, c.tint_3) };
        let ground = |stage: El, size: [f32; 2]| if self.ghost { stage } else { lit(stage, size, theme) };
        let edge = if self.ghost { Color::TRANSPARENT } else { c.tint_2 };
        let width = match laid {
            Laid::Under => {
                let said = col().w_full().grow(1.0).px(14.0).pt(12.0).pb(14.0).child(said).child(el().grow(1.0)).children(below);
                return tile.child(ground(stage(self.art), [TILE, STAGE])).child(el().w_full().h(1.0).fill(edge)).child(said).children(more(STAGE + 8.0, 8.0));
            }
            Laid::Beside(width) | Laid::Alone(width) => width,
        };
        let half = || col().grow(1.0).flex_basis(0.0).min_w(0.0);
        let words = half().child(if alone {
            col().w_full().px(24.0).py(20.0).child(said).children(below)
        } else {
            col().w_full().grow(1.0).padding(20.0).child(said).child(el().grow(1.0)).children(below)
        });
        let words = if alone { words.justify_center() } else { words };
        let drawn = ground(half().items_center().justify_end().min_h(168.0).clip_rounded(0.0).child(self.art), [width / 2.0, 168.0]);
        tile.items_stretch().child(words.children(more(12.0, 12.0))).child(el().w(1.0).fill(c.tint_2)).child(drawn)
    }
}

/// The menu of what may be renamed and removed. Its button is keyed `<key>-more-trigger`.
fn menu(key: &str, name: &str, of: Of, [rename, remove]: [&'static str; 2], theme: &Theme) -> El {
    let more = icon_button("", t().session.detail.more, icons::more()).build(theme).description(name.to_owned());
    menu_under(format!("{key}-more"), more, move |_| {
        let (renamed, removed) = (of.clone(), of.clone());
        MenuItems::new(t().session.detail.more)
            .item(Item::new(rename).key("device-rename").icon(icons::pencil()).on_select(move |app: &mut Snowkite, tx| ask(app, Asked::Rename(renamed.clone()), tx)))
            .item(Item::new(remove).key("device-remove").icon(icons::remove()).danger(true).on_select(move |app: &mut Snowkite, tx| ask(app, Asked::Remove(removed.clone()), tx)))
    })
}

fn this_computer(app: &Snowkite, access: &AccessState, narrow: bool) -> Tile {
    let words = &t().settings.devices.here;
    let (count, rows) = sessions(app, None);
    let (light, state) = match access {
        AccessState::Ready { .. } => (Light::On, words.states.ready),
        AccessState::Waiting { .. } => (Light::Wait, words.states.waiting),
        _ => (Light::Off, words.states.off),
    };
    let theme = &app.look.theme;
    let art = art(Drawn::Laptop, Some(&rows), false, narrow, theme);
    let meta = about(Some(version()), count);
    Tile { key: "device-here".into(), art, name: words.name.into(), light, state: state.into(), meta, note: None, more: None, below: None, ghost: false }
}

/// "Snowkite 2.14.2 · 3 sessions".
fn about(version: Option<&str>, count: usize) -> String {
    let version = version.filter(|version| !version.is_empty()).map(|version| format!("Snowkite {version}"));
    let count = (count > 0).then(|| (t().settings.machines.sessions)(count as f64));
    version.into_iter().chain(count).collect::<Vec<_>>().join(" · ")
}

/// "14:05", with the day before it once that is not today (`awaySince`, src/state/machines.ts).
pub fn last_there(at: LocalTime, now: LocalTime, locale: Locale, format: &TimeFormat) -> String {
    let twelve = *format == TimeFormat::H12 || *format != TimeFormat::H24 && locale == Locale::En;
    let (hour, half) = if twelve { ((at.hour + 11) % 12 + 1, if at.hour < 12 { " AM" } else { " PM" }) } else { (at.hour, "") };
    let time = format!("{hour:02}:{:02}{half}", at.minute);
    if (at.year, at.month, at.day) == (now.year, now.month, now.day) {
        return time;
    }
    let (first, second) = if locale == Locale::Fr { (at.day, at.month) } else { (at.month, at.day) };
    format!("{first:02}/{second:02} {time}")
}

fn machine_state(app: &Snowkite, machine: &Machine) -> String {
    let words = &t().settings.machines;
    match (&machine.state, machine.seen_at) {
        (MachineState::Offline, Some(at)) => {
            let format = app.state.store.preferences().and_then(|all| all.time_format.clone()).unwrap_or_default();
            (words.offline_since)(&last_there(LocalTime::at(at as i64), LocalTime::at(clock() as i64), locale(), &format))
        }
        (state, _) => words.states.get(state.as_str()).unwrap_or_default().to_owned(),
    }
}

fn machine(app: &Snowkite, machine: &Machine) -> Tile {
    let theme = &app.look.theme;
    let words = &t().settings.machines;
    let key = format!("machine-{}", machine.id);
    let (count, rows) = sessions(app, Some(&machine.id));
    let theirs = machine.version.as_deref();
    let note = match machine.state {
        MachineState::Older => Some((words.older)(theirs, version())),
        MachineState::Newer => Some((words.newer)(theirs, version())),
        MachineState::Revoked => Some(words.revoked.to_owned()),
        _ => None,
    };
    let light = match machine.state {
        MachineState::Online => Light::On,
        MachineState::Connecting | MachineState::Offline => Light::Off,
        _ => Light::Wait,
    };
    let retry = matches!(machine.state, MachineState::Offline | MachineState::Older | MachineState::Newer).then(|| {
        let id = machine.id.clone();
        let retry = move |app: &mut Snowkite, tx: &mut Tx| {
            send(app, &ClientMessage::MachineRetry { id: id.clone() }, tx);
        };
        Button::new(format!("{key}-retry"), words.retry).small().icon(icons::refresh()).on_press(retry).build(theme).description(machine.name.clone())
    });
    Tile {
        art: art(Drawn::Display, Some(&rows), machine.state != MachineState::Online, false, theme),
        name: machine.name.clone(),
        light,
        state: machine_state(app, machine),
        meta: about(theirs, count),
        note,
        more: Some(menu(&key, &machine.name, Of::Machine(machine.id.clone()), [words.rename, words.remove], theme)),
        below: retry,
        ghost: false,
        key,
    }
}

fn device(app: &Snowkite, device: &DeviceInfo, narrow: bool) -> Tile {
    let theme = &app.look.theme;
    let words = &t().settings.devices;
    let key = format!("device-{}", device.id);
    let computer = device.kind == DeviceKind::Computer;
    let about = match (computer, device.notifications) {
        (true, _) => words.drives_this,
        (_, true) => words.notifications_on,
        _ => words.notifications_off,
    };
    let never = device.last_address.is_empty();
    Tile {
        art: art(if computer { Drawn::Laptop } else { Drawn::Phone }, Some(&sessions(app, None).1), false, narrow, theme),
        name: device.name.clone(),
        light: Light::Off,
        state: if never { words.never.to_owned() } else { (words.seen)(&ago(&Words, (app.links.now - device.last_seen_at) as i64)) },
        meta: if never { about.to_owned() } else { format!("{about} · {}", device.last_address) },
        note: None,
        more: Some(menu(&key, &device.name, Of::Device(device.id.clone()), [words.rename, words.revoke], theme)),
        below: None,
        ghost: false,
        key,
    }
}

/// A dotted tile, for what is not linked yet.
fn ghost(key: &'static str, drawn: Drawn, [title, about, action]: [&str; 3], goal: Goal, theme: &Theme) -> Tile {
    let press = move |app: &mut Snowkite, tx: &mut Tx| link::open(app, Some(goal), tx);
    let button = Button::new(format!("{key}-link"), action).small().on_press(press).build(theme).label(format!("{title}: {action}"));
    Tile {
        key: key.to_owned(),
        art: art(drawn, None, false, false, theme),
        name: title.to_owned(),
        light: Light::Off,
        state: String::new(),
        meta: String::new(),
        note: Some(about.to_owned()),
        more: None,
        below: Some(button),
        ghost: true,
    }
}

/// This computer first, then the machines it drives and what is linked to it, then what is missing.
pub fn grid(app: &Snowkite, access: &AccessState, look: Look, cx: &Cx<Snowkite>) -> El {
    let theme = look.theme;
    let words = &t().settings.devices;
    let machines = super::machines(app);
    let devices = &app.links.devices.devices;
    let room = cx.layout_size("links-devices").map_or(TILE, |[width, _]| width) - 2.0 * look.side();
    let phone = devices.iter().all(|device| device.kind != DeviceKind::Mobile);
    let computer = machines.is_empty() && !super::on_device(app);
    let count = 1 + machines.len() + devices.len() + usize::from(phone) + usize::from(computer);
    let most = tile_rows(count, room).map_or(2, |rows| rows.into_iter().max().unwrap_or(1)) as f32;
    let narrow = (room + GAP) / most - GAP < NARROW;
    let mut tiles = vec![this_computer(app, access, narrow)];
    tiles.extend(machines.iter().map(|one| machine(app, one)));
    tiles.extend(devices.iter().map(|one| device(app, one, narrow)));
    if phone {
        let words = &words.ghosts.phone;
        tiles.push(ghost("ghost-phone", Drawn::Phone, [words.title, words.text, words.action], Goal::Phone, theme));
    }
    if computer {
        let words = &words.ghosts.computer;
        tiles.push(ghost("ghost-computer", Drawn::Display, [words.title, words.text, words.action], Goal::Drive, theme));
    }
    list("devices-list", words.yours, tiles, room, look)
}

/// Tiles one beside the other, as many as there is room for, those of a line as high as each other.
pub fn list(key: &str, name: &str, tiles: Vec<Tile>, room: f32, look: Look) -> El {
    let theme = look.theme;
    let list = col().key(key.to_owned()).w_full().pt(GAP).px(look.side()).gap(GAP).role("list").label(name.to_owned());
    let Some(rows) = tile_rows(tiles.len(), room) else {
        let laid = if tiles.len() == 1 { Laid::Alone(room) } else { Laid::Beside(room) };
        return list.children(tiles.into_iter().map(|tile| tile.build(laid, theme)));
    };
    let mut tiles = tiles.into_iter();
    list.children(rows.into_iter().map(|across| {
        let cells: Vec<El> = tiles.by_ref().take(across).map(|tile| col().grow(1.0).flex_basis(0.0).min_w(0.0).child(tile.build(Laid::Under, theme))).collect();
        row().w_full().gap(GAP).items_stretch().children(cells)
    }))
}

// ---- what a tile asks

/// Opens a question: the keyboard goes to the name, or to the button that does nothing.
pub fn ask(app: &mut Snowkite, asked: Asked, tx: &mut Tx) {
    if let Asked::Rename(of) = &asked {
        let Some(name) = name_of(app, of).map(str::to_owned) else { return };
        app.links.open.devices.name.replace_text(name);
    }
    tx.focus_when_shown(if matches!(asked, Asked::Rename(_)) { "device-name" } else { "device-ask-no" }, false);
    app.links.open.devices.asked = Some(asked);
}

/// None once it is gone.
fn name_of<'a>(app: &'a Snowkite, of: &Of) -> Option<&'a str> {
    match of {
        Of::Device(id) => app.links.devices.devices.iter().find(|device| device.id == *id).map(|device| device.name.as_str()),
        Of::Machine(id) => app.state.store.machine(id).map(|machine| machine.listed.name.as_str()),
    }
}

/// A question about what is gone has nothing left to ask.
pub fn follow(app: &mut Snowkite) {
    let gone = match &app.links.open.devices.asked {
        Some(Asked::Rename(of) | Asked::Remove(of)) => name_of(app, of).is_none(),
        Some(Asked::RemoveAll) => app.links.devices.devices.is_empty(),
        None => false,
    };
    if gone {
        app.links.open.devices.asked = None;
    }
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.links.open.devices.asked = None;
}

/// What could not leave is said, and the dialog stays.
fn done(app: &mut Snowkite, message: &ClientMessage, tx: &mut Tx) {
    if send(app, message, tx) {
        close(app, tx);
    }
}

fn save(app: &mut Snowkite, tx: &mut Tx) {
    let name = js::trim(&app.links.open.devices.name.text).to_owned();
    let Some(Asked::Rename(of)) = app.links.open.devices.asked.clone() else { return };
    if !name.is_empty() {
        let message = match of {
            Of::Device(id) => ClientMessage::DeviceRename { id, name },
            Of::Machine(id) => ClientMessage::MachineRename { id, name },
        };
        done(app, &message, tx);
    }
}

fn remove(app: &mut Snowkite, tx: &mut Tx) {
    let message = match app.links.open.devices.asked.clone() {
        Some(Asked::Remove(Of::Device(id))) => ClientMessage::DeviceRevoke { id },
        Some(Asked::Remove(Of::Machine(id))) => ClientMessage::MachineRemove { id },
        Some(Asked::RemoveAll) => ClientMessage::DeviceRevokeAll,
        _ => return,
    };
    done(app, &message, tx);
}

pub fn dialog(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let theme = &app.look.theme;
    let (words, machines) = (&t().settings.devices, &t().settings.machines);
    let asked = app.links.open.devices.asked.as_ref()?;
    let (title, action, said) = match asked {
        Asked::Rename(of) => {
            name_of(app, of)?;
            let name = &app.links.open.devices.name;
            let label = if matches!(of, Of::Machine(_)) { machines.name_label } else { words.name_label };
            let field = name_field("device-name", label, name, |app: &mut Snowkite| &mut app.links.open.devices.name).tall().on_submit(save);
            let above = text(label).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(theme.colors.text).a11y_hidden();
            let yes = Button::new("device-save", words.save).tone(Tone::Primary).disabled(js::trim(&name.text).is_empty()).on_press(save).build(theme);
            let body = col().w_full().gap(4.0).child(above).child(field.build(theme));
            return Some(
                Dialog::new("device-renaming", words.rename)
                    .child(body)
                    .actions([Button::new("device-cancel", words.cancel).tone(Tone::Quiet).on_press(close).build(theme), yes])
                    .on_close(close)
                    .build(theme, cx.window_size()),
            );
        }
        Asked::Remove(of @ Of::Device(_)) => ((words.revoke_ask)(name_of(app, of)?), words.revoke, vec![words.revoke_text.to_owned()]),
        Asked::Remove(of @ Of::Machine(id)) => {
            let name = name_of(app, of)?;
            // it is told while it can hear it; else it keeps this computer in its list until revoked there
            let deaf = app.state.store.machine(id).is_some_and(|machine| !matches!(machine.listed.state, MachineState::Online | MachineState::Revoked));
            let there = deaf.then(|| (machines.revoke_there)(name));
            ((machines.remove_ask)(name), machines.remove, [machines.remove_text.to_owned()].into_iter().chain(there).collect())
        }
        Asked::RemoveAll => ((words.revoke_all_ask)(app.links.devices.devices.len() as f64), words.revoke_all, vec![words.revoke_text.to_owned()]),
    };
    Some(removal(&title, action, &said, remove, close, theme, cx))
}

/// The question asked before what cannot be undone (`RemoveDialog`): the keyboard is put on "device-ask-no".
pub fn removal(title: &str, action: &str, said: &[String], remove: fn(&mut Snowkite, &mut Tx), close: fn(&mut Snowkite, &mut Tx), theme: &Theme, cx: &Cx<Snowkite>) -> El {
    let said = said.iter().map(|said| text(said.clone()).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(theme.colors.text_muted).wrap().w_full());
    let no = Button::new("device-ask-no", t().settings.devices.cancel).tone(Tone::Quiet).on_press(close).build(theme);
    let yes = Button::new("device-ask-yes", action).tone(Tone::Danger).on_press(remove).build(theme);
    let body = col().w_full().gap(8.0).children(said);
    Dialog::new("device-ask", title).child(body).actions([no, yes]).on_close(close).build(theme, cx.window_size())
}
