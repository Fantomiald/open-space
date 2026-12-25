//! Settings > Machines (`src/command/MachinesPanel.tsx`): the other computers this one drives. One is added by pasting the
//! address it printed, then comparing the digits both sides show.

use atrium_core::help::format::Locale;
use atrium_core::protocol::{ClientMessage, Machine, MachineLinking, MachineState, Secret, TimeFormat};
use atrium_core::rules::js;
use atrium_core::state::desk::ToastKind;
use atrium_core::words::t;
use rune::time::LocalTime;
use rune::{Cx, El, LiveRegion, TextEdit, Tx, col, row, text};

use super::devices::{code, renaming};
use super::look::{Look, slot};
use super::{Mode, clock, locale, mode, put, send, version};
use crate::kit::{Button, Field, Tone};
use crate::screens::settings::main::look::Row;
use crate::theme::sizes;
use crate::{Atrium, icons};

/// `MAX_LINK`, server/messages.ts: longer, the server drops it.
const MAX_LINK: usize = 500;

#[derive(Default)]
pub struct Open {
    address: TextEdit,
    /// a link was under way: one that ends with no machine and no reason is said
    waiting: bool,
}

#[cfg(test)]
impl Open {
    pub fn address(&self) -> &str {
        &self.address.text
    }
}

fn key(id: &str) -> String {
    format!("machine-{id}")
}

/// One that no longer knows this computer leaves its place to the next.
fn is_linked(app: &Atrium) -> bool {
    app.state.store.machines().any(|machine| machine.listed.state != MachineState::Revoked)
}

pub fn changed(app: &mut Atrium) {
    let there: Vec<String> = app.state.store.machines().map(|machine| key(&machine.listed.id)).collect();
    app.links.open.lines.retain(|id, _| !id.starts_with("machine-") || there.contains(id));
    let linking = app.state.store.linking().map(|linking| linking.error.is_none());
    if let Some(under_way) = linking {
        app.links.open.machines.waiting = under_way;
    } else if is_linked(app) {
        // the address was good once: nothing of it is kept
        app.links.open.machines = Open::default();
    }
}

pub fn panel(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let look = Look::new(app, "links-machines", cx);
    let words = &t().settings.machines;
    let mut machines: Vec<&Machine> = app.state.store.machines().map(|machine| &machine.listed).collect();
    machines.sort_by_key(|machine| app.links.machines.iter().position(|id| *id == machine.id));
    let linking = app.state.store.linking();
    let body = col().key("links-machines").w_full().role("region").label(t().settings.prefs.sections.machines);
    let body = body.child(slot((!machines.is_empty()).then(|| look.card(look.lines(machines.iter().map(|machine| (key(&machine.id), one(app, machine, look))))))));
    if is_linked(app) && linking.is_none() {
        let linked = (words.one)(machines.first().map_or("", |machine| &machine.name));
        return body.child(row().w_full().pt(8.0).child(look.kept(icons::machine(), &linked, look.theme.colors.text_muted)));
    }
    body.child(look.card([adding(app, linking, look)]))
}

/// The field for the address, then the digits to compare; why it did not work stays under the field, the address in it.
fn adding(app: &Atrium, linking: Option<&MachineLinking>, look: Look) -> El {
    let words = &t().settings.machines;
    let c = &look.theme.colors;
    if let Some(linking) = linking.filter(|linking| linking.error.is_none()) {
        let quit = |app: &mut Atrium, tx: &mut Tx| {
            if send(app, &ClientMessage::MachineLinkCancel, tx) {
                app.links.open.machines.waiting = false;
            }
        };
        let said = if linking.code.is_some() { words.compare } else { words.reaching };
        let card = col().key("machine-linking").w_full().padding(16.0).gap(8.0).items_start().role("alert").label(said).live_region(LiveRegion::Assertive);
        let card = card.child(look.body(said)).children(linking.code.as_ref().map(|digits| code(look, digits)));
        return card.child(Button::new("machine-cancel", words.cancel).small().on_press(quit).build(look.theme));
    }
    let open = &app.links.open.machines;
    let problem = linking.and_then(|linking| linking.error.clone()).or_else(|| open.waiting.then(|| words.stopped.to_owned()));
    let submit = |app: &mut Atrium, tx: &mut Tx| {
        let address = js::trim(&app.links.open.machines.address.text).to_owned();
        if js::len(&address) > MAX_LINK {
            app.act(tx, |desk| desk.toast(ToastKind::Error, &(t().common.notices.too_long)(MAX_LINK as f64)));
        } else if !address.is_empty() {
            send(app, &ClientMessage::MachineLink { address: Secret(address) }, tx);
        }
    };
    let field = Field::new("machine-address", words.add, &open.address)
        .placeholder("https://name.ts.net/computer#…")
        .on_edit(|app: &mut Atrium| &mut app.links.open.machines.address)
        .on_submit(submit);
    let link = Button::new("machine-link", words.link).icon(icons::plus()).tone(Tone::Primary).disabled(js::trim(&open.address.text).is_empty()).on_press(submit);
    let line = row().w_full().flex_wrap().gap(8.0).child(row().grow(1.0).flex_basis(256.0).min_w(0.0).child(field.build(look.theme))).child(link.build(look.theme));
    let form = look.inside().child(look.body(words.add).color(c.text)).child(look.small(words.how)).child(line);
    form.children(problem.map(|problem| look.warning("machine-problem", &problem, true)))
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

/// Where a machine stands: its version and since when it is away; for two versions that differ, which side to update.
fn state_text(app: &Atrium, machine: &Machine) -> String {
    let words = &t().settings.machines;
    let theirs = machine.version.as_deref();
    let said = match machine.state {
        MachineState::Older => return (words.older)(theirs, version()),
        MachineState::Newer => return (words.newer)(theirs, version()),
        MachineState::Connecting => return words.states.connecting.to_owned(),
        MachineState::Revoked => return words.states.revoked.to_owned(),
        MachineState::Offline => match machine.seen_at {
            Some(at) => {
                let format = app.state.store.preferences().and_then(|all| all.time_format.clone()).unwrap_or_default();
                (words.offline_since)(&last_there(LocalTime::at(at as i64), LocalTime::at(clock() as i64), locale(), &format))
            }
            None => words.states.offline.to_owned(),
        },
        _ => words.states.get(machine.state.as_str()).unwrap_or_default().to_owned(),
    };
    theirs.map_or(said.clone(), |theirs| format!("{said} · Atrium {theirs}"))
}

fn one(app: &Atrium, machine: &Machine, look: Look) -> El {
    let words = &t().settings.machines;
    let c = &look.theme.colors;
    let id = key(&machine.id);
    let shut = matches!(machine.state, MachineState::Older | MachineState::Newer | MachineState::Revoked);
    let (icon, ink) = match machine.state {
        MachineState::Online => (icons::ready(), c.reply),
        MachineState::Connecting => (icons::starting(), c.text),
        MachineState::Offline => (icons::server_off(), c.text),
        _ => (icons::alert(), c.permission),
    };
    let said = state_text(app, machine);
    let state = look.told(icon, look.body(&said).color(if shut { c.permission } else { c.text }), ink);
    let state = state.key(format!("{id}-state")).role("status").label(said).live_region(LiveRegion::Polite);
    let address = text(machine.address.clone().unwrap_or_default()).font(sizes::SMALL.mono().lh(18.0)).color(c.text_muted).wrap_anywhere();
    let address = row().child(row().px(4.0).radius(sizes::RADIUS_SM).fill(c.canvas).shrink().min_w(0.0).child(address));
    let line = Row::new(&id, &machine.name).extra(address).extra(row().w_full().pt(6.0).child(state));

    let to = |mode: Mode| {
        let (id, name) = (id.clone(), machine.name.clone());
        move |app: &mut Atrium, tx: &mut Tx| put(app, &id, mode, &name, tx)
    };
    let no = || Button::new(format!("{id}-no"), words.cancel).small().on_press(to(Mode::Show));
    look.built(match mode(app, &id) {
        Mode::Ask => {
            let removed = machine.id.clone();
            let remove = move |app: &mut Atrium, tx: &mut Tx| {
                send(app, &ClientMessage::MachineRemove { id: removed.clone() }, tx);
            };
            let yes = Button::new(format!("{id}-yes"), words.remove).small().tone(Tone::Danger).on_press(remove);
            // it is told while it can hear it; else it keeps this computer in its list until revoked there
            let there = (!matches!(machine.state, MachineState::Online | MachineState::Revoked)).then(|| look.body(&(words.revoke_there)(&machine.name)));
            let asked = col().w_full().pt(6.0).gap(8.0).items_start().child(look.body(&(words.remove_ask)(&machine.name))).children(there);
            line.extra(asked.child(row().gap(8.0).child(yes.build(look.theme)).child(no().build(look.theme))))
        }
        Mode::Rename => {
            let renamed = machine.id.clone();
            let message = move |name| ClientMessage::MachineRename { id: renamed.clone(), name };
            line.extra(row().w_full().pt(6.0).child(renaming(app, &id, words.name_label, words.save, no(), message, look)))
        }
        Mode::Show => {
            let retried = machine.id.clone();
            let retry = matches!(machine.state, MachineState::Offline | MachineState::Older | MachineState::Newer).then(|| {
                let retry = move |app: &mut Atrium, tx: &mut Tx| {
                    send(app, &ClientMessage::MachineRetry { id: retried.clone() }, tx);
                };
                Button::new(format!("{id}-retry"), words.retry).small().icon(icons::refresh()).on_press(retry).build(look.theme)
            });
            let rename = Button::new(format!("{id}-rename"), words.rename).small().tone(Tone::Quiet).on_press(to(Mode::Rename)).build(look.theme);
            let remove = Button::new(format!("{id}-remove"), words.remove).small().tone(Tone::Quiet).on_press(to(Mode::Ask)).build(look.theme);
            line.control(row().gap(8.0).children(retry).child(rename).child(remove))
        }
    })
}
