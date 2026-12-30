//! The apps on the device: opened, closed, removed, and one built elsewhere installed (`InstalledApps` of
//! `src/command/SimulatorApp.tsx`).

use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text};
use snowkite_core::protocol::{AppPhase, InstalledApp, SimulatorAppAction, SimulatorPhase};
use snowkite_core::words::t;

use super::{act, apps_key, is_android, open_of};
use crate::kit::frames::{empty, view_bar};
use crate::kit::shown::skeleton_rows;
use crate::kit::{Button, Tone, icon_button};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The apps of a device while they show.
#[derive(Default)]
pub(super) struct List {
    /// the device they were asked of, and what the app of the folder was doing then: asked again once that changed
    asked: Option<(String, Option<AppPhase>)>,
}

/// Shows the apps of the device `on` in the place of the screens, or these again.
pub fn show_installed(app: &mut Snowkite, session: &str, on: Option<&str>, tx: &mut Tx) {
    let was = std::mem::replace(&mut open_of(app, session).installed, on.map(|_| List::default())).is_some();
    if let Some(id) = on {
        tx.focus_when_shown(back_key(session), tx.by_keys());
        let live = app.connected;
        follow(app, session, id, live, tx);
    } else if was {
        tx.focus_when_shown(apps_key(session), tx.by_keys());
    }
}

/// They are asked for as they are shown, and again once the server is back or the app of the folder changed.
pub(super) fn follow(app: &mut Snowkite, session: &str, id: &str, live: bool, tx: &mut Tx) {
    let phase = app.state.simulators.apps.of(session).map(|launched| launched.phase.clone());
    let there = app.state.simulators.all().get(id).is_some_and(|simulator| simulator.phase == SimulatorPhase::Live);
    let open = open_of(app, session);
    if !there {
        open.installed = None;
    }
    let Some(list) = &mut open.installed else { return };
    let now = (live && phase != Some(AppPhase::Launching)).then(|| (id.to_owned(), phase));
    if list.asked != now {
        list.asked.clone_from(&now);
        if now.is_some() {
            act(app, id, SimulatorAppAction::Installed, tx);
        }
    }
}

fn back_key(session: &str) -> String {
    format!("simulator-app-back-{session}")
}

/// In the place of the screens; none while they are not shown. `id`: the device they are on.
pub fn installed(app: &Snowkite, session: &str, id: &str) -> Option<El> {
    app.simulator_app.open.get(session)?.installed.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let android = is_android(app, id);
    let hint = if android { words.install_hint_android } else { words.install_hint };
    let of = session.to_owned();
    let back = icon_button(back_key(session), words.back_to_screen, icons::back()).small();
    let back = back.on_press(move |app: &mut Snowkite, tx: &mut Tx| show_installed(app, &of, None, tx)).build(theme);
    let title = text(words.apps).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading");
    let pick = (!android).then(|| {
        let on = id.to_owned();
        let pick = Button::new(format!("simulator-app-install-{session}"), words.install).icon(icons::plus());
        pick.on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &on, SimulatorAppAction::Pick, tx)).build(theme)
    });
    let head = view_bar([back, title].into_iter().chain(pick), theme);
    let body = match app.state.simulators.apps.installed(id) {
        None => col().w_full().grow(1.0).min_h(0.0).padding(6.0).child(skeleton_rows("simulator-app-reading", words.apps, 5, None, theme)),
        Some(apps) => {
            let group = |title: &'static str, own: bool| {
                let head = text(title).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_muted).role("heading");
                let rows: Vec<El> = apps.iter().filter(|each| each.own == own).map(|each| entry(app, id, each)).collect();
                let none = (own && rows.is_empty()).then(|| empty(icons::tidy(), words.none_yours, Some(hint), theme));
                let rows = (!rows.is_empty()).then(|| col().w_full().role("list").label(title).children(rows));
                col().w_full().role("group").label(title).child(row().w_full().px(8.0).pt(10.0).pb(4.0).child(head)).children(none).children(rows)
            };
            let all = col().w_full().px(6.0).pt(6.0).pb(16.0).child(group(words.yours, true)).child(group(words.ios, false));
            col().key(format!("simulator-app-apps-{session}")).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(all)
        }
    };
    let hint = row().w_full().shrink_by(0.0).px(16.0).pt(10.0).pb(14.0).child(text(hint).font(sizes::SMALL).color(c.text_muted).wrap());
    Some(col().key(format!("simulator-app-list-{session}")).w_full().grow(1.0).min_h(0.0).child(head).child(body).child(hint))
}

fn entry(app: &Snowkite, id: &str, installed: &InstalledApp) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.app);
    let c = &theme.colors;
    let (bundle, name) = (&installed.bundle_id, &installed.name);
    let version = if installed.version.is_empty() { String::new() } else { format!(" · {}", installed.version) };
    let running = installed.running.then(|| text(words.opened).font(sizes::CAPTION).color(c.text_muted).nowrap());
    let title = row().w_full().gap(8.0).items_center().child(text(name.clone()).font(sizes::BODY).color(c.text).truncate().shrink()).children(running);
    let detail = text(format!("{bundle}{version}")).font(sizes::CAPTION.mono()).color(c.text_muted).truncate().help_when_truncated(bundle.clone());
    let about = col().grow(1.0).min_w(0.0).gap(2.0).child(title).child(detail);
    let (first, second) = (format!("simulator-app-first-{bundle}"), format!("simulator-app-remove-{bundle}"));
    let does = |action: SimulatorAppAction| {
        let on = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| act(app, &on, action.clone(), tx)
    };
    let bundle_id = bundle.clone();
    let buttons: Vec<El> = {
        let (word, said, action) = if installed.running {
            (words.close, (words.close_named)(name), SimulatorAppAction::Close { bundle_id })
        } else {
            (words.open, (words.open_named)(name), SimulatorAppAction::Open { bundle_id })
        };
        let open = Button::new(first.clone(), word).small().help(said).on_press(does(action)).build(theme);
        let away = installed.own.then(|| {
            let ask = Ask::new((t().common.sure.uninstall)(name), t().common.sure.uninstall_yes);
            let bin = icon_button(second, (words.uninstall)(name), icons::remove()).small().tone(Tone::Danger);
            sure::button(bin, ask, does(SimulatorAppAction::Uninstall { bundle_id: bundle.clone() }), theme)
        });
        std::iter::once(open).chain(away).collect()
    };
    let line = row().key(format!("simulator-app-of-{bundle}")).w_full().min_h(48.0).pl(8.0).pr(4.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
    line.role("listitem").hover_fill(c.tint_1).child(about).child(row().shrink_by(0.0).gap(4.0).items_center().children(buttons))
}
