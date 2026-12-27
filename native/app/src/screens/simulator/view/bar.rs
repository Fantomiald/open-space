//! The bars over the screens: the device they are about with its buttons, and those of several devices side by side.
//! `SimulatorBar` of `src/command/SimulatorView.tsx`, `SeveralBar` of `src/command/SimulatorDevices.tsx` and
//! `MoreButtons` of `src/command/SimulatorSettings.tsx`.

use rune::{Cursor, Cx, El, TextStyle, Tx, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{DeviceFamily, SimulatorAction, SimulatorPhase, SimulatorState};
use snowkite_core::rules::simulator::{MAX_SIMULATORS, SIMULATOR_FOLDS, SIMULATOR_LANE, place_of_simulator, session_of_simulator};
use snowkite_core::words::t;

use super::screen::PINCH_KEY;
use super::{act, count, notes, picker, press, together};
use crate::kit::frames::view_bar;
use crate::kit::shown::kbd;
use crate::kit::{Button, Choice, icon_button, segmented};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::shared::marks::can;
use crate::screens::simulator::{android, eyes};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The key of the button that opens the settings of the device `id`: the keyboard goes back to it.
pub(super) fn settings_key(id: &str) -> String {
    format!("simulator-settings-{id}")
}

/// One more device may be put beside those of the session.
fn may_add(app: &Snowkite, session: &str) -> bool {
    can(&app.state.store, "simulator", None) && (1..MAX_SIMULATORS).contains(&count(app, session))
}

/// What turning this device off does: it is left on when it was not started here, and the session's own takes the others
/// with it.
fn off(app: &Snowkite, id: &str, simulator: &SimulatorState) -> String {
    let (words, count) = (&t().session.simulator, count(app, id));
    if place_of_simulator(id) > 0 {
        (words.several.remove)(&simulator.name)
    } else if count > 1 {
        (words.several.off)(count as f64)
    } else {
        (if simulator.owned { words.off } else { words.release }).to_owned()
    }
}

/// Over the devices of a session: how many, whether a gesture on one is made on all, and one more.
pub(super) fn several(app: &Snowkite, session: &str) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.several);
    let c = &theme.colors;
    let count = text((words.count)(count(app, session) as f64)).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.text).nowrap().grow(1.0).min_w(0.0);
    let mut controls = vec![count];
    if can(&app.state.store, "simulator", None) {
        let of = session.to_owned();
        let choices = vec![Choice::new("apart", words.apart), Choice::new("together", words.together)];
        let switch = segmented("simulator-gestures", words.gestures, choices, Some(usize::from(together(app, session))));
        controls.push(
            switch
                .on_choose(move |app: &mut Snowkite, at, _: &mut Tx| {
                    if at == 0 {
                        app.simulator.apart.insert(of.clone())
                    } else {
                        app.simulator.apart.remove(&of)
                    };
                })
                .build(theme),
        );
    }
    if may_add(app, session) {
        let of = session.to_owned();
        let add = Button::new("simulator-add", words.add_short).icon(icons::plus()).small().help(words.add);
        controls.push(add.on_press(move |app: &mut Snowkite, tx: &mut Tx| picker::add(app, &of, tx)).build(theme));
    }
    view_bar(controls, theme)
}

/// The device the bars are about. `draft`: the message box a picture of it goes to; none, no picture is taken.
pub(super) fn device(app: &Snowkite, id: &str, simulator: &SimulatorState, settings: bool, draft: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let drives = can(&app.state.store, "simulator", None);
    let live = simulator.phase == SimulatorPhase::Live;
    let android = simulator.platform.is_some();
    let recents = android && is_wide(id, cx);
    let mut tools = row().shrink_by(0.0).gap(2.0).items_center();
    if drives && live {
        tools = tools.children(android.then(|| android::back(app, id)));
        let of = id.to_owned();
        let home = icon_button("simulator-home", words.home, icons::home()).small();
        tools = tools.child(home.on_press(move |app: &mut Snowkite, tx: &mut Tx| press(app, &of, SimulatorAction::Home, tx)).build(theme));
        tools = tools.children(recents.then(|| android::recents(app, id)));
        if let Some(draft) = draft {
            let (of, draft) = (id.to_owned(), draft.to_owned());
            let shoot = icon_button("simulator-capture", words.capture, icons::capture()).small().disabled(app.simulator.shots.contains_key(id));
            tools = tools.child(shoot.on_press(move |app: &mut Snowkite, tx: &mut Tx| super::shoot(app, &of, &draft, tx)).build(theme));
        }
        if notes::elsewhere(app, id).is_none() {
            tools = tools.child(eyes::buttons(app, id, cx));
        }
        let of = id.to_owned();
        let tune = icon_button(settings_key(id), words.settings.open, icons::tune()).small().pressed(settings);
        tools = tools.child(tune.on_press(move |app: &mut Snowkite, tx: &mut Tx| super::show_settings(app, &of, !settings, tx)).build(theme));
        let of = id.to_owned();
        let more = icon_button(format!("simulator-more-{id}"), words.settings.more, icons::more()).small().build(theme);
        tools = tools.child(menu_under(format!("simulator-more-{id}"), more, move |app| more_menu(app, &of, !recents)));
    }
    if drives && simulator.phase == SimulatorPhase::Failed {
        let of = id.to_owned();
        let stop = icon_button("simulator-off", off(app, id, simulator), icons::power()).small();
        tools = tools.child(stop.on_press(move |app: &mut Snowkite, tx: &mut Tx| act(app, &of, SimulatorAction::Stop, false, tx)).build(theme));
    }
    let named = row().grow(1.0).min_w(0.0).child(picked(app, id, simulator, drives && simulator.phase != SimulatorPhase::Starting, cx));
    view_bar([named, tools], theme)
}

/// Under this width the version of a device is left out, and the open apps of an Android one go to the menu.
const NARROW: f32 = 416.0;

fn is_wide(id: &str, cx: &mut Cx<Snowkite>) -> bool {
    cx.layout_size(&super::key_of(session_of_simulator(id))).is_none_or(|[width, _]| width > NARROW)
}

/// The device, and the way to another one.
fn picked(app: &Snowkite, id: &str, simulator: &SimulatorState, opens: bool, cx: &mut Cx<Snowkite>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator);
    let c = &theme.colors;
    let session = session_of_simulator(id);
    let icon = if simulator.family == DeviceFamily::Ipad { icons::tablet() } else { icons::phone() };
    let small = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_muted);
    let version = is_wide(id, cx).then(|| text(simulator.version.clone()).font(sizes::SMALL).color(c.text_muted).nowrap());
    let name = text(simulator.name.clone()).key("words").font(sizes::LABEL).color(c.text).truncate().shrink();
    let body = row().h(sizes::HEIGHT).min_w(0.0).shrink().px(8.0).gap(6.0).items_center().radius(sizes::RADIUS_MD).child(small(icon)).child(name).children(version);
    if !opens {
        return body.key("simulator-picked");
    }
    let of = session.to_owned();
    let body =
        body.key("simulator-picked").child(small(icons::chevron_down())).hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus).help(words.choose_other);
    let label = format!("{}, {}. {}", simulator.name, simulator.version, words.choose_other);
    headless::Button::new(body).label(label).on_press(move |app: &mut Snowkite, tx: &mut Tx| picker::open(app, &of, tx)).build()
}

/// What the bar has no room for: the device's other buttons, how to pinch, and turning it off. `apps`: the list of open
/// apps is not on the bar.
fn more_menu(app: &Snowkite, id: &str, apps: bool) -> MenuItems {
    let (theme, all) = (&app.look.theme, &t().session.simulator);
    let words = &all.settings;
    let mut menu = MenuItems::new(words.more);
    // turned off since it opened: a menu without a row closes
    let Some(simulator) = app.state.simulators.all().get(id).filter(|simulator| simulator.phase == SimulatorPhase::Live) else { return menu };
    let does = |action: SimulatorAction| {
        let id = id.to_owned();
        move |app: &mut Snowkite, tx: &mut Tx| press(app, &id, action.clone(), tx)
    };
    menu = menu.item(Item::new(all.rotate).key("simulator-rotate").icon(icons::rotate_device()).on_select(does(SimulatorAction::Rotate)));
    menu = eyes::film_item(app, id).into_iter().fold(menu, MenuItems::item);
    let floats = notes::elsewhere(app, id).is_none() && place_of_simulator(id) == 0;
    if floats {
        let of = id.to_owned();
        menu = menu.item(Item::new(all.pip).key("simulator-pip").icon(icons::pip()).on_select(move |app, tx| app.act(tx, |desk| desk.open_pip(&of, SIMULATOR_LANE))));
    }
    let buttons = [
        ("lock", words.buttons.lock, icons::lock(), SimulatorAction::Lock, true),
        ("apps", words.buttons.app_switcher, icons::open_apps(), SimulatorAction::AppSwitcher, true),
        // pressed several times over
        ("louder", words.buttons.volume_up, icons::sound_on(), SimulatorAction::VolumeUp, false),
        ("quieter", words.buttons.volume_down, icons::quieter(), SimulatorAction::VolumeDown, false),
    ];
    for (key, name, icon, action, closes) in buttons.into_iter().filter(|(key, ..)| apps || *key != "apps") {
        menu = menu.item(Item::new(name).key(format!("simulator-{key}")).icon(icon).close_on_select(closes).on_select(does(action)));
    }
    if let Some(fold) = &simulator.fold {
        menu = menu.separator();
        for to in SIMULATOR_FOLDS {
            let of = id.to_owned();
            let name = words.folds.get(to.as_str()).unwrap_or_default();
            let item = Item::new(name).key(format!("simulator-fold-{}", to.as_str())).radio(to == *fold).help(words.fold).icon(if to == *fold { icons::check() } else { el() });
            // each device has its own: it is never told to the others
            menu = menu.item(item.on_select(move |app, tx| act(app, &of, SimulatorAction::Fold { to: to.clone() }, false, tx)));
        }
        menu = menu.separator();
    }
    if may_add(app, session_of_simulator(id)) {
        let of = session_of_simulator(id).to_owned();
        menu = menu.item(Item::new(all.several.add).key("simulator-more-add").icon(icons::plus()).on_select(move |app, tx| picker::add(app, &of, tx)));
    }
    let of = id.to_owned();
    menu = menu.item(Item::new(off(app, id, simulator)).key("simulator-stop").icon(icons::power()).on_select(move |app, tx| act(app, &of, SimulatorAction::Stop, false, tx)));
    let c = &theme.colors;
    let said = |words: &'static str| text(words).font(sizes::SMALL).color(c.text_muted).nowrap();
    let pinch = row().w_full().px(8.0).py(6.0).gap(8.0).items_center().child(icons::sized(icons::pinch(), sizes::ICON_SM).color(c.text_muted)).child(said(words.pinch));
    let pinch = pinch.child(el().grow(1.0)).child(kbd(PINCH_KEY, false, theme)).child(said(words.drag));
    menu.separator().custom(pinch)
}
