//! The small window that links a phone or a computer (`src/command/LinkDialog.tsx`), in three steps: a phone scans a
//! code, another computer is given this one's address, or this one is given another's; then both sides show six digits.
//!
//! The address behind a code is a secret good for one device and two minutes: it is written only when asked for, and
//! nothing of it stays once its time is over or its server gone.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use rune::{Cursor, Cx, El, LiveRegion, Shadow, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{AccessState, ClientMessage, DeviceKind, DeviceVia, MachineLinking, MachineState, PairingState, Secret};
use snowkite_core::rules::js;
use snowkite_core::state::desk::{NewSessionDraft, ToastKind};
use snowkite_core::words::t;

use super::devices::{access, status};
use super::look::{Look, copyable_below};
use super::{on_device, send};
use crate::kit::qr::qr_code;
use crate::kit::{Button, Dialog, Field, Tone, digits};
use crate::screens::settings::main;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// `MAX_LINK`, server/src/web/messages/mod.rs: longer, the server drops it.
const MAX_LINK: usize = 500;
/// `MAX_MACHINES`, shared/machines.ts.
const MAX_MACHINES: usize = 1;
/// Of the QR code.
pub const CODE: f32 = 160.0;
/// The most a window can be for the code to be over its words.
pub const NARROW: f32 = 640.0;

/// What is linked: a phone, a computer this one drives, or one that drives this one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Phone,
    Drive,
    Share,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Offer {
    #[default]
    None,
    Asked,
    /// one was there: when it goes and nobody came, it is over
    Shown,
}

#[derive(Default)]
pub struct Open {
    shown: bool,
    goal: Option<Goal>,
    /// those linked before: one that is not among them has just been
    known: BTreeSet<String>,
    offer: Offer,
    /// the link is written: of this pairing alone
    link_shown: bool,
    address: TextEdit,
    /// a link was under way: one that ends with no machine and no reason is said
    waiting: bool,
    /// the server went in the middle: what it last said of a link no longer holds
    cut: bool,
    /// where the keyboard was last placed for
    step: Step,
}

#[cfg(test)]
impl Open {
    pub fn address(&self) -> &str {
        &self.address.text
    }
}

fn kind(goal: Goal) -> DeviceKind {
    if goal == Goal::Share { DeviceKind::Computer } else { DeviceKind::Mobile }
}

/// The offer under way, of the kind being linked.
fn mine(app: &Snowkite, goal: Goal) -> Option<&PairingState> {
    app.links.devices.pairing.as_ref().filter(|pairing| pairing.kind == kind(goal))
}

fn linking(app: &Snowkite) -> Option<&MachineLinking> {
    app.state.store.linking().filter(|_| !app.links.open.link.cut)
}

/// Why something cannot be linked now.
fn blocked(app: &Snowkite, goal: Goal) -> Option<String> {
    let state = &app.links.devices;
    if goal != Goal::Drive {
        return (state.max > 0 && state.devices.len() as u64 >= state.max).then(|| (t().settings.devices.full)(state.max as f64));
    }
    let linked: Vec<_> = super::machines(app).into_iter().filter(|machine| machine.state != MachineState::Revoked).collect();
    (linked.len() >= MAX_MACHINES).then(|| (t().settings.machines.one)(&linked[0].name))
}

/// Opens it on what is to be linked, or on the choice of it.
pub fn open(app: &mut Snowkite, goal: Option<Goal>, tx: &mut Tx) {
    // from a phone there is one thing to link; what cannot be linked now is said by the choice
    let goal = if on_device(app) { Some(Goal::Phone) } else { goal.filter(|goal| blocked(app, *goal).is_none()) };
    app.links.open.link = Open { shown: true, ..Open::default() };
    go(app, goal, tx);
}

/// The settings are opened on Devices with a link under way: its window is there again.
pub fn resume(app: &mut Snowkite, tx: &mut Tx) {
    let goal = match &app.links.devices.pairing {
        Some(pairing) => Some(if pairing.kind == DeviceKind::Computer { Goal::Share } else { Goal::Phone }),
        None => linking(app).filter(|linking| linking.error.is_none()).map(|_| Goal::Drive),
    };
    if let Some(goal) = goal {
        app.links.open.link = Open { shown: true, ..Open::default() };
        go(app, Some(goal), tx);
    }
}

fn go(app: &mut Snowkite, goal: Option<Goal>, tx: &mut Tx) {
    let known = match goal {
        Some(Goal::Drive) => app.state.store.machines().map(|machine| machine.listed.id.clone()).collect(),
        _ => app.links.devices.devices.iter().map(|device| device.id.clone()).collect(),
    };
    app.links.open.link = Open { shown: true, goal, known, ..Open::default() };
    machines_changed(app);
    devices_changed(app, tx);
    app.links.open.link.step = step(app);
    focus(app, tx);
}

/// The keyboard goes to what the step shown is about: what had it may be gone.
fn focus(app: &Snowkite, tx: &mut Tx) {
    let open = &app.links.open.link;
    let first = match open.goal {
        None => (0..3).map(|at| [Goal::Phone, Goal::Drive, Goal::Share][at]).find(|goal| blocked(app, *goal).is_none()).map(choice_key),
        Some(Goal::Drive) if added(app, Goal::Drive).is_some() => Some("link-start"),
        Some(Goal::Drive) => Some("machine-address"),
        Some(goal) if added(app, goal).is_some() => Some("link-finish"),
        Some(goal) => match (access(app).1, mine(app, goal).and_then(|mine| mine.request.as_ref())) {
            (AccessState::Off, _) => Some("link-turn-on"),
            // never on the button that lets it in
            (_, Some(request)) if !request.approved => Some("pairing-refuse"),
            _ => Some("link-back"),
        },
    };
    if let Some(first) = first {
        tx.focus_when_shown(first, false);
    }
}

/// The name of what has just been linked, and its id.
fn added(app: &Snowkite, goal: Goal) -> Option<(String, String)> {
    let known = &app.links.open.link.known;
    if goal == Goal::Drive {
        let found = super::machines(app).into_iter().find(|machine| !known.contains(&machine.id))?;
        return linking(app).is_none().then(|| (found.name.clone(), found.id.clone()));
    }
    let found = app.links.devices.devices.iter().find(|device| device.kind == kind(goal) && !known.contains(&device.id))?;
    mine(app, goal).is_none().then(|| (found.name.clone(), found.id.clone()))
}

/// The server said how the devices are: the code is asked for as soon as the access works, once.
pub fn devices_changed(app: &mut Snowkite, tx: &mut Tx) {
    let Some(goal) = app.links.open.link.goal.filter(|goal| app.links.open.link.shown && *goal != Goal::Drive) else { return };
    if mine(app, goal).is_some() {
        app.links.open.link.offer = Offer::Shown;
    } else if app.links.open.link.offer == Offer::None && matches!(access(app).1, AccessState::Ready { .. }) {
        let offer = ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind: kind(goal) };
        if send(app, &offer, tx) {
            app.links.open.link.offer = Offer::Asked;
        }
    }
}

/// Another offer, or none: its link is hidden again.
pub fn hide(app: &mut Snowkite) {
    app.links.open.link.link_shown = false;
}

pub fn machines_heard(app: &mut Snowkite) {
    app.links.open.link.cut = false;
}

pub fn machines_changed(app: &mut Snowkite) {
    let Some(under_way) = linking(app).map(|linking| linking.error.is_none()) else {
        if app.links.open.link.goal == Some(Goal::Drive) && added(app, Goal::Drive).is_some() {
            // the address was good once: nothing of it is kept
            app.links.open.link.address = TextEdit::default();
        }
        return;
    };
    app.links.open.link.waiting = under_way;
}

/// The server is gone, and with it the offer it made and the link it was making: both are said to be over.
pub fn server_gone(app: &mut Snowkite) {
    let open = &mut app.links.open.link;
    open.cut = true;
    if open.offer == Offer::Asked {
        open.offer = Offer::Shown;
    }
}

/// What is shown, for the keyboard to follow: it moves only when this changes.
#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Under,
    TurnOn,
    Decide,
    Linked,
}

fn step(app: &Snowkite) -> Step {
    let Some(goal) = app.links.open.link.goal else { return Step::Under };
    if added(app, goal).is_some() {
        Step::Linked
    } else if goal == Goal::Drive {
        Step::Under
    } else if access(app).1 == AccessState::Off {
        Step::TurnOn
    } else if mine(app, goal).is_some_and(|mine| mine.request.is_some()) {
        Step::Decide
    } else {
        Step::Under
    }
}

/// Something was heard: another step has the keyboard.
pub fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let step = step(app);
    if app.links.open.link.shown && step != app.links.open.link.step {
        app.links.open.link.step = step;
        focus(app, tx);
    }
}

/// What is under way is called off, but a device already let in.
fn stop(app: &mut Snowkite, tx: &mut Tx) {
    if app.links.devices.pairing.as_ref().is_some_and(|pairing| pairing.request.as_ref().is_none_or(|request| !request.approved)) {
        send(app, &ClientMessage::DeviceOfferCancel, tx);
    }
    if linking(app).is_some() {
        send(app, &ClientMessage::MachineLinkCancel, tx);
    }
}

fn close(app: &mut Snowkite, _: &mut Tx) {
    app.links.open.link = Open::default();
}

pub fn dialog(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let open = &app.links.open.link;
    if !open.shown {
        return None;
    }
    let words = &t().settings.devices;
    let look = Look { theme: &app.look.theme, phone: false, narrow: cx.window_width() <= NARROW };
    let title = match open.goal {
        None => words.link,
        Some(Goal::Phone) => words.goals.phone.title,
        Some(Goal::Drive) => words.goals.drive.title,
        Some(Goal::Share) => words.goals.share.title,
    };
    let quit = |app: &mut Snowkite, tx: &mut Tx| {
        stop(app, tx);
        close(app, tx);
    };
    let dialog = Dialog::new("link", title).on_close(quit);
    let done = open.goal.and_then(|goal| Some((goal, added(app, goal)?)));
    let (body, actions) = match (open.goal, done) {
        (_, Some((goal, (name, id)))) => linked(goal, &name, id, look),
        (None, _) => (choices(app, look), vec![]),
        (Some(Goal::Drive), _) => drive(app, look),
        (Some(goal), _) => offer(app, goal, look),
    };
    Some(dialog.child(body).actions(actions).build(look.theme, cx.window_size()))
}

fn choice_key(goal: Goal) -> &'static str {
    match goal {
        Goal::Phone => "link-phone",
        Goal::Drive => "link-drive",
        Goal::Share => "link-share",
    }
}

/// One thing to choose: its tile, its name, what it is about.
pub fn choice(key: &str, tile: El, title: &'static str, about: &str, off: bool, look: Look, press: impl Fn(&mut Snowkite, &mut Tx) + 'static) -> El {
    let c = &look.theme.colors;
    let said = col().grow(1.0).min_w(0.0).gap(2.0).child(text(title).font(sizes::STRONG).color(c.text).wrap());
    let said = said.child(text(about.to_owned()).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.4)).color(c.text_muted).wrap()).a11y_hidden();
    let body = row().key(key.to_owned()).w_full().padding(12.0).gap(14.0).items_center().radius(sizes::RADIUS_MD).focus_ring(2.0, -2.0, c.focus);
    let body = if off { body.opacity(0.55) } else { body.hover_fill(c.tint_2).cursor(Cursor::Pointer) };
    let body = body.child(tile).child(said).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_muted));
    headless::Button::new(body).label(title).description(about.to_owned()).disabled(off).on_press(press).build()
}

fn choices(app: &Snowkite, look: Look) -> El {
    let words = &t().settings.devices.goals;
    let c = &look.theme.colors;
    let one = |goal: Goal, icon: El, title: &'static str, about: &'static str| {
        let blocked = blocked(app, goal);
        let off = blocked.is_some();
        let tile = el().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.node).border(1.0, c.tint_2).child(icons::sized(icon, sizes::ICON_LG).color(c.text_secondary));
        choice(choice_key(goal), tile, title, &blocked.unwrap_or_else(|| about.to_owned()), off, look, move |app, tx| go(app, Some(goal), tx))
    };
    col()
        .key("link-goals")
        .mx(-8.0)
        .gap(2.0)
        .child(one(Goal::Phone, icons::phone(), words.phone.title, words.phone.text))
        .child(one(Goal::Drive, icons::machine(), words.drive.title, words.drive.text))
        .child(one(Goal::Share, icons::desk(), words.share.title, words.share.text))
}

/// The steps one under the other, on a line; only those under way have their content.
pub fn steps(under_way: RangeInclusive<usize>, all: [(&str, Vec<El>); 3], look: Look) -> El {
    let c = &look.theme.colors;
    let list = col().key("link-steps").w_full().pt(4.0).role("list");
    list.children(all.into_iter().enumerate().map(|(at, (title, inside))| {
        let number = at + 1;
        let (done, current) = (number < *under_way.start(), under_way.contains(&number));
        let figure = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM);
        let circle = row().size(24.0, 24.0).center().radius(12.0).a11y_hidden();
        let circle = if done {
            circle.fill(c.reply.alpha(0.16)).child(icons::sized(icons::check(), sizes::ICON_XS).color(c.reply))
        } else if current {
            circle.fill(c.text).child(text(number.to_string()).font(figure).color(c.work))
        } else {
            circle.border(1.0, c.tint_4).child(text(number.to_string()).font(figure).color(c.text_muted))
        };
        let last = number == 3;
        let line = (!last).then(|| el().pin(Some(12.0), Some(28.0), None, Some(4.0)).w(1.0).fill(c.tint_3));
        let font = TextStyle::new(sizes::TEXT_SM, if current { sizes::SEMIBOLD } else { sizes::MEDIUM }).lh(sizes::TEXT_SM * 1.4);
        let head = text(title.to_owned()).font(font).color(if current { c.text } else { c.text_muted }).wrap();
        let body = col().grow(1.0).min_w(0.0).pt(3.0).pb(if last { 4.0 } else { 20.0 }).gap(10.0).items_start().child(head);
        let step = row().key(format!("link-step-{number}")).w_full().gap(12.0).items_stretch().children(line).child(col().child(circle));
        let step = step.child(if current { body.children(inside) } else { body }).role("listitem").label(title.to_owned());
        if current { step.current(rune::Current::Step) } else { step }
    }))
}

pub fn waits(words: &str, look: Look) -> El {
    let ink = look.theme.colors.text_muted;
    look.told(icons::starting(), look.small(words), ink).key("link-waits").role("status").label(words.to_owned()).live_region(LiveRegion::Polite)
}

/// "418207" as shown: "418 207".
fn spaced(code: &str) -> String {
    let at = code.char_indices().nth(3).map_or(code.len(), |(at, _)| at);
    format!("{} {}", &code[..at], &code[at..])
}

/// The six digits to compare, in two tiles.
fn code(code: &str, look: Look) -> El {
    let c = &look.theme.colors;
    let said = spaced(code);
    let size = if look.narrow { 24.0 } else { 28.0 };
    let font = TextStyle { tracking: size * 0.14, ..TextStyle::new(size, sizes::MEDIUM).mono().lh(size * 1.2) };
    let half = |part: &str| {
        let part = digits(text(part.to_owned()).font(font).color(c.text)).a11y_hidden();
        row().pl(14.0 + size * 0.14).pr(14.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.canvas).border(1.0, c.tint_3).child(part)
    };
    row().key("link-code").gap(8.0).children(said.split(' ').map(half)).role("status").label(said.clone()).live_region(LiveRegion::Polite)
}

fn back(app: &Snowkite, look: Look) -> Option<El> {
    let back = |app: &mut Snowkite, tx: &mut Tx| {
        stop(app, tx);
        go(app, None, tx);
    };
    let button = Button::new("link-back", t().settings.devices.back).icon(icons::back()).tone(Tone::Quiet).on_press(back).build(look.theme);
    // alone on its left, where what goes on is on the right
    (!on_device(app)).then(|| row().grow(1.0).child(button))
}

/// "1:59".
fn countdown(ms: f64) -> String {
    let seconds = (ms / 1000.0).ceil().max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// A phone scans the code, or another computer is given the address; then who asks is let in or not.
fn offer(app: &Snowkite, goal: Goal, look: Look) -> (El, Vec<El>) {
    let words = &t().settings.devices;
    let c = &look.theme.colors;
    let open = &app.links.open.link;
    let state = access(app).1;
    let mine = mine(app, goal);
    let request = mine.and_then(|mine| mine.request.as_ref());
    let now = match (&state, request) {
        (AccessState::Ready { .. }, None) => 2,
        (AccessState::Ready { .. }, Some(_)) => 3,
        _ => 1,
    };
    let left = || mine.map(|mine| digits(look.small(&(words.expires_in)(&countdown(mine.expires_at - app.links.now)))));

    let mut first = vec![look.small(words.tailscale.hint).mt(-6.0)];
    if state == AccessState::Off {
        let on = |app: &mut Snowkite, tx: &mut Tx| main::change(app, tx, |all| all.phone_access = Some(true));
        first.push(Button::new("link-turn-on", words.turn_on).tone(Tone::Primary).on_press(on).build(look.theme).autofocus());
    } else {
        first.push(status("link-access", &state, look));
    }

    let mut second = vec![];
    match mine {
        None if open.offer == Offer::Shown => {
            second.push(look.warning("link-ended", words.ended, true));
            let again = |app: &mut Snowkite, tx: &mut Tx| {
                app.links.open.link.offer = Offer::None;
                devices_changed(app, tx);
                focus(app, tx);
            };
            second.push(Button::new("link-again", words.new_code).tone(Tone::Primary).on_press(again).build(look.theme));
        }
        None => second.push(waits(words.preparing, look)),
        Some(mine) if goal == Goal::Phone => {
            let show = (!open.link_shown).then(|| {
                let show = |app: &mut Snowkite, tx: &mut Tx| {
                    app.links.open.link.link_shown = true;
                    tx.focus_when_shown("pairing-copy", false);
                };
                Button::new("pairing-link", words.show_link).small().on_press(show).build(look.theme)
            });
            let said = col().grow(1.0).min_w(0.0).gap(10.0).items_start().child(look.small(words.scan)).children(left()).children(show);
            let scan = if look.narrow { col().items_start() } else { row().items_center() };
            second.push(scan.key("pairing").w_full().gap(20.0).children(qr_code(&mine.url, words.qr_label, CODE, look.theme)).child(said));
            second.extend(open.link_shown.then(|| copyable_below(app, "pairing-copy", &mine.url)));
        }
        Some(mine) => {
            second.push(look.small(words.paste));
            second.push(copyable_below(app, "pairing-copy", &mine.url));
            second.extend(left());
            second.push(look.told(icons::lock(), look.small(words.may), c.text_muted));
        }
    }

    let mut third = vec![];
    if let Some(request) = request {
        third.push(look.small(&(words.asks)(&request.name)).role("status").live_region(LiveRegion::Assertive));
        third.push(code(&request.code, look));
        third.extend(if request.approved { Some(waits(words.connecting, look)) } else { left() });
    }

    let title = if goal == Goal::Phone { words.steps.scan } else { words.steps.paste };
    let body = steps(now..=now, [(words.steps.access, first), (title, second), (words.steps.compare, third)], look);
    let Some(request) = request else { return (body, back(app, look).into_iter().collect()) };
    if request.approved {
        return (body, vec![]);
    }
    let decide = |allow: bool| {
        let id = request.id.clone();
        move |app: &mut Snowkite, tx: &mut Tx| {
            send(app, &ClientMessage::DeviceDecide { request_id: id.clone(), allow }, tx);
        }
    };
    let refuse = Button::new("pairing-refuse", words.refuse).on_press(decide(false)).build(look.theme);
    let allow = Button::new("pairing-allow", words.allow).tone(Tone::Primary).on_press(decide(true)).build(look.theme);
    (body, vec![refuse, allow])
}

/// The address of the other computer, then the digits to compare; why it did not work stays under it, the address in it.
fn drive(app: &Snowkite, look: Look) -> (El, Vec<El>) {
    let words = &t().settings.machines;
    let open = &app.links.open.link;
    let linking = linking(app);
    let running = linking.is_some_and(|linking| linking.error.is_none());
    let digits = linking.filter(|_| running).and_then(|linking| linking.code.as_ref());
    let now = if digits.is_some() { 3 } else { 2 };
    let problem = linking.and_then(|linking| linking.error.clone()).or_else(|| (open.waiting && linking.is_none()).then(|| words.stopped.to_owned()));

    let field = Field::new("machine-address", words.address, &open.address).placeholder("https://name.ts.net/computer#…").disabled(running).tall();
    let field = field.on_edit(|app: &mut Snowkite| &mut app.links.open.link.address).on_submit(submit);
    let mut second = vec![field.build(look.theme)];
    second.extend(running.then(|| waits(words.reaching, look)));
    second.extend(problem.map(|problem| look.warning("machine-problem", &problem, true)));
    let mut third = vec![look.small(words.compare).mt(-6.0)];
    third.extend(digits.map(|digits| code(digits, look)));
    third.push(waits(words.allow_there, look));

    let next = Button::new("machine-link", words.next).tone(Tone::Primary).disabled(js::trim(&open.address.text).is_empty() || running).on_press(submit);
    let actions = back(app, look).into_iter().chain((now == 2).then(|| next.build(look.theme))).collect();
    // how the address is shown there stays readable until it is here
    let under_way = if now == 2 { 1..=2 } else { 3..=3 };
    (steps(under_way, [(words.steps.open, vec![there(look.theme)]), (words.steps.paste, second), (words.steps.compare, third)], look), actions)
}

/// Where the other computer shows its address.
fn there(theme: &Theme) -> El {
    let words = &t().settings.machines;
    let command = "~/snowkite/current/snowkite-server machine link";
    let said = format!("{}\n{} {command}", words.how, words.no_screen);
    let from = said.len() - command.len();
    let span = Span::new(from, said.len()).mono();
    rich(said, vec![span]).font(sizes::SMALL.lh(18.0)).color(theme.colors.text_muted).wrap().w_full()
}

fn submit(app: &mut Snowkite, tx: &mut Tx) {
    if linking(app).is_some_and(|linking| linking.error.is_none()) {
        return;
    }
    let address = js::trim(&app.links.open.link.address.text).to_owned();
    if js::len(&address) > MAX_LINK {
        app.act(tx, |desk| desk.toast(ToastKind::Error, &(t().common.notices.too_long)(MAX_LINK as f64)));
    } else if !address.is_empty() {
        send(app, &ClientMessage::MachineLink { address: Secret(address) }, tx);
    }
}

/// It is there: what can be done with it now.
fn linked(goal: Goal, name: &str, id: String, look: Look) -> (El, Vec<El>) {
    let words = &t().settings.devices;
    let about = match goal {
        Goal::Phone => words.goals.phone.done,
        Goal::Drive => words.goals.drive.done,
        Goal::Share => words.goals.share.done,
    };
    let body = done(&(words.linked)(name), about, look);
    let finish = Button::new("link-finish", words.finish).on_press(close);
    if goal != Goal::Drive {
        return (body, vec![finish.tone(Tone::Primary).build(look.theme)]);
    }
    let start = move |app: &mut Snowkite, tx: &mut Tx| {
        close(app, tx);
        let draft = NewSessionDraft { machine: Some(id.clone()), ..NewSessionDraft::default() };
        app.act(tx, |desk| {
            desk.open_settings(false, None, None);
            desk.open_new_session(Some(draft));
        });
    };
    let start = Button::new("link-start", t().settings.machines.start).tone(Tone::Primary).on_press(start);
    (body, vec![finish.tone(Tone::Quiet).build(look.theme), start.build(look.theme)])
}

/// A check, and what is linked under it.
pub fn done(title: &str, about: &str, look: Look) -> El {
    let c = &look.theme.colors;
    let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 6.0, color: c.reply.alpha(0.06), inset: false };
    let check = row().size(48.0, 48.0).center().mb(8.0).radius(24.0).fill(c.reply.alpha(0.14)).box_shadow(halo).child(icons::sized(icons::check(), sizes::ICON_LG).color(c.reply));
    let said = text(about.to_owned()).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().align(rune::Align::Center).max_w(352.0);
    let body = col().key("link-done").w_full().px(16.0).pt(24.0).pb(16.0).gap(6.0).items_center().child(check);
    let body = body.child(text(title.to_owned()).font(sizes::HEADING).color(c.text).wrap().align(rune::Align::Center)).child(said);
    body.role("status").label(title.to_owned()).live_region(LiveRegion::Polite)
}
