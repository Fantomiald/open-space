//! Settings > Devices (`src/command/DevicesPanel.tsx`), in two steps: how a phone or another computer reaches this one,
//! then linking one and the list of those linked. Last, what the phones may do and what their notifications say.
//!
//! The link behind the QR code is a secret good for one device and two minutes: it is written only when asked for, and
//! nothing of it stays once its time is over or its server gone.

use std::collections::BTreeSet;

use atrium_core::help::format::{Locale, ago};
use atrium_core::protocol::{AccessState, AccessWait, ClientMessage, DeviceInfo, DeviceKind, DevicePermissions, DeviceVia, DevicesState, PairingState, PushDetail};
use atrium_core::rules::js;
use atrium_core::state::list::labels::Words;
use atrium_core::state::store::scope::is_device;
use atrium_core::words::t;
use rune::time::LocalTime;
use rune::{Cx, El, LiveRegion, TextStyle, Tx, col, row, text};

use super::look::{BODY, Column, Look, copyable_below, name_field, slot};
use super::{Mode, line, mode, put, send};
use crate::kit::qr::qr_code;
use crate::kit::{Button, Choice, Tone, digits, segmented, switch};
use crate::screens::settings::main::look::{Row, heavier};
use crate::screens::settings::main::{self, draft};
use crate::theme::sizes;
use crate::{Atrium, icons};

const DETAILS: [PushDetail; 3] = [PushDetail::Discreet, PushDetail::Name, PushDetail::Full];
/// Of the QR code.
const CODE: f32 = 192.0;

#[derive(Clone, Copy, PartialEq)]
enum Notice {
    Missing,
    Full,
}

#[derive(Default)]
pub struct Open {
    notice: Option<Notice>,
    revoking_all: bool,
    /// the link is written: of this pairing alone
    link_shown: bool,
}

/// The access as it is to be shown: off as soon as it is not wanted, on its way until the server says more.
fn access(app: &Atrium) -> (bool, AccessState) {
    let wanted = draft(app).and_then(|all| all.phone_access).unwrap_or(false);
    let said = app.links.devices.access.get(DeviceVia::Tailscale.as_str());
    let state = match said {
        _ if !wanted => AccessState::Off,
        None | Some(AccessState::Off) => AccessState::Waiting { reason: AccessWait::Starting, detail: None },
        Some(state) => state.clone(),
    };
    (wanted, state)
}

fn is_ready(app: &Atrium) -> bool {
    matches!(access(app).1, AccessState::Ready { .. })
}

pub fn heard(app: &mut Atrium, state: DevicesState) {
    let before = app.links.devices.pairing.as_ref().map(|pairing| pairing.url.clone());
    if before != state.pairing.as_ref().map(|pairing| pairing.url.clone()) {
        app.links.open.devices.link_shown = false;
    }
    // a line whose device is gone says nothing any more
    let there: BTreeSet<String> = state.devices.iter().map(|device| key(&device.id)).collect();
    app.links.open.lines.retain(|id, _| !id.starts_with("device-") || there.contains(id));
    app.links.devices = state;
    app.links.now = super::clock();
    if app.links.open.devices.notice == Some(Notice::Missing) && is_ready(app) {
        app.links.open.devices.notice = None;
    }
}

/// Takes the pairing away once its time is over, whatever the server says of it: true when it just was.
pub fn ended(app: &mut Atrium, now: f64) -> bool {
    app.links.devices.pairing.take_if(|pairing| pairing.expires_at <= now).is_some()
}

fn key(id: &str) -> String {
    format!("device-{id}")
}

fn add(app: &mut Atrium, kind: DeviceKind, tx: &mut Tx) {
    let state = &app.links.devices;
    if state.devices.len() as u64 >= state.max {
        app.links.open.devices.notice = Some(Notice::Full);
    } else if !is_ready(app) {
        app.links.open.devices.notice = Some(Notice::Missing);
        tx.scroll_into_view("access");
        tx.focus_when_shown("access-toggle", false);
    } else {
        app.links.open.devices.notice = None;
        send(app, &ClientMessage::DeviceOffer { via: DeviceVia::Tailscale, kind }, tx);
    }
}

pub fn panel(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let look = Look::new(app, "links-devices", cx);
    let words = &t().settings.devices;
    let state = &app.links.devices;
    let c = &look.theme.colors;
    let open = &app.links.open.devices;
    let pairing = state.pairing.as_ref();
    let on_device = is_device(app.state.store.scope());
    let mut body = col().key("links-devices").w_full().role("region").label(t().settings.prefs.sections.devices);

    body = body.child(look.title(words.step1, true, Some("1"), None)).child(col().w_full().pt(8.0).child(look.card([access_card(app, look)])));
    body = body.child(look.title(words.step2, false, Some("2"), None));
    let tools = (!state.devices.is_empty()).then(|| {
        let all = (state.devices.len() > 1 && !open.revoking_all).then(|| {
            let ask = |app: &mut Atrium, tx: &mut Tx| {
                app.links.open.devices.revoking_all = true;
                tx.focus_when_shown("devices-all-no", false);
            };
            Button::new("devices-all", words.revoke_all).small().tone(Tone::Quiet).on_press(ask).build(look.theme)
        });
        let tools = row().w_full().min_h(24.0).flex_wrap().gap(8.0).justify_end().px(look.side()).children(all);
        tools.children(pairing.is_none().then(|| add_buttons(look, on_device, true)))
    });
    let notice = open.notice.filter(|_| pairing.is_none()).map(|notice| {
        let said = if notice == Notice::Full { (words.full)(state.max as f64) } else { words.missing_step.to_owned() };
        row().w_full().pt(8.0).px(look.side()).child(look.warning("devices-notice", &said, false))
    });
    let revoking = (open.revoking_all && !state.devices.is_empty()).then(|| {
        let go = |app: &mut Atrium, tx: &mut Tx| {
            if send(app, &ClientMessage::DeviceRevokeAll, tx) {
                app.links.open.devices.revoking_all = false;
            }
        };
        let yes = Button::new("devices-all-yes", words.revoke_all).small().tone(Tone::Danger).on_press(go);
        let no = Button::new("devices-all-no", words.cancel).small().on_press(|app: &mut Atrium, _: &mut Tx| app.links.open.devices.revoking_all = false);
        look.card([look.question("devices-all-ask", &(words.revoke_all_ask)(state.devices.len() as f64), yes, no)])
    });
    let linking = pairing.map(|pairing| look.card([pairing_card(app, pairing, look)]));
    body = body.child(slot(tools)).child(slot(notice)).child(slot(revoking)).child(slot(linking));
    body = body.child(look.card([if state.devices.is_empty() {
        look.empty(icons::phone(), words.empty_title, words.empty, pairing.is_none().then(|| add_buttons(look, on_device, false)))
    } else {
        list(app, look)
    }]));
    // the card of a computer being linked says it already
    let may = pairing.is_none_or(|pairing| pairing.kind != DeviceKind::Computer).then(|| look.kept(icons::lock(), words.may, c.text_muted));
    body = body.child(slot(may).pt(8.0)).child(slot(Some(look.kept(icons::phone(), words.expiry, c.text_muted))).pt(8.0));
    body = body.child(look.title(words.push_detail.title, false, None, None)).child(look.card([detail(app, look)]));
    if !on_device {
        body = body.child(look.title(words.permissions.title, false, None, None));
        body = body.child(row().w_full().pt(8.0).child(look.kept(icons::lock(), words.permissions.always, c.text_muted)));
        body = body.child(look.card(look.rows(permissions(app, look))));
    }
    body
}

/// A phone, or another computer; the latter from this computer only.
fn add_buttons(look: Look, on_device: bool, small: bool) -> El {
    let words = &t().settings.devices;
    let sized = |button: Button| if small { button.small() } else { button };
    let phone = Button::new("devices-add", words.add).icon(icons::plus()).on_press(|app: &mut Atrium, tx: &mut Tx| add(app, DeviceKind::Mobile, tx));
    let computer = Button::new("devices-add-computer", words.add_computer).icon(icons::machine()).on_press(|app: &mut Atrium, tx: &mut Tx| add(app, DeviceKind::Computer, tx));
    row().flex_wrap().gap(8.0).child(sized(phone).build(look.theme)).children((!on_device).then(|| sized(computer).build(look.theme)))
}

/// Tailscale: what it is, its button (never a switch shown on while it does not work), its state and what sets it right.
fn access_card(app: &Atrium, look: Look) -> El {
    let words = &t().settings.devices;
    let c = &look.theme.colors;
    let (on, state) = access(app);
    let name = text(words.tailscale.title).font(TextStyle::new(sizes::TEXT_MD, sizes::MEDIUM).lh(sizes::TEXT_MD * sizes::LEADING)).color(c.text);
    let hint = text(words.tailscale.hint).font(sizes::BODY.lh(sizes::TEXT_SM * 1.4)).color(c.text_muted).wrap().w_full();
    let toggle = Button::new("access-toggle", if on { words.turn_off } else { words.turn_on }).small().tone(if on { Tone::Quiet } else { Tone::Secondary });
    let toggle = toggle.on_press(move |app: &mut Atrium, tx: &mut Tx| main::change(app, tx, |all| all.phone_access = Some(!on)));
    let head = row().w_full().gap(16.0).items_center().child(col().grow(1.0).min_w(0.0).gap(4.0).child(name).child(hint)).child(toggle.build(look.theme));
    let card = col().key("access").w_full().py(16.0).px(look.side()).gap(12.0).items_start().role("article").label(words.tailscale.title).child(head);
    let said = |icon: El, ink, said: String, words_ink| {
        let line = look.told(icon, look.body(&said).color(words_ink), ink).key("access-state").label(said);
        line.role("status").live_region(LiveRegion::Polite)
    };
    let (reason, detail) = match state {
        AccessState::Ready { address } => {
            let line = row()
                .flex_wrap()
                .gap(4.0)
                .items_center()
                .child(look.body(words.ready))
                .child(text(address.clone()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().selectable(true));
            let line = look.told(icons::ready(), line, c.reply).key("access-state").label(format!("{} {address}", words.ready));
            return card.child(line.role("status").live_region(LiveRegion::Polite));
        }
        AccessState::Waiting { reason, detail } => (reason, detail),
        _ => return card.child(said(icons::off(), c.text_muted, words.off.to_owned(), c.text_muted)),
    };
    let starting = reason == AccessWait::Starting;
    let fix = match reason {
        AccessWait::NoTailscale => words.fixes.no_tailscale,
        AccessWait::SignedOut => words.fixes.signed_out,
        AccessWait::HttpsOff => words.fixes.https_off,
        AccessWait::Taken => words.fixes.taken,
        AccessWait::Failed => words.fixes.failed,
        _ => words.fixes.starting,
    };
    let fix = match fix {
        [before, site, after] => Some(look.linked(before, site, after, format!("https://{site}"))),
        [said] => Some(look.small(said)),
        _ => None,
    };
    let (icon, ink) = if starting { (icons::starting(), c.text_muted) } else { (icons::alert(), c.permission) };
    let why = words.reasons.get(reason.as_str()).unwrap_or(words.reasons.failed);
    let retry = |app: &mut Atrium, tx: &mut Tx| {
        send(app, &ClientMessage::AccessRetry, tx);
    };
    let detail = detail.filter(|detail| !detail.is_empty()).map(|detail| text((words.reason)(&detail)).font(sizes::SMALL.mono().lh(18.0)).color(c.text_muted).wrap_anywhere());
    card.child(said(icon, ink, (words.waiting)(why), c.text))
        .children(fix)
        .children(detail)
        .children((!starting).then(|| Button::new("access-retry", words.retry).small().icon(icons::refresh()).on_press(retry).build(look.theme)))
}

/// "418207" as shown: "418 207".
pub fn spaced(code: &str) -> String {
    let at = code.char_indices().nth(3).map_or(code.len(), |(at, _)| at);
    format!("{} {}", &code[..at], &code[at..])
}

/// The six digits to compare.
pub fn code(look: Look, digits_: &str) -> El {
    let spaced = spaced(digits_);
    let code =
        text(spaced.clone()).font(TextStyle { tracking: sizes::TEXT_XL * 0.08, ..TextStyle::new(sizes::TEXT_XL, sizes::REGULAR).mono().lh(sizes::TEXT_XL * sizes::LEADING) });
    digits(code.color(look.theme.colors.text)).role("status").label(spaced)
}

/// The QR code, or for a computer the address to copy, while nothing asked; then who asks, to refuse or allow.
fn pairing_card(app: &Atrium, pairing: &PairingState, look: Look) -> El {
    let words = &t().settings.devices;
    let c = &look.theme.colors;
    let computer = pairing.kind == DeviceKind::Computer;
    let seconds = ((pairing.expires_at - app.links.now) / 1000.0).ceil().max(0.0) as u64;
    let left = (words.expires_in)(&format!("{}:{:02}", seconds / 60, seconds % 60));
    let left = digits(text(left).font(sizes::SMALL.lh(18.0)).color(c.text_muted));
    let quit = |app: &mut Atrium, tx: &mut Tx| {
        send(app, &ClientMessage::DeviceOfferCancel, tx);
    };
    let cancel = Button::new("pairing-cancel", words.cancel).small().on_press(quit).build(look.theme);
    let steps = col().grow(1.0).flex_basis(224.0).min_w(0.0).gap(8.0).items_start();
    let card = row().key("pairing").w_full().padding(16.0).gap(16.0).items_center();
    let card = if look.phone { card.flex_wrap() } else { card };
    let Some(request) = &pairing.request else {
        if computer {
            let steps = steps.child(look.body(words.paste)).child(copyable_below(app, "pairing-copy", &pairing.url));
            return card.child(steps.child(look.body(words.may)).child(left).child(cancel));
        }
        let shown = app.links.open.devices.link_shown;
        let link = shown.then(|| col().key("pairing-shown").w_full().gap(4.0).child(look.body(words.or_open_link)).child(copyable_below(app, "pairing-copy", &pairing.url)));
        let show = Button::new("pairing-link", if shown { words.hide_link } else { words.show_link }).small().tone(Tone::Quiet);
        let show = show.on_press(move |app: &mut Atrium, _: &mut Tx| app.links.open.devices.link_shown = !shown).build(look.theme).expanded(shown);
        let code = qr_code(&pairing.url, words.qr_label, CODE, look.theme);
        return card
            .children(code)
            .child(steps.child(look.body(words.scan)).child(left).children(link).child(row().key("pairing-buttons").flex_wrap().gap(8.0).child(show).child(cancel)));
    };
    let asks = (words.asks)(&request.name);
    let steps = steps.child(look.body(&asks));
    let card = card.role("alert").label(asks).live_region(LiveRegion::Assertive);
    if request.approved {
        return card.child(steps.child(look.body(if computer { words.linking_computer } else { words.linking })));
    }
    let decide = |allow: bool| {
        let id = request.id.clone();
        move |app: &mut Atrium, tx: &mut Tx| {
            send(app, &ClientMessage::DeviceDecide { request_id: id.clone(), allow }, tx);
        }
    };
    let refuse = Button::new("pairing-refuse", words.refuse).small().tone(Tone::Danger).on_press(decide(false)).build(look.theme);
    let allow = Button::new("pairing-allow", words.allow).small().tone(Tone::Primary).on_press(decide(true)).build(look.theme);
    let steps = steps.children(computer.then(|| look.body(words.may))).child(look.body(if computer { words.compare_computer } else { words.compare }));
    card.child(steps.child(code(look, &request.code)).child(left).child(row().gap(8.0).child(refuse).child(allow)))
}

/// "12/15/2026", "15/12/2026" in French.
pub fn date(at: LocalTime, locale: Locale) -> String {
    let LocalTime { year, month, day, .. } = at;
    if locale == Locale::Fr { format!("{day:02}/{month:02}/{year}") } else { format!("{month}/{day}/{year}") }
}

/// The question or the field a line shows in place of its device.
fn acted(app: &Atrium, device: &DeviceInfo, look: Look) -> Option<El> {
    let words = &t().settings.devices;
    let id = key(&device.id);
    let back = {
        let id = id.clone();
        move |app: &mut Atrium, tx: &mut Tx| put(app, &id, Mode::Show, "", tx)
    };
    let no = Button::new(format!("{id}-no"), words.cancel).small().on_press(back);
    match mode(app, &id) {
        Mode::Show => None,
        Mode::Ask => {
            let revoked = device.id.clone();
            let revoke = move |app: &mut Atrium, tx: &mut Tx| {
                send(app, &ClientMessage::DeviceRevoke { id: revoked.clone() }, tx);
            };
            let yes = Button::new(format!("{id}-yes"), words.revoke).small().tone(Tone::Danger).on_press(revoke);
            Some(look.question(&id, &(words.revoke_ask)(&device.name), yes, no))
        }
        Mode::Rename => {
            let renamed = device.id.clone();
            let message = move |name| ClientMessage::DeviceRename { id: renamed.clone(), name };
            Some(renaming(app, &id, words.name_label, words.save, no, message, look).px(if look.narrow { 12.0 } else { 24.0 }).py(8.0))
        }
    }
}

/// The field of a new name, with its two buttons.
pub fn renaming(app: &Atrium, id: &str, label: &str, save: &str, no: Button, message: impl Fn(String) -> ClientMessage + Clone + 'static, look: Look) -> El {
    let Some(kept) = app.links.open.lines.get(id) else { return row() };
    let (of, done) = (id.to_owned(), id.to_owned());
    let go = move |app: &mut Atrium, tx: &mut Tx| {
        let name = js::trim(&line(app, &done).name.text).to_owned();
        if !name.is_empty() && send(app, &message(name), tx) {
            put(app, &done, Mode::Show, "", tx);
        }
    };
    let field = name_field(&format!("{id}-name"), label, &kept.name, move |app: &mut Atrium| &mut line(app, &of).name).on_submit(go.clone());
    let yes = Button::new(format!("{id}-save"), save).small().tone(Tone::Primary).disabled(js::trim(&kept.name.text).is_empty()).on_press(go);
    let field = row().grow(1.0).flex_basis(160.0).min_w(0.0).child(field.build(look.theme));
    row().key(id.to_owned()).w_full().flex_wrap().gap(8.0).items_center().child(field).child(row().gap(8.0).child(yes.build(look.theme)).child(no.build(look.theme)))
}

fn actions(device: &DeviceInfo, look: Look) -> El {
    let words = &t().settings.devices;
    let to = |mode: Mode| {
        let (id, name) = (key(&device.id), device.name.clone());
        move |app: &mut Atrium, tx: &mut Tx| put(app, &id, mode, &name, tx)
    };
    let id = key(&device.id);
    let named = |said: &str| format!("{said}: {}", device.name);
    let rename = Button::new(format!("{id}-rename"), words.rename).small().tone(Tone::Quiet).on_press(to(Mode::Rename)).build(look.theme).description(named(words.rename));
    let revoke = Button::new(format!("{id}-revoke"), words.revoke).small().tone(Tone::Quiet).on_press(to(Mode::Ask)).build(look.theme).description(named(words.revoke));
    row().child(rename).child(revoke)
}

fn list(app: &Atrium, look: Look) -> El {
    let words = &t().settings.devices;
    let c = &look.theme.colors;
    let columns = &words.columns;
    let muted = |said: String| text(said).font(BODY).color(c.text_muted).truncate().shrink();
    let kind = |device: &DeviceInfo| words.kinds.get(device.kind.as_str()).unwrap_or_default();
    let seen = |device: &DeviceInfo| if device.last_address.is_empty() { words.never.to_owned() } else { ago(&Words, (app.links.now - device.last_seen_at) as i64) };
    let added = |device: &DeviceInfo| date(LocalTime::at(device.created_at as i64), super::locale());
    let bell = |on: bool, size: El| {
        let icon = icons::sized(icons::bell(!on), sizes::ICON_MD).color(if on { c.reply } else { c.text_muted });
        row().gap(4.0).items_center().child(icon).child(size)
    };
    let name = |device: &DeviceInfo, weight: f32| {
        let name = text(device.name.clone()).font(heavier(BODY, weight)).color(c.text).truncate().shrink().help_when_truncated(device.name.clone());
        row().min_w(0.0).shrink().gap(12.0).items_center().child(name).child(text(kind(device)).font(sizes::SMALL).color(c.text_muted))
    };
    if !look.narrow {
        let all = [
            Column::share(columns.name, 1.0),
            Column::wide(columns.added, 104.0),
            Column::wide(columns.seen, 92.0),
            Column::wide(columns.address, 113.0),
            Column::wide(columns.notifications, 104.0),
            Column::actions(columns.actions, if super::locale() == Locale::Fr { 180.0 } else { 148.0 }),
        ];
        let rows = app.links.devices.devices.iter().map(|device| match acted(app, device, look) {
            Some(acted) => (key(&device.id), vec![acted]),
            None => {
                let notified = (device.kind != DeviceKind::Computer).then(|| {
                    let said = if device.notifications { words.notifications_on } else { words.notifications_off };
                    bell(device.notifications, text(said).font(BODY).color(if device.notifications { c.text } else { c.text_muted }))
                });
                let cells = vec![
                    name(device, sizes::REGULAR),
                    text(added(device)).font(BODY).color(c.text),
                    muted(seen(device)),
                    text(device.last_address.clone()).font(BODY.mono()).color(c.text_muted).truncate().shrink(),
                    notified.unwrap_or_else(row),
                    actions(device, look),
                ];
                (key(&device.id), cells)
            }
        });
        return look.table("devices-list", words.step2, &all, rows);
    }
    let small = |said: String| text(said).font(sizes::SMALL.lh(18.0)).color(c.text_muted);
    let rows = app.links.devices.devices.iter().map(|device| {
        if let Some(acted) = acted(app, device, look) {
            return (key(&device.id), acted);
        }
        let first = row().w_full().gap(8.0).items_center().child(row().grow(1.0).min_w(0.0).child(name(device, sizes::MEDIUM))).child(row().mr(-8.0).child(actions(device, look)));
        let mut parts = vec![small(format!("{} {}", columns.seen, seen(device))), small(format!("{} {}", columns.added, added(device)))];
        if !device.last_address.is_empty() {
            parts.push(small(device.last_address.clone()).font(sizes::SMALL.mono().lh(18.0)));
        }
        if device.notifications {
            parts.push(bell(true, small(words.notifications_on.to_owned())));
        }
        let dotted = parts.into_iter().enumerate().flat_map(|(at, part)| [(at > 0).then(|| small("·".to_owned()).a11y_hidden()), Some(part)]).flatten();
        let second = row().w_full().flex_wrap().gaps(4.0, 8.0).items_center().children(dotted);
        (key(&device.id), col().w_full().px(24.0).py(12.0).gap(8.0).role("listitem").child(first).child(second))
    });
    col().key("devices-list").w_full().role("list").label(words.step2).children(look.lines(rows))
}

fn detail(app: &Atrium, look: Look) -> El {
    let words = &t().settings.devices.push_detail;
    let now = draft(app).and_then(|all| all.push_detail.clone()).unwrap_or(PushDetail::Name);
    let choices = DETAILS.iter().map(|one| Choice::new(one.as_str(), words.options.get(one.as_str()).unwrap_or_default())).collect();
    let chosen = DETAILS.iter().position(|one| *one == now);
    let choice =
        segmented("push-detail", words.level, choices, chosen).on_choose(|app: &mut Atrium, at, tx| main::change(app, tx, |all| all.push_detail = Some(DETAILS[at].clone())));
    look.built(
        Row::new("device-push-detail", words.level)
            .hint(words.hint, look.theme)
            .hint(words.examples.get(now.as_str()).unwrap_or_default(), look.theme)
            .control(choice.build(look.theme)),
    )
}

/// What a settings file of before the permissions gives (`DEFAULT_DEVICE_PERMISSIONS`, shared/devices.ts).
fn notes_alone() -> DevicePermissions {
    DevicePermissions { notes: true, ..DevicePermissions::default() }
}

/// One switch for each thing the phones may do beyond the sessions.
fn permissions(app: &Atrium, look: Look) -> Vec<Row> {
    let words = &t().settings.devices.permissions;
    let now = draft(app).and_then(|all| all.device_permissions.clone()).unwrap_or_else(notes_alone);
    let one = |id: &str, title: &'static str, hint: &str, part: fn(&mut DevicePermissions) -> &mut bool| {
        let on = *part(&mut now.clone());
        let set = move |app: &mut Atrium, on: bool, tx: &mut Tx| {
            main::change(app, tx, |all| *part(all.device_permissions.get_or_insert_with(notes_alone)) = on);
        };
        Row::new(&format!("device-{id}"), title).hint(hint, look.theme).beside().control(switch(format!("may-{id}"), title, on).on_change(set).build(look.theme))
    };
    vec![
        one("notes", words.notes.title, words.notes.hint, |all| &mut all.notes),
        one("files", words.files.title, words.files.hint, |all| &mut all.files),
        one("branches", words.branches.title, words.branches.hint, |all| &mut all.branches),
        one("triggers", words.triggers.title, words.triggers.hint, |all| &mut all.triggers),
        one("preferences", words.preferences.title, words.preferences.hint, |all| &mut all.preferences),
        one("full", words.full.title, words.full.hint, |all| &mut all.full),
    ]
}
