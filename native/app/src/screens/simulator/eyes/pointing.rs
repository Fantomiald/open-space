use rune::{El, Key, KeyEvent, Tx};
use snowkite_core::protocol::SimulatorAction;
use snowkite_core::state::simulator::pick::screen_fraction;
use snowkite_core::words::t;

use super::act;
use crate::kit::icon_button;
use crate::screens::browser::{Aim, aimed, show_element};
use crate::screens::simulator::view;
use crate::{Snowkite, icons};

pub(super) struct Pointing {
    id: String,
    aim: Aim,
}

pub fn is_on(app: &Snowkite, id: &str) -> bool {
    app.simulator_eyes.pointing.as_ref().is_some_and(|pointing| pointing.id == id)
}

pub fn stop(app: &mut Snowkite, id: &str) {
    app.simulator_eyes.pointing.take_if(|pointing| pointing.id == id);
}

pub fn button(app: &Snowkite, id: &str, draft: &str) -> El {
    let on = is_on(app, id);
    let (of, draft) = (id.to_owned(), draft.to_owned());
    let button = icon_button("simulator-point", t().session.browser.point, icons::point()).pressed(on);
    button
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            if on {
                return stop(app, &of);
            }
            view::show_settings(app, &of, false, tx);
            app.simulator_eyes.pointing = Some(Pointing { id: of.clone(), aim: Aim::new(&draft) });
            view::focus_screen(&of, tx);
        })
        .build(&app.look.theme)
}

pub fn ask(app: &mut Snowkite, id: &str, size: (f64, f64), at: (f64, f64), pick: bool, tx: &mut Tx) {
    let Some(pointing) = app.simulator_eyes.pointing.as_mut().filter(|pointing| pointing.id == id && pointing.aim.may_ask(pick)) else { return };
    pointing.aim.asks();
    let (x, y) = screen_fraction(size, at);
    act(app, id, SimulatorAction::Point { x, y, pick }, tx);
}

pub fn moved(app: &mut Snowkite, id: &str, (x, y): (f64, f64), tx: &mut Tx) {
    let Some(pointing) = app.simulator_eyes.pointing.as_mut().filter(|pointing| pointing.id == id) else { return };
    pointing.aim.is_over(None);
    pointing.aim.asks();
    act(app, id, SimulatorAction::Point { x, y, pick: false }, tx);
}

pub fn key(app: &mut Snowkite, id: &str, event: &KeyEvent) {
    if event.key == Key::Escape {
        stop(app, id);
    }
}

pub(super) fn answered(app: &mut Snowkite, tx: &mut Tx) {
    let Some(told) = app.state.workspace.browsers.take_pointed(true) else { return };
    let Some(pointing) = app.simulator_eyes.pointing.as_mut().filter(|pointing| pointing.id == told.session) else { return };
    if !told.pick {
        pointing.aim.is_over(told.element);
        return;
    }
    if let Some(pointing) = app.simulator_eyes.pointing.take() {
        show_element(app, &pointing.aim, told.element, t().session.simulator.pointed_nothing, tx);
    }
}

pub fn overlay(app: &Snowkite, id: &str, size: (f32, f32)) -> Option<El> {
    let pointing = app.simulator_eyes.pointing.as_ref().filter(|pointing| pointing.id == id)?;
    Some(aimed(app, Some(&pointing.aim), [0.0, 0.0, size.0, size.1]))
}
