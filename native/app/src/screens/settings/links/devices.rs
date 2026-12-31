//! Settings > Devices (`src/command/DevicesPanel.tsx`): one page for the phones and the computers ([`super::tiles`]), how
//! they reach this computer, what their notifications say and what the phones may do. Linking one is [`super::link`]'s.

use rune::{Cx, El, LiveRegion, TextEdit, Tx, col, row, text};
use snowkite_core::protocol::{AccessState, AccessWait, ClientMessage, DevicePermissions, DeviceVia, DevicesState, PushDetail};
use snowkite_core::words::t;

use super::look::Look;
use super::{Asked, link, on_device, send, tiles};
use crate::kit::{Button, Choice, Create, Tone, segmented, switch};
use crate::screens::settings::main::look::{Around, Row};
use crate::screens::settings::main::{self, draft};
use crate::theme::sizes;
use crate::{Snowkite, icons};

const DETAILS: [PushDetail; 3] = [PushDetail::Discreet, PushDetail::Name, PushDetail::Full];

#[derive(Default)]
pub struct Open {
    /// what the menu of a tile asks
    pub asked: Option<Asked>,
    /// the new name typed
    pub name: TextEdit,
}

/// The access as it is to be shown (`accessShown`, shared/access.ts): off as soon as it is not wanted, on its way until
/// the server says more.
pub fn access(app: &Snowkite) -> (bool, AccessState) {
    let wanted = draft(app).and_then(|all| all.phone_access).unwrap_or(false);
    let said = app.links.devices.access.get(DeviceVia::Tailscale.as_str());
    let state = match said {
        _ if !wanted => AccessState::Off,
        None | Some(AccessState::Off) => AccessState::Waiting { reason: AccessWait::Starting, detail: None },
        Some(state) => state.clone(),
    };
    (wanted, state)
}

pub fn heard(app: &mut Snowkite, state: DevicesState, tx: &mut Tx) {
    let link = |state: &DevicesState| state.pairing.as_ref().map(|pairing| pairing.url.clone());
    if link(&app.links.devices) != link(&state) {
        link::hide(app);
    }
    app.links.devices = state;
    app.links.now = super::clock();
    tiles::follow(app);
    link::devices_changed(app, tx);
}

/// Takes the pairing away once its time is over, whatever the server says of it: true when it just was.
pub fn ended(app: &mut Snowkite, now: f64) -> bool {
    app.links.devices.pairing.take_if(|pairing| pairing.expires_at <= now).is_some()
}

pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let look = Look::new(app, "links-devices", cx);
    let words = &t().settings.devices;
    let devices = &app.links.devices.devices;
    let (on, state) = access(app);

    let all = (devices.len() > 1).then(|| {
        let ask = |app: &mut Snowkite, tx: &mut Tx| tiles::ask(app, Asked::RemoveAll, tx);
        Button::new("devices-all", words.revoke_all).tone(Tone::Quiet).on_press(ask).build(look.theme)
    });
    let link = |app: &mut Snowkite, tx: &mut Tx| link::open(app, None, tx);
    // with none linked, the tiles say how
    let link = (!tiles::is_alone(app)).then(|| Create::new("devices-link", words.link).on_press(link, look.theme));
    let tools = row().gap(4.0).items_center().children(all).children(link);

    let toggle = Button::new("access-toggle", if on { words.turn_off } else { words.turn_on });
    let toggle = toggle.on_press(move |app: &mut Snowkite, tx: &mut Tx| main::change(app, tx, |all| all.phone_access = Some(!on)));
    let reached = Row::new("device-access", words.tailscale.title).hint(words.tailscale.hint, look.theme);
    let reached = reached.extra(row().w_full().pt(6.0).child(status("access", &state, look))).control(toggle.build(look.theme));

    let trusted = draft(app).and_then(|all| all.tailscale_trust).unwrap_or(false);
    let trust = &t().settings.prefs.rows.tailscale_trust;
    let set = |app: &mut Snowkite, on: bool, tx: &mut Tx| main::change(app, tx, |all| all.tailscale_trust = Some(on));
    let trust = Row::new("tailscaleTrust", trust.title)
        .hint(trust.hint, look.theme)
        .beside()
        .control(switch("tailscaleTrust-switch", trust.title, trusted).on_change(set).build(look.theme));

    let mut body = col().key("links-devices").w_full().role("region").label(t().settings.prefs.sections.devices);
    let yours = Around { action: Some(tools), note: (!devices.is_empty()).then(|| words.expiry.to_owned()), ..Around::default() };
    body = body.child(look.group("yours", words.yours, yours, tiles::grid(app, &state, look, cx)));
    body = body.child(look.group("access", words.access, Around::default(), look.card(look.rows([reached, trust]))));
    body = body.child(look.group("push", words.push_detail.title, Around::default(), look.card([detail(app, look)])));
    if !on_device(app) {
        body = body.child(look.group("permissions", words.permissions.title, Around::default(), look.card(look.rows(permissions(app, look)))));
    }
    body
}

/// Where the access is, and what sets it right (`src/command/AccessStatus.tsx`). `key`: its own, it is also in the window
/// that links.
pub fn status(key: &str, state: &AccessState, look: Look) -> El {
    let words = &t().settings.devices;
    let c = &look.theme.colors;
    let all = col().w_full().gap(8.0).items_start();
    let said = |line: El, said: String| line.key(format!("{key}-state")).role("status").label(said).live_region(LiveRegion::Polite);
    let (reason, detail) = match state {
        AccessState::Ready { address } => {
            let line = row().flex_wrap().gap(4.0).items_center().child(look.body(words.ready));
            let line = line.child(text(address.clone()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().selectable(true));
            return all.child(said(look.told(icons::ready(), line, c.reply), format!("{} {address}", words.ready)));
        }
        AccessState::Waiting { reason, detail } => (reason, detail.as_deref()),
        _ => return all.child(said(look.told(icons::off(), look.body(words.off).color(c.text_muted), c.text_muted), words.off.to_owned())),
    };
    let starting = *reason == AccessWait::Starting;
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
    let retry = |app: &mut Snowkite, tx: &mut Tx| {
        send(app, &ClientMessage::AccessRetry, tx);
    };
    let detail = detail.filter(|detail| !detail.is_empty());
    let detail = detail.map(|detail| text((words.reason)(detail)).font(sizes::SMALL.mono().lh(18.0)).color(c.text_muted).wrap_anywhere());
    let retry = (!starting).then(|| Button::new(format!("{key}-retry"), words.retry).icon(icons::refresh()).on_press(retry).build(look.theme));
    all.child(said(look.told(icon, look.body(why), ink), why.to_owned())).children(fix).children(detail).children(retry)
}

fn detail(app: &Snowkite, look: Look) -> El {
    let words = &t().settings.devices.push_detail;
    let now = draft(app).and_then(|all| all.push_detail.clone()).unwrap_or(PushDetail::Name);
    let choices = DETAILS.iter().map(|one| Choice::new(one.as_str(), words.options.get(one.as_str()).unwrap_or_default())).collect();
    let chosen = DETAILS.iter().position(|one| *one == now);
    let choice =
        segmented("push-detail", words.level, choices, chosen).on_choose(|app: &mut Snowkite, at, tx| main::change(app, tx, |all| all.push_detail = Some(DETAILS[at].clone())));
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
fn permissions(app: &Snowkite, look: Look) -> Vec<Row> {
    let words = &t().settings.devices.permissions;
    let now = draft(app).and_then(|all| all.device_permissions.clone()).unwrap_or_else(notes_alone);
    let one = |id: &str, title: &'static str, hint: &str, part: fn(&mut DevicePermissions) -> &mut bool| {
        let on = *part(&mut now.clone());
        let set = move |app: &mut Snowkite, on: bool, tx: &mut Tx| {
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
