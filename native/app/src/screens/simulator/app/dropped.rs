//! An app (`.app`, `.apk`) dropped on the screen of a device: sent file by file, then installed; a picture dropped there
//! still goes to the message (`AppDrop` of `src/command/SimulatorApp.tsx`).

use std::path::PathBuf;
use std::time::Duration;

use rune::{El, Tx, col, el, text};
use snowkite_core::net::files::AppSent;
use snowkite_core::protocol::{SimulatorAppAction, SimulatorPhase};
use snowkite_core::state::simulator::app::{is_app, may_hold_app};
use snowkite_core::state::store::Connection;
use snowkite_core::words::t;

use super::{act, is_android};
use crate::kit::shown::progress;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How often what left is looked at.
const LOOK: Duration = Duration::from_millis(100);

/// An app on its way to a device.
pub(super) struct Sending {
    name: String,
    /// the device it was dropped on: another may have taken its place since
    udid: String,
    sent: AppSent,
}

/// Whether one of these files may be an app.
pub(super) fn holds_app(files: &[PathBuf]) -> bool {
    files.iter().any(|path| may_hold_app(path, path.is_dir()))
}

/// The screen of the device `id`, which takes an app dropped on it.
pub fn drop_target(app: &Snowkite, id: &str, screen: El) -> El {
    let (dropped, over) = (id.to_owned(), id.to_owned());
    // the window has a place of its own for files, which lies on the panel: this one goes over it, only while
    // what may be an app is dragged: what is raised takes the pictures and the wheel from what is under
    let takes = el()
        .key(format!("simulator-drop-{id}"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .accepts_drag(|_: &Snowkite, paths| holds_app(paths))
        .on_drop_hover(move |app: &mut Snowkite, on, _: &mut Tx| app.simulator_app.over = on.then(|| over.clone()))
        .on_drop_files(move |app: &mut Snowkite, paths, tx| {
            app.simulator_app.over = None;
            if let Some(path) = paths.iter().find(|path| may_hold_app(path, path.is_dir())) {
                send(app, &dropped, path.clone(), tx);
            }
        });
    let takes = if app.simulator_app.dragging { takes.raise() } else { takes };
    col().w_full().grow(1.0).flex_basis(0.0).min_h(0.0).child(screen).child(takes.children(zone(app, id)))
}

fn zone(app: &Snowkite, id: &str) -> Option<El> {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let sending = app.simulator_app.sending.get(id);
    if sending.is_none() && app.simulator_app.over.as_deref() != Some(id) {
        return None;
    }
    let device = app.state.simulators.all().get(id).map_or("", |simulator| simulator.name.as_str());
    let (icon, title) = match sending {
        Some(sending) => (icons::starting(), (words.installing)(&sending.name)),
        None => (icons::download(), (words.drop_title)(device)),
    };
    let under = match sending {
        Some(sending) => el().w(200.0).max_w_full().pt(6.0).child(progress(&format!("simulator-app-sent-{id}"), &title, sending.sent.share(), theme)),
        None => text(if is_android(app, id) { words.drop_text_android } else { words.drop_text }).font(sizes::BODY).color(c.text_muted).wrap().align(rune::Align::Center),
    };
    let edge = Some(12.0);
    let zone = col().pin(edge, edge, edge, edge).items_center().justify_center().padding(12.0).gap(6.0).radius(sizes::RADIUS_LG);
    let zone = zone.fill(c.canvas).border(1.5, c.text_muted).border_dash(6.0, 4.0).role("status").label(title.clone()).inert();
    let title = text(title).font(sizes::STRONG).color(c.text).wrap().align(rune::Align::Center).a11y_hidden();
    Some(zone.child(crate::kit::frames::empty_mark(icon, theme)).child(title).child(under))
}

fn send(app: &mut Snowkite, id: &str, path: PathBuf, tx: &mut Tx) {
    let words = &t().session.simulator.app;
    let android = is_android(app, id);
    if !is_app(&path, path.is_dir(), android) {
        return app.warn(if android { words.not_apk } else { words.not_app }, tx);
    }
    // one at a time: the one on its way says so over the screen
    if app.simulator_app.sending.contains_key(id) {
        return;
    }
    let Some(simulator) = app.state.simulators.all().get(id) else { return };
    let Some(link) = app.link.as_ref().filter(|_| app.state.store.connection() == Connection::Live) else {
        return app.warn(t().common.notices.not_connected, tx);
    };
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let sending = Sending { name, udid: simulator.udid.clone(), sent: link.send_app(path) };
    app.simulator_app.sending.insert(id.to_owned(), sending);
    tx.wake_after(LOOK);
}

/// Installs the apps that arrived whole, and says of the others that they did not; true while one is on its way.
pub(super) fn poll(app: &mut Snowkite, tx: &mut Tx) -> bool {
    if app.simulator_app.sending.is_empty() {
        return false;
    }
    let mut done = vec![];
    let simulators = app.state.simulators.all();
    app.simulator_app.sending.retain(|id, sending| {
        // its device was turned off, or changed: what was dropped on it is not for another
        let there = simulators.get(id).is_some_and(|simulator| simulator.udid == sending.udid && simulator.phase == SimulatorPhase::Live);
        let upload = match sending.sent.answer.try_recv() {
            Ok(None) if there => return true,
            Ok(Some(Ok(upload))) if there => Some(upload),
            _ => None,
        };
        done.push((id.clone(), upload));
        false
    });
    for (id, upload) in done {
        match upload {
            Some(upload) => act(app, &id, SimulatorAppAction::Install { upload }, tx),
            None => app.warn(t().session.simulator.app.drop_failed, tx),
        }
    }
    if !app.simulator_app.sending.is_empty() {
        tx.wake_after(LOOK);
    }
    true
}
