//! The settings of a mod (`src/command/ModSettings.tsx`): its name, what it wears, when it refreshes, what
//! its button does, the variables its page reads.

use std::collections::BTreeMap;

use rune::tok::TextStyle;
use rune::{Cx, El, TextEdit, Tx, col, el, row, text};
use snowkite_core::protocol::{ClientMessage, Mod, ModEnvValue, ModFileAccess, ModIcon, ModSettings, Preferences};
use snowkite_core::rules::js;
use snowkite_core::rules::mods::tool_of_mod;
use snowkite_core::words::t;

use super::listed;
use crate::icons::tools::{Tile, has_logo, mod_logo, origin_of};
use crate::kit::fields::Field;
use crate::kit::over::{Opt, over, select};
use crate::kit::{Button, Choice, Tone, dot, segmented, sheet, switch};
use crate::screens::mods::connect::{self, account_name};
use crate::screens::mods::files;
use crate::screens::mods::page::{Picker, picker as pick_icon};
use crate::screens::questions::{KeyRows, secret_rows};
use crate::screens::shared::marks::{can, can_set};
use crate::screens::shared::place;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// Where the rows of the variables are kept.
pub(super) const ROWS: &str = "mod-settings-keys";
/// `MOD_REFRESH`, `MAX_MOD_NAME` and `MAX_MOD_DESCRIPTION`, shared/mods.ts.
const PACES: [u64; 7] = [0, 60, 300, 900, 1800, 3600, 21600];
const MAX_NAME: usize = 40;
const MAX_DESCRIPTION: usize = 120;
/// `MAX_RAIL_MODS`, shared/mods.ts.
const MAX_RAIL_MODS: usize = 6;
/// What is being typed, until it is saved.
#[derive(Default)]
pub struct Form {
    /// the mod; none when no settings are open
    id: Option<String>,
    name: TextEdit,
    description: TextEdit,
    picker: Picker,
    refresh: u64,
    /// the automation its button runs
    trigger: Option<String>,
    picking: bool,
    pacing: bool,
    /// its refresh and its variables are shown, in place of the rest
    advanced: bool,
}

/// Takes what is typed past `most` UTF-16 units off, as a field of the page does.
pub fn cut(edit: &mut TextEdit, most: usize) {
    if js::len(&edit.text) > most {
        let kept = js::slice(&edit.text, 0, most);
        edit.replace_text(&kept);
    }
}

fn triggers(app: &Snowkite) -> &[snowkite_core::protocol::Trigger] {
    &app.state.teams.automations().triggers
}

/// The dialogs changed: the settings of another mod start from what it has, and those left are dropped.
pub(super) fn follow(app: &mut Snowkite, tx: &mut Tx) {
    let wanted = app.state.desk.ui().mod_settings.clone();
    if app.mod_windows.form.id == wanted {
        return;
    }
    app.mod_windows.form = Form::default();
    KeyRows::drop(app, ROWS);
    let Some(of) = wanted.and_then(|id| listed(app, &id)).cloned() else { return };
    // one gone since it was chosen: the button only reloads
    let trigger = of.refresh_trigger.clone().filter(|id| triggers(app).iter().any(|each| each.id == *id));
    app.mod_windows.form = Form {
        id: Some(of.id.clone()),
        name: TextEdit::new(&of.name),
        description: TextEdit::new(&of.description),
        picker: Picker::new(of.icon.as_str(), of.logo.as_deref()),
        refresh: of.refresh,
        trigger,
        picking: false,
        pacing: false,
        advanced: false,
    };
    KeyRows::set(app, ROWS, rows(&of));
    tx.focus_when_shown("mod-set-name", false);
    app.mod_windows.form.picker.show_picked(tx);
}

/// A row for each variable its mod.json asks, and for each other given before. What its service asks for is given in the
/// dialog that connects it (`connect`).
fn rows(of: &Mod) -> KeyRows {
    let served = of.connection.is_some();
    let asked: Vec<String> = of.env.iter().filter(|_| !served).map(|need| need.name.clone()).collect();
    let others: Vec<String> = of.env_set.iter().filter(|name| !of.env.iter().any(|need| need.name == **name)).cloned().collect();
    let mut rows = if asked.is_empty() && others.is_empty() { KeyRows::default() } else { KeyRows::fixed(&asked).and(others) };
    let hints: BTreeMap<String, String> = of.env.iter().filter(|need| !need.label.is_empty()).map(|need| (need.name.clone(), need.label.clone())).collect();
    (rows.kept, rows.hints) = (of.env_set.clone(), hints);
    rows.add_label = Some(t().mods.settings_view.add_variable.to_owned());
    rows
}

/// `isSecretName`, shared/secrets.ts.
fn is_name(name: &str) -> bool {
    name.len() <= 100 && !name.starts_with(|first: char| first.is_ascii_digit()) && !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// The variables as typed; none when a name is not one, or appears twice.
fn env(app: &Snowkite) -> Option<Vec<ModEnvValue>> {
    let entries = KeyRows::get(app, ROWS).map(KeyRows::entries).unwrap_or_default();
    let named: Vec<ModEnvValue> = entries.into_iter().filter(|entry| !entry.name.is_empty()).map(|entry| ModEnvValue { name: entry.name, value: entry.value }).collect();
    let fits = named.iter().enumerate().all(|(at, one)| is_name(&one.name) && !named[..at].iter().any(|other| other.name == one.name));
    fits.then_some(named)
}

fn save(app: &mut Snowkite, tx: &mut Tx) {
    let form = &app.mod_windows.form;
    let (Some(id), Some(env)) = (form.id.clone(), env(app)) else { return };
    let name = js::trim(&form.name.text).to_owned();
    if name.is_empty() {
        return;
    }
    let (given, official) = listed(app, &id).map(|of| (of.env_set.clone(), official(of))).unwrap_or_default();
    // the keys of its service have no row here: they stay
    let served = listed(app, &id).filter(|of| of.connection.is_some()).map(|of| of.env.iter().map(|need| need.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
    let served = served.into_iter().filter(|name| given.contains(name)).map(|name| ModEnvValue { name, ..ModEnvValue::default() });
    let look = &form.picker.look;
    let settings = ModSettings {
        name,
        description: js::trim(&form.description.text).to_owned(),
        icon: ModIcon::from(look.icon.as_str()),
        // left out, it stays as it is
        logo: (!official).then(|| look.logo.clone()),
        refresh: form.refresh,
        refresh_trigger: form.trigger.clone(),
        // a variable asked for but left empty, never given: nothing to keep
        env: env.into_iter().filter(|one| !one.value.is_empty() || given.contains(&one.name)).chain(served).collect(),
    };
    let message = ClientMessage::ConfigureMod { id, settings };
    // not sent, the reason is said and what was typed stays
    if app.act(tx, |desk| desk.send(&message)) {
        leave(app, tx);
    }
}

fn leave(app: &mut Snowkite, tx: &mut Tx) {
    app.act(tx, |desk| desk.open_mod_settings(None));
}

/// Its logo in the catalogue is the one it wears.
fn official(of: &Mod) -> bool {
    has_logo(of.catalog.as_ref().map(|origin| origin.id.as_str()))
}

/// The choice of what the mod wears.
pub fn picker(app: &mut Snowkite) -> &mut Picker {
    &mut app.mod_windows.form.picker
}

/// A list or a search of the settings has an Escape of its own.
pub fn takes_escape(app: &Snowkite) -> bool {
    app.mod_windows.form.picking || app.mod_windows.form.pacing || app.mod_windows.form.picker.searching()
}

impl Form {
    /// Takes what came from the disk: true when something changed.
    pub(super) fn poll(&mut self, tx: &mut Tx) -> bool {
        self.picker.poll(tx)
    }
}

/// The service it works with: its account, to change or let go of.
fn service(app: &Snowkite, of: &Mod) -> Option<El> {
    let service = of.connection.as_ref()?;
    let (theme, words) = (&app.look.theme, &t().mods.connect);
    let with = match (of.connected, &of.uses) {
        (false, _) => Some(words.disconnected.to_owned()),
        (true, Some(_)) => account_name(app, of),
        (true, None) => Some(words.keyed.to_owned()),
    };
    let id = of.id.clone();
    let connect = move |app: &mut Snowkite, tx: &mut Tx| {
        let window = tx.window_key().map(str::to_owned);
        connect::open(app, &id, window.as_deref(), tx);
    };
    let acts = if of.connected {
        let id = of.id.clone();
        let away = Button::new("mod-set-disconnect", words.disconnect).tone(Tone::Quiet).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::DisconnectMod { id: id.clone() }));
        });
        let change = tool_of_mod(service).map(|_| Button::new("mod-set-change", words.change).on_press(connect).build(theme));
        row().gap(sizes::SPACE_1).shrink_by(0.0).children(change).child(away.build(theme))
    } else {
        row().shrink_by(0.0).child(Button::new("mod-set-connect", words.connect).on_press(connect).build(theme))
    };
    let row = sheet::Row::new("mod-service", connect::name_of(service)).hint(&with.unwrap_or_default(), theme).control(acts).beside();
    Some(place::panel_part(words.row, None, sheet::rows([row.build(theme, false, false)], theme), theme))
}

/// The files outside its folder it asks for: what was answered for each, changed at once.
fn outside(app: &Snowkite, of: &Mod) -> Option<El> {
    if of.file_states.is_empty() {
        return None;
    }
    let (theme, words) = (&app.look.theme, &t().mods.files);
    let answers = can(&app.state.store, "allowModFiles", None);
    let lines = of.file_states.iter().map(|file| {
        let (said, act) = match file.state {
            ModFileAccess::Allowed => (words.states.allowed, Some((words.withdraw, Tone::Quiet))),
            ModFileAccess::Ask => (words.states.ask, Some((words.allow, Tone::Secondary))),
            ModFileAccess::Denied => (words.states.denied, Some((words.allow, Tone::Secondary))),
            ModFileAccess::Closed => (words.states.closed, None),
            ModFileAccess::Missing => (words.states.missing, None),
            // one a newer server has: nothing to answer
            ModFileAccess::Other(_) => ("", None),
        };
        let act = act.filter(|_| answers).map(|(act, tone)| {
            let (id, asked, allow) = (of.id.clone(), [files::shown(file)], file.state != ModFileAccess::Allowed);
            let button = Button::new(format!("mod-set-file-{}", file.name), act).tone(tone).small();
            let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| files::answer(app, &id, &asked, allow, tx)).build(theme);
            el().shrink_by(0.0).child(button.label((words.act_on)(act, &file.real)))
        });
        row().w_full().gap(sizes::SPACE_3).items_center().child(files::line(&file.real, &[said], theme).grow(1.0)).children(act)
    });
    Some(place::panel_part(words.row, None, col().w_full().gap(sizes::SPACE_2).children(lines.collect::<Vec<_>>()), theme))
}

/// Where a mod shows besides its page: what is turned here is done at once.
fn placed(app: &Snowkite, of: &Mod) -> El {
    let (theme, words, ui) = (&app.look.theme, &t().mods.settings_view, app.state.desk.ui());
    let pins = app.state.store.preferences().and_then(|preferences| preferences.rail_mods.clone()).unwrap_or_default();
    let known: Vec<String> = pins.into_iter().filter(|id| listed(app, id).is_some()).collect();
    let pinned = known.contains(&of.id);
    let full = !pinned && known.len() >= MAX_RAIL_MODS;
    let (id, rows) = (of.id.clone(), can_set(&app.state.store, "railMods"));
    let rail = rows.then(|| {
        let turn = switch("mod-set-rail", words.rail, pinned).disabled(full).on_change(move |app: &mut Snowkite, on, tx| {
            let mut pins: Vec<String> = known.iter().filter(|each| **each != id).cloned().collect();
            if on {
                pins.push(id.clone());
            }
            let preferences = Box::new(Preferences { rail_mods: Some(pins), ..Preferences::default() });
            app.act(tx, |desk| desk.send(&ClientMessage::Preferences { preferences }));
        });
        let hint = if full { (t().mods.rail_full)(MAX_RAIL_MODS as f64) } else { words.rail_hint.to_owned() };
        sheet::Row::new("mod-rail", words.rail).hint(&hint, theme).control(turn.build(theme)).beside().build(theme, false, false)
    });
    let open = ui.mod_page.as_deref() != Some(&of.id) && ui.open_mods.contains(&of.id);
    let id = of.id.clone();
    let turn =
        switch("mod-set-floating", words.floating, open).on_change(move |app: &mut Snowkite, on, tx| app.act(tx, |desk| if on { desk.open_mod(&id) } else { desk.close_mod(&id) }));
    let floating = sheet::Row::new("mod-floating", words.floating).hint(words.floating_hint, theme).control(turn.build(theme)).beside().build(theme, false, false);
    place::panel_part(words.r#where, None, sheet::rows(rail.into_iter().chain([floating]), theme), theme)
}

/// The settings of one mod, in the panel over the page of the mods or over a dashboard: those
/// `desk.open_mod_settings` opened.
pub fn settings(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let form = &app.mod_windows.form;
    let Some(of) = listed(app, id).filter(|_| form.id.as_deref() == Some(id)) else { return el() };
    let (words, theme) = (&t().mods.settings_view, &app.look.theme);
    let c = &theme.colors;
    let mut layer = vec![];
    let small = |said: String| text(said).font(sizes::SMALL).color(c.text_muted).wrap();
    let named = |name: &str| text(name.to_owned()).font(TextStyle { weight: sizes::MEDIUM, ..sizes::BODY }).color(c.text);
    let field = |name: &str, control: El| col().w_full().gap(sizes::SPACE_2).child(named(name).a11y_hidden()).child(control);
    let part = |title: &str, fields: Vec<El>| place::panel_part(title, None, col().w_full().gap(16.0).children(fields), theme);

    // its head
    let look = &form.picker.look;
    let badge = mod_logo(origin_of(of).filter(|_| look.logo.is_none() || of.catalog.is_some()), &look.icon, look.logo.as_deref(), Tile::Normal, theme);
    let typed = js::trim(&form.name.text);
    let env = env(app);
    let edited = id.to_owned();
    let agent =
        Button::new("mod-set-agent", words.edit_with_agent).icon(icons::sparkles()).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.edit_mod(&edited)));
    let keeps = Button::new("mod-set-save", words.save).tone(Tone::Primary).disabled(typed.is_empty() || env.is_none()).on_press(save);
    let head = place::panel_head("mod-set", leave, [agent.build(theme), keeps.build(theme)], theme);
    let title = place::panel_title(Some(badge), if typed.is_empty() { &of.name } else { typed }, js::trim(&form.description.text), theme);

    let mut parts = vec![placed(app, of)];
    parts.extend(service(app, of));
    parts.extend(outside(app, of));

    // its fields
    let name = Field::new("mod-set-name", words.name, &form.name).on_change(|app: &mut Snowkite, _| cut(&mut app.mod_windows.form.name, MAX_NAME)).on_submit(save);
    let description = Field::new("mod-set-description", words.description, &form.description).placeholder(words.description_placeholder);
    let description = description.on_change(|app: &mut Snowkite, _| cut(&mut app.mod_windows.form.description, MAX_DESCRIPTION)).on_submit(save);
    let mut looks = vec![field(words.name, name.on_edit(|app: &mut Snowkite| &mut app.mod_windows.form.name).build(theme))];
    looks.push(field(words.description, description.on_edit(|app: &mut Snowkite| &mut app.mod_windows.form.description).build(theme)));
    if !official(of) {
        looks.push(pick_icon(app, &form.picker, picker, cx));
    }
    parts.push(part(words.look, looks));

    let paces = PACES.iter().map(|pace| Opt::new(pace.to_string(), (words.pace)(*pace as f64))).collect();
    let paces = select("mod-set-pace", words.refresh_label, paces, Some(&form.refresh.to_string()), form.pacing).list_width(place::panel_width(cx) - 2.0 * place::PANEL_SIDE);
    let paces = paces.on_open(|app: &mut Snowkite, open, _| app.mod_windows.form.pacing = open);
    let paces = paces.on_choose(|app: &mut Snowkite, pace, _| app.mod_windows.form.refresh = pace.parse().unwrap_or_default()).build(theme, &mut layer);
    let hint = if form.refresh == 0 { words.refresh_never.to_owned() } else { (words.refresh_hint)(form.refresh as f64) };
    let mut refreshes = vec![field(words.refresh_label, paces).child(small(hint))];

    // what its button does
    let triggers = triggers(app);
    let find = |id: &Option<String>| triggers.iter().find(|each| Some(&each.id) == id.as_ref());
    // one it is linked to in some way; with none, the button only reloads and nothing is to be chosen
    if let Some(linked) = find(&form.trigger).or_else(|| find(&of.refresh_trigger)).or_else(|| find(&of.trigger)) {
        let runs = form.trigger.is_some();
        let picked = linked.id.clone();
        let choices = vec![Choice::new("reload", words.button_reload), Choice::new("run", (words.button_run)(&linked.input.name))];
        let choice = segmented("mod-set-button", words.button, choices, Some(usize::from(runs))).spread();
        let choice = choice.on_choose(move |app: &mut Snowkite, at, _: &mut Tx| app.mod_windows.form.trigger = (at == 1).then(|| picked.clone()));
        let mut button = field(words.button, choice.build(theme));
        if runs && triggers.len() > 1 {
            let options = triggers.iter().map(|each| Opt::new(&each.id, &each.input.name)).collect();
            let pick = select("mod-set-trigger", words.button_pick, options, form.trigger.as_deref(), form.picking).list_width(place::panel_width(cx) - 2.0 * place::PANEL_SIDE);
            let pick = pick.on_open(|app: &mut Snowkite, open, _| app.mod_windows.form.picking = open);
            let pick = pick.on_choose(|app: &mut Snowkite, id, _| app.mod_windows.form.trigger = Some(id.to_owned()));
            button = button.child(pick.build(theme, &mut layer));
        }
        refreshes.push(button.child(small(if runs { words.button_run_hint } else { words.button_reload_hint }.to_owned())));
    }

    let mut advanced = vec![part(words.refresh, refreshes)];

    // the variables
    let key = icons::sized(icons::key(), sizes::ICON_SM).color(c.text_muted);
    let mut variables =
        col().w_full().gap(sizes::SPACE_2).child(row().w_full().gap(sizes::SPACE_2).items_start().child(key).child(small(words.env_hint.to_owned()).grow(1.0).min_w(0.0)));
    let elsewhere = app.state.accounts.keys().and_then(|keys| keys.unreachable.as_ref()?.mods.get(id)).filter(|names| !names.is_empty());
    if let Some(names) = elsewhere {
        let said = text((t().settings.keys.mod_unreachable)(names)).font(sizes::SMALL).color(c.permission).wrap().grow(1.0).min_w(0.0);
        let icon = icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission);
        variables = variables.child(row().key("mod-set-warning").w_full().gap(sizes::SPACE_2).items_start().role("status").child(icon).child(said));
    }
    variables = variables.child(secret_rows(app, ROWS, cx));
    if env.is_none() {
        variables = variables.child(text(words.env_invalid).key("mod-set-error").role("alert").font(sizes::SMALL).color(c.error).wrap());
    }
    // a mod of the catalogue that asks for none has none to add
    if of.catalog.is_none() || KeyRows::get(app, ROWS).is_some_and(|rows| rows.entries().iter().any(|entry| !entry.name.is_empty())) {
        advanced.push(place::panel_part(words.env, None, variables, theme));
    }

    // what keeps it from being saved may be in the other one
    let late = Choice::new("advanced", words.tabs.advanced);
    let late = if env.is_none() { late.mark(dot(c.error)) } else { late };
    let tabs = segmented("mod-set-tab", &(words.title)(&of.name), vec![Choice::new("overview", words.tabs.overview), late], Some(usize::from(form.advanced))).tabs();
    let tabs = row().w_full().shrink_by(0.0).px(place::PANEL_SIDE).pt(16.0).child(tabs.on_choose(|app: &mut Snowkite, at, _| app.mod_windows.form.advanced = at == 1).build(theme));

    let whole = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .role("form")
        .label((words.title)(&of.name))
        .child(head)
        .child(title)
        .child(tabs)
        .child(place::panel_body("mod-set", if form.advanced { advanced } else { parts }));
    if layer.is_empty() { whole } else { over(whole, layer) }
}
