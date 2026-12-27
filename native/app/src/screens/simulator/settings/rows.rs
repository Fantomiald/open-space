//! The lines of the settings: `Setting`, `TextSizeRow`, `PlaceRow`, `LineField`, `LinkRow`, `MediaRow` and `EraseRow` of
//! `src/command/SimulatorSettings.tsx`.

use std::path::PathBuf;
use std::time::Duration;

use rune::{El, FileDialogOptions, Key, TextEdit, TextStyle, Tx, col, el, row, text};
use snowkite_core::net::files::{Answer, Uploaded};
use snowkite_core::protocol::{SimulatorSettings as Told, SimulatorSettingsAction, TextSize};
use snowkite_core::rules::simulator_settings::{CITIES, MAX_MEDIA, MEDIA, ROUTES, TEXT_SIZES, is_route, openable_url, place_of};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::words::t;

use super::{Open, act};
use crate::kit::choices::Slider;
use crate::kit::{Button, Field, Tone};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::theme::{Colors, sizes};
use crate::{Snowkite, icons};

/// One setting: its name, what it does or how it is, its control, and what is written `under` them.
pub(super) fn setting(c: &Colors, icon: Option<El>, name: &str, hint: Option<String>, control: Option<El>, under: Option<El>) -> El {
    let icon = icon.map(|icon| icons::sized(icon, sizes::ICON_MD).color(c.text_muted));
    let hint = hint.map(|hint| text(hint).font(sizes::SMALL).color(c.text_muted).wrap().w_full());
    let words = col().grow(1.0).flex_basis(96.0).min_w(0.0).gap(2.0).child(text(name.to_owned()).font(sizes::BODY).color(c.text).wrap().w_full()).children(hint);
    let line = row().w_full().flex_wrap().gap(12.0).items_center().children(icon).child(words).children(control);
    col()
        .w_full()
        .min_h(44.0)
        .justify_center()
        .px(10.0)
        .py(6.0)
        .gap(6.0)
        .role("listitem")
        .label(name.to_owned())
        .child(line)
        .children(under.map(|under| row().w_full().pl(28.0).child(under)))
}

/// How long the size of the text is held on its slider before the device takes it, in seconds: each step redraws the
/// whole of iOS.
const REST: f64 = 0.25;

/// The size follows the finger, not the device's answers, until the slider rests and the device took it.
#[derive(Default)]
pub(super) struct Size {
    held: Option<usize>,
    moved: bool,
    due: Option<f64>,
}

impl Size {
    fn waits(&self) -> bool {
        self.moved || self.due.is_some()
    }

    /// The device told how it is set.
    pub fn answered(&mut self) {
        if !self.waits() {
            self.held = None;
        }
    }
}

/// The sizes of this device, all of them when none is told.
fn sizes_of(settings: &Told) -> &[TextSize] {
    settings.sizes.as_deref().unwrap_or(&TEXT_SIZES)
}

/// Sends the size once the slider rests; true when what is shown changed.
pub(super) fn rest(app: &mut Snowkite, id: &str, tx: &mut Tx) -> bool {
    let now = tx.clock();
    let Some(size) = app.simulator_settings.panels.get_mut(id).map(|open| &mut open.size) else { return false };
    if std::mem::take(&mut size.moved) {
        size.due = Some(now + REST);
    }
    let Some(due) = size.due else { return false };
    if now < due {
        tx.wake_at(due);
        return false;
    }
    send_size(app, id, tx);
    true
}

/// Sends the size held on the slider, if it waits.
pub(super) fn send_size(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(size) = app.simulator_settings.panels.get_mut(id).map(|open| &mut open.size).filter(|size| size.waits()) else { return };
    (size.moved, size.due) = (false, None);
    let value = size.held.and_then(|at| app.state.simulators.settings.of(id).and_then(|settings| sizes_of(settings).get(at)).cloned());
    let sent = value.is_some_and(|value| act(app, id, SimulatorSettingsAction::TextSize { value }, tx));
    if !sent && let Some(open) = app.simulator_settings.panels.get_mut(id) {
        // it did not leave: what the device has
        open.size.held = None;
    }
}

pub(super) fn text_size(app: &Snowkite, id: &str, settings: &Told, open: &Open) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let c = &theme.colors;
    let sizes = sizes_of(settings);
    let known = settings.text_size.as_ref().and_then(|size| sizes.iter().position(|each| each == size));
    let shown = open.size.held.or(known);
    let name = shown.and_then(|at| sizes.get(at)).and_then(|size| TEXT_SIZES.iter().position(|each| each == size)).map(|at| words.sizes[at]);
    let of = id.to_owned();
    let last = sizes.len().saturating_sub(1).max(1);
    let slider =
        Slider::new("simulator-text-size", words.text_size, shown.unwrap_or(0) as f32, 0.0..=last as f32).step(1.0).said(name.unwrap_or_default()).wide().disabled(shown.is_none());
    let slider = slider.on_change(move |app: &mut Snowkite, value, _| {
        let at = value.round().max(0.0) as usize;
        if Some(at) != shown
            && let Some(open) = app.simulator_settings.panels.get_mut(&of)
        {
            (open.size.held, open.size.moved) = (Some(at), true);
        }
    });
    let letter = |size: f32| text("A").font(TextStyle::new(size, sizes::REGULAR)).color(c.text_muted).a11y_hidden();
    let line = row().w(144.0).gap(8.0).items_center().child(letter(sizes::TEXT_2XS)).child(el().grow(1.0).min_w(0.0).child(slider.build(theme))).child(letter(sizes::TEXT_LG));
    setting(c, Some(icons::text_size()), words.text_size, Some(name.unwrap_or(words.unavailable).to_owned()), Some(line), None)
}

/// What is written in the field under a setting.
#[derive(Default)]
pub(super) struct Written {
    edit: TextEdit,
    refused: bool,
}

/// A field under its setting, sent once what it holds reads as it should.
struct LineField {
    /// the field is `<key>-field`, its button `<key>-go`
    key: &'static str,
    label: &'static str,
    submit: &'static str,
    wrong: &'static str,
    of: fn(&mut Open) -> &mut Option<Written>,
    /// what is sent for what is written, none when it does not read as it should
    read: fn(&str) -> Option<SimulatorSettingsAction>,
    /// the button that has the keyboard once Escape closes the field
    back: &'static str,
}

const PLACE: &str = "simulator-place";
const LINK: &str = "simulator-link";

fn open_field(app: &mut Snowkite, id: &str, of: fn(&mut Open) -> &mut Option<Written>, key: &str, start: &str, tx: &mut Tx) {
    let Some(open) = app.simulator_settings.panels.get_mut(id) else { return };
    let mut written = Written::default();
    written.edit.replace_text(start.to_owned());
    *of(open) = Some(written);
    tx.focus_when_shown(format!("{key}-field"), tx.by_keys());
}

impl LineField {
    fn build(self, app: &Snowkite, id: &str, written: &Written) -> El {
        let theme = &app.look.theme;
        let Self { key, label, submit, wrong, of, read, back } = self;
        let send = {
            let id = id.to_owned();
            move |app: &mut Snowkite, tx: &mut Tx| {
                let Some(written) = app.simulator_settings.panels.get_mut(&id).and_then(|open| of(open).as_mut()) else { return };
                let action = read(&written.edit.text);
                written.refused = action.is_none();
                if let Some(action) = action {
                    act(app, &id, action, tx);
                }
            }
        };
        let (typed, changed, left) = (id.to_owned(), id.to_owned(), id.to_owned());
        let field = Field::new(format!("{key}-field"), label, &written.edit)
            .placeholder(label)
            .tall()
            .error(written.refused.then_some(wrong))
            .on_edit(move |app: &mut Snowkite| &mut of(app.simulator_settings.panels.entry(typed.clone()).or_default()).get_or_insert_default().edit)
            .on_change(move |app: &mut Snowkite, _: &mut Tx| {
                if let Some(written) = app.simulator_settings.panels.get_mut(&changed).and_then(|open| of(open).as_mut()) {
                    written.refused = false;
                }
            })
            .on_submit(send.clone())
            .on_key(move |app: &mut Snowkite, event, tx: &mut Tx| {
                let escape = event.key == Key::Escape;
                if escape && let Some(open) = app.simulator_settings.panels.get_mut(&left) {
                    *of(open) = None;
                    tx.focus_when_shown(back, tx.by_keys());
                }
                escape
            });
        let go = Button::new(format!("{key}-go"), submit).on_press(send).build(theme);
        row().w_full().gap(8.0).items_start().child(col().grow(1.0).min_w(0.0).child(field.build(theme))).child(row().h(sizes::CONTROL).items_center().child(go))
    }
}

/// How a place reads: a city, a route, a point as it was written, or none.
fn place_name(place: Option<&str>) -> &str {
    let words = &t().session.simulator.settings;
    let Some(place) = place else { return words.no_place };
    let city = CITIES.iter().find(|(_, at)| *at == place).and_then(|(city, _)| words.cities.get(city));
    city.or_else(|| words.routes.get(place)).unwrap_or(place)
}

fn is_point(place: Option<&str>) -> bool {
    place.is_some_and(|place| !is_route(place) && !CITIES.iter().any(|(_, at)| *at == place))
}

/// Where the device is: a city, a route, or a point written by hand.
pub(super) fn place(app: &Snowkite, id: &str, place: Option<&str>, routes: bool, open: &Open) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let shown = place_name(place);
    let of = id.to_owned();
    let button = Button::new(PLACE, shown).small().after(icons::sized(icons::chevron_down(), sizes::ICON_XS)).build(theme).label(format!("{}: {shown}", words.place));
    let button = menu_under(PLACE, button, move |app| place_menu(app, &of, routes));
    let field = open.place.as_ref().map(|written| {
        let field = LineField {
            key: PLACE,
            label: words.point_hint,
            submit: words.go,
            wrong: words.point_wrong,
            of: |open| &mut open.place,
            read: |text| place_of(text).map(|place| SimulatorSettingsAction::Place { place: Some(place) }),
            back: "simulator-place-trigger",
        };
        field.build(app, id, written)
    });
    let hint = if routes { words.place_hint } else { words.place_hint_plain };
    setting(&theme.colors, Some(icons::place()), words.place, Some(hint.to_owned()), Some(button), field)
}

fn place_menu(app: &Snowkite, id: &str, routes: bool) -> MenuItems {
    let words = &t().session.simulator.settings;
    let mut menu = MenuItems::new(words.place);
    let Some(settings) = app.state.simulators.settings.of(id) else { return menu };
    let now = settings.place.as_deref();
    let item = |key: &str, name: &str, checked: bool| Item::new(name).key(format!("{PLACE}-{key}")).radio(checked).icon(if checked { icons::check() } else { el() });
    let goes = |place: Option<&str>| {
        let (id, place) = (id.to_owned(), place.map(str::to_owned));
        move |app: &mut Snowkite, tx: &mut Tx| {
            if let Some(open) = app.simulator_settings.panels.get_mut(&id) {
                open.place = None;
            }
            act(app, &id, SimulatorSettingsAction::Place { place: place.clone() }, tx);
        }
    };
    // Android keeps the last one it was given
    if routes || now.is_none() {
        menu = menu.item(item("none", words.no_place, now.is_none()).on_select(goes(None)));
    }
    for (city, at) in CITIES {
        menu = menu.item(item(city, words.cities.get(city).unwrap_or(city), now == Some(at)).on_select(goes(Some(at))));
    }
    for route in ROUTES.into_iter().filter(|_| routes) {
        menu = menu.item(item(route, words.routes.get(route).unwrap_or(route), now == Some(route)).on_select(goes(Some(route))));
    }
    let start = now.filter(|_| is_point(now)).unwrap_or_default().to_owned();
    let of = id.to_owned();
    menu.item(item("point", words.point, is_point(now)).on_select(move |app, tx| open_field(app, &of, |open| &mut open.place, PLACE, &start, tx)))
}

pub(super) fn link(app: &Snowkite, id: &str, open: &Open) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let (of, writing) = (id.to_owned(), open.link.is_some());
    let button = Button::new(LINK, words.open_link).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        if !writing {
            open_field(app, &of, |open| &mut open.link, LINK, "", tx);
        } else if let Some(open) = app.simulator_settings.panels.get_mut(&of) {
            open.link = None;
        }
    });
    let field = open.link.as_ref().map(|written| {
        let field = LineField {
            key: LINK,
            label: words.link_hint,
            submit: words.open_link,
            wrong: words.link_wrong,
            of: |open| &mut open.link,
            read: |text| openable_url(text).map(|url| SimulatorSettingsAction::Open { url: url.into() }),
            back: LINK,
        };
        field.build(app, id, written)
    });
    setting(&theme.colors, Some(icons::link()), words.link, Some(words.link_hint.to_owned()), Some(button.build(theme).expanded(writing)), field)
}

/// A file on its way to a device.
pub(super) enum Added {
    Going(Answer<Uploaded>),
    Here(String),
}

/// How often the files on their way are looked for.
const LOOK: Duration = Duration::from_millis(30);

pub(super) fn media(app: &Snowkite, id: &str, contacts: bool) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let adding = app.simulator_settings.adding.contains_key(id);
    let of = id.to_owned();
    let add = Button::new("simulator-media", if adding { words.adding } else { words.add }).icon(icons::plus()).small().disabled(adding);
    let add = add.on_press(move |_: &mut Snowkite, tx: &mut Tx| {
        let ends = MEDIA.iter().filter(|end| contacts || **end != "vcf").map(|end| (*end).to_owned()).collect();
        let options = FileDialogOptions { filters: vec![(words.media.to_owned(), ends)], ..FileDialogOptions::default() };
        let of = of.clone();
        tx.open_files(options, move |app: &mut Snowkite, result, tx| match result {
            Ok(paths) => add_files(app, &of, paths.unwrap_or_default(), tx),
            Err(error) => app.warn(&error.to_string(), tx),
        });
    });
    setting(&theme.colors, Some(icons::image()), words.media, Some(words.media_hint.to_owned()), Some(add.build(theme)), None)
}

fn add_files(app: &mut Snowkite, id: &str, mut paths: Vec<PathBuf>, tx: &mut Tx) {
    let words = &t().session.simulator.settings;
    if paths.is_empty() {
        return;
    }
    if paths.len() > MAX_MEDIA {
        let said = (words.too_many)(MAX_MEDIA as f64, (paths.len() - MAX_MEDIA) as f64);
        app.act(tx, |desk| desk.toast(ToastKind::Info, &said));
        paths.truncate(MAX_MEDIA);
    }
    let Some(link) = &app.link else {
        app.warn(words.media_failed, tx);
        return;
    };
    let going = paths.into_iter().map(|path| Added::Going(link.upload(path, None))).collect();
    app.simulator_settings.adding.insert(id.to_owned(), going);
    tx.wake_after(LOOK);
}

/// Gives each device its files once all of them are with the server; true when some are, or did not get there.
pub(super) fn take_added(app: &mut Snowkite, tx: &mut Tx) -> bool {
    let mut over = vec![];
    app.simulator_settings.adding.retain(|id, files| {
        let mut failed = false;
        for file in files.iter_mut() {
            let Added::Going(answer) = file else { continue };
            match answer.try_recv() {
                Ok(None) => {}
                Ok(Some(Ok(uploaded))) => *file = Added::Here(uploaded.id),
                _ => failed = true,
            }
        }
        let here = files.iter().map(|file| if let Added::Here(upload) = file { Some(upload.clone()) } else { None }).collect::<Option<Vec<_>>>();
        let done = failed || here.is_some();
        if done {
            over.push((id.clone(), here));
        }
        !done
    });
    let changed = !over.is_empty();
    for (id, uploads) in over {
        match uploads {
            Some(uploads) => drop(act(app, &id, SimulatorSettingsAction::Media { uploads }, tx)),
            None => app.warn(t().session.simulator.settings.media_failed, tx),
        }
    }
    if !app.simulator_settings.adding.is_empty() {
        tx.wake_after(LOOK);
    }
    changed
}

const ERASE: &str = "simulator-erase";
const KEEP: &str = "simulator-erase-keep";

fn asks_to_erase(app: &mut Snowkite, id: &str, asks: bool, tx: &mut Tx) {
    if let Some(open) = app.simulator_settings.panels.get_mut(id) {
        open.erasing = asks;
        // the button that was pressed goes
        tx.focus_when_shown(if asks { KEEP } else { ERASE }, tx.by_keys());
    }
}

pub(super) fn erase(app: &Snowkite, id: &str, owned: bool, erasing: bool) -> El {
    let (theme, words) = (&app.look.theme, &t().session.simulator.settings);
    let (asked, kept, erased) = (id.to_owned(), id.to_owned(), id.to_owned());
    let choice = if erasing {
        let keep = Button::new(KEEP, words.keep).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| asks_to_erase(app, &kept, false, tx));
        let yes = Button::new("simulator-erase-yes", words.confirm_erase).small().tone(Tone::Danger).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            asks_to_erase(app, &erased, false, tx);
            act(app, &erased, SimulatorSettingsAction::Erase, tx);
        });
        row().gap(6.0).child(keep.build(theme)).child(yes.build(theme))
    } else {
        let erase = Button::new(ERASE, words.erase_button).small().disabled(!owned);
        row().child(erase.on_press(move |app: &mut Snowkite, tx: &mut Tx| asks_to_erase(app, &asked, true, tx)).build(theme))
    };
    let hint = if owned { words.erase_hint } else { words.erase_elsewhere };
    setting(&theme.colors, Some(icons::remove()), words.erase, Some(hint.to_owned()), Some(choice), None)
}
