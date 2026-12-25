//! The settings of a mod (`ModSettingsView` of `src/command/ModsPanel.tsx`): its name, its icon, when it refreshes, what
//! its button does, the variables its page reads.

use std::collections::BTreeMap;

use atrium_core::protocol::{ClientMessage, Mod, ModEnvValue, ModIcon, ModSettings};
use atrium_core::rules::js;
use atrium_core::state::desk::View;
use atrium_core::words::t;
use rune::tok::TextStyle;
use rune::{Cursor, Cx, El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;

use super::listed;
use super::panel::sunken;
use crate::kit::fields::Field;
use crate::kit::over::{Opt, over, select};
use crate::kit::{Button, Tone, icon_button, ring};
use crate::screens::questions::{KeyRows, secret_rows};
use crate::theme::sizes;
use crate::{Atrium, icons};

/// Where the rows of the variables are kept.
pub(super) const ROWS: &str = "mod-settings-keys";
/// `MOD_REFRESH`, `MAX_MOD_NAME` and `MAX_MOD_DESCRIPTION`, shared/mods.ts.
const PACES: [u64; 7] = [0, 60, 300, 900, 1800, 3600, 21600];
const MAX_NAME: usize = 40;
const MAX_DESCRIPTION: usize = 120;
/// `MOD_ICONS`, shared/mods.ts.
const ICONS: [&str; 18] =
    ["puzzle", "chart", "bars", "coins", "timer", "list", "bell", "calendar", "star", "heart", "bolt", "globe", "note", "terminal", "trophy", "shield", "message", "hourglass"];

/// What is being typed, until it is saved.
#[derive(Default)]
pub struct Form {
    /// the mod; none when no settings are open
    id: Option<String>,
    name: TextEdit,
    description: TextEdit,
    icon: String,
    refresh: u64,
    /// the automation its button runs
    trigger: Option<String>,
    picking: bool,
}

/// Takes what is typed past `most` UTF-16 units off, as a field of the page does.
pub(super) fn cut(edit: &mut TextEdit, most: usize) {
    if js::len(&edit.text) > most {
        let kept = js::slice(&edit.text, 0, most);
        edit.replace_text(&kept);
    }
}

fn triggers(app: &Atrium) -> &[atrium_core::protocol::Trigger] {
    &app.state.teams.automations().triggers
}

/// The dialogs changed: the settings of another mod start from what it has, and those left are dropped.
pub(super) fn follow(app: &mut Atrium, tx: &mut Tx) {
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
        icon: of.icon.as_str().to_owned(),
        refresh: of.refresh,
        trigger,
        picking: false,
    };
    KeyRows::set(app, ROWS, rows(&of));
    tx.focus_when_shown("mod-set-name", false);
}

/// A row for each variable its mod.json asks, and for each other given before.
fn rows(of: &Mod) -> KeyRows {
    let asked: Vec<String> = of.env.iter().map(|need| need.name.clone()).collect();
    let others: Vec<String> = of.env_set.iter().filter(|name| !asked.contains(name)).cloned().collect();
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
fn env(app: &Atrium) -> Option<Vec<ModEnvValue>> {
    let entries = KeyRows::get(app, ROWS).map(KeyRows::entries).unwrap_or_default();
    let named: Vec<ModEnvValue> = entries.into_iter().filter(|entry| !entry.name.is_empty()).map(|entry| ModEnvValue { name: entry.name, value: entry.value }).collect();
    let fits = named.iter().enumerate().all(|(at, one)| is_name(&one.name) && !named[..at].iter().any(|other| other.name == one.name));
    fits.then_some(named)
}

fn save(app: &mut Atrium, tx: &mut Tx) {
    let form = &app.mod_windows.form;
    let (Some(id), Some(env)) = (form.id.clone(), env(app)) else { return };
    let name = js::trim(&form.name.text).to_owned();
    if name.is_empty() {
        return;
    }
    let given = listed(app, &id).map(|of| of.env_set.clone()).unwrap_or_default();
    let settings = ModSettings {
        name,
        description: js::trim(&form.description.text).to_owned(),
        icon: ModIcon::from(form.icon.as_str()),
        // left out: the server keeps the logo it has
        logo: None,
        refresh: form.refresh,
        refresh_trigger: form.trigger.clone(),
        // a variable asked for but left empty, never given: nothing to keep
        env: env.into_iter().filter(|one| !one.value.is_empty() || given.contains(&one.name)).collect(),
    };
    let message = ClientMessage::ConfigureMod { id, settings };
    // not sent, the reason is said and what was typed stays
    if app.act(tx, |desk| desk.send(&message)) {
        leave(app, tx);
    }
}

/// Back to the list, or out of the drawer of the dashboards.
fn leave(app: &mut Atrium, tx: &mut Tx) {
    let drawer = app.state.desk.ui().view == View::Dashboards;
    app.act(tx, |desk| if drawer { desk.open_mods_panel(false) } else { desk.open_mod_settings(None) });
}

/// The settings of one mod in a drawer: those `desk.open_mod_settings` opened.
pub fn settings(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    form(app, id, true, cx)
}

pub(super) fn form(app: &Atrium, id: &str, drawer: bool, cx: &mut Cx<Atrium>) -> El {
    let form = &app.mod_windows.form;
    let Some(of) = listed(app, id).filter(|_| form.id.as_deref() == Some(id)) else { return el() };
    let (words, theme) = (&t().mods.settings_view, &app.look.theme);
    let c = &theme.colors;
    let mut layer = vec![];
    let small = |said: String| text(said).font(sizes::SMALL).color(c.text_muted).wrap();
    let named = |name: &str| text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_muted);
    let field = |name: &str, control: El| col().w_full().gap(sizes::SPACE_2).child(named(name).a11y_hidden()).child(control);

    // its head
    let badge = icons::sized(icons::mod_icon(&form.icon), sizes::ICON_MD).color(c.text);
    let badge = row().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).fill(sunken(theme)).border(1.0, c.tint_2).child(badge);
    let typed = js::trim(&form.name.text);
    let title = (words.title)(if typed.is_empty() { &of.name } else { typed });
    let mut head = row().w_full().min_h(60.0).py(sizes::SPACE_2).pl(sizes::SPACE_4).pr(sizes::SPACE_3).gap(sizes::SPACE_3).items_center();
    if !drawer {
        head = head.child(icon_button("mod-set-back", words.back, icons::back()).on_press(leave).build(theme));
    }
    head = head.child(badge).child(text(title).font(sizes::HEADING).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading"));
    if drawer {
        head = head.child(icon_button("mod-set-close", words.close, icons::close()).on_press(leave).build(theme));
    }

    // its fields
    let name = Field::new("mod-set-name", words.name, &form.name).on_change(|app: &mut Atrium, _| cut(&mut app.mod_windows.form.name, MAX_NAME)).on_submit(save);
    let description = Field::new("mod-set-description", words.description, &form.description).placeholder(words.description_placeholder);
    let description = description.on_change(|app: &mut Atrium, _| cut(&mut app.mod_windows.form.description, MAX_DESCRIPTION)).on_submit(save);
    let mut content = col().key("mod-set-content").w_full().min_h(0.0).shrink().padding(sizes::SPACE_4).gap(sizes::SPACE_4).scroll(ScrollSpec::default());
    content = content.child(field(words.name, name.tall().on_edit(|app: &mut Atrium| &mut app.mod_windows.form.name).build(theme)));
    content = content.child(field(words.description, description.tall().on_edit(|app: &mut Atrium| &mut app.mod_windows.form.description).build(theme)));

    let choice = |key: String, said: &str, on: bool, idle: bool| {
        let ink = if on { c.accent } else { c.text };
        let said = text(said.to_owned()).key("words").font(sizes::BODY).color(ink).truncate().shrink().a11y_hidden();
        let body = row().key(key).h(sizes::HEIGHT_LARGE).px(sizes::SPACE_2).center().radius(sizes::RADIUS_MD).fill(if on { c.accent_soft } else { sunken(theme) });
        let body = ring(body.border(1.0, if on { c.accent } else { c.tint_2 }), theme).child(said);
        if idle { body.cursor(Cursor::Pointer).hover_border(if on { c.accent } else { c.tint_3 }) } else { body.opacity(0.5) }
    };

    let icons = ICONS.iter().map(|name| {
        let on = *name == form.icon;
        let icon = icons::sized(icons::mod_icon(name), sizes::ICON_MD).color(if on { c.accent } else { c.text_muted });
        let body = row().key(format!("mod-set-icon-{name}")).size(sizes::HEIGHT_LARGE, sizes::HEIGHT_LARGE).center().radius(sizes::RADIUS_MD).help((*name).to_owned());
        let body = body.fill(if on { c.accent_soft } else { sunken(theme) }).border(1.0, if on { c.accent } else { c.tint_2 }).cursor(Cursor::Pointer);
        headless::RadioItem::new(*name, *name).visual(ring(if on { body } else { body.hover_border(c.tint_3) }, theme).child(icon))
    });
    let group = headless::RadioGroup::new("mod-set-icons").label(words.icon).selected_opt(ICONS.iter().position(|name| *name == form.icon)).items(icons);
    let group = group.on_select_tx(|app: &mut Atrium, _: usize, name: &str, _: &mut Tx| app.mod_windows.form.icon = name.to_owned());
    content = content.child(field(words.icon, group.container(row().w_full().flex_wrap().gap(sizes::SPACE_1)).build()));

    let paces = PACES.iter().map(|pace| {
        let said = (words.pace)(*pace as f64);
        let body = choice(format!("mod-set-pace-{pace}"), &said, *pace == form.refresh, true).grow(1.0).flex_basis(54.0).min_w(54.0);
        headless::RadioItem::new(pace.to_string(), said).visual(body)
    });
    let group = headless::RadioGroup::new("mod-set-paces").label(words.refresh_label).selected_opt(PACES.iter().position(|pace| *pace == form.refresh)).items(paces);
    let group = group.on_select_tx(|app: &mut Atrium, at: usize, _: &str, _: &mut Tx| app.mod_windows.form.refresh = PACES[at]);
    let hint = if form.refresh == 0 { words.refresh_never.to_owned() } else { (words.refresh_hint)(form.refresh as f64) };
    content = content.child(field(words.refresh_label, group.container(row().w_full().flex_wrap().gap(sizes::SPACE_1)).build()).child(small(hint)));

    // what its button does
    let triggers = triggers(app);
    let find = |id: &Option<String>| triggers.iter().find(|each| Some(&each.id) == id.as_ref());
    let runnable = find(&form.trigger).or_else(|| find(&of.trigger)).or(triggers.first());
    let runs = form.trigger.is_some();
    let half = |body: El| body.grow(1.0).flex_basis(0.0).min_w(0.0);
    let run = runnable.map_or_else(|| words.button_run_any.to_owned(), |trigger| (words.button_run)(&trigger.input.name));
    let mut run_body = half(choice("mod-set-button-run".to_owned(), &run, runs, runnable.is_some()));
    if runnable.is_none() {
        run_body = run_body.help(words.button_run_none);
    }
    let items = [
        headless::RadioItem::new("reload", words.button_reload).visual(half(choice("mod-set-button-reload".to_owned(), words.button_reload, !runs, true))),
        headless::RadioItem::new("run", run).disabled(runnable.is_none()).visual(run_body),
    ];
    let picked = runnable.map(|trigger| trigger.id.clone());
    let group = headless::RadioGroup::new("mod-set-button").label(words.button).selected_opt(Some(usize::from(runs))).items(items);
    let group = group.on_select_tx(move |app: &mut Atrium, at: usize, _: &str, _: &mut Tx| app.mod_windows.form.trigger = picked.clone().filter(|_| at == 1));
    let mut button = field(words.button, group.container(row().w_full().gap(sizes::SPACE_1)).build());
    if runs && triggers.len() > 1 {
        let options = triggers.iter().map(|each| Opt::new(&each.id, &each.input.name)).collect();
        let pick = select("mod-set-trigger", words.button_pick, options, form.trigger.as_deref(), form.picking).tall().list_width(360.0);
        let pick =
            pick.on_open(|app: &mut Atrium, open, _| app.mod_windows.form.picking = open).on_choose(|app: &mut Atrium, id, _| app.mod_windows.form.trigger = Some(id.to_owned()));
        button = button.child(pick.build(theme, &mut layer));
    }
    content = content.child(button.child(small(if runs { words.button_run_hint } else { words.button_reload_hint }.to_owned())));

    // the variables
    let env = env(app);
    let key = icons::sized(icons::key(), sizes::ICON_SM).color(c.text_muted);
    let mut variables = field(words.env, row().w_full().gap(sizes::SPACE_2).items_start().child(key).child(small(words.env_hint.to_owned()).grow(1.0).min_w(0.0)));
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
    content = content.child(variables);

    // as tall as the page, the drawer has its buttons at the foot
    if drawer {
        content = content.grow(1.0);
    }

    // its foot
    let edited = id.to_owned();
    let agent =
        Button::new("mod-set-agent", words.edit_with_agent).icon(icons::sparkles()).on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.edit_mod(&edited)));
    let foot = row().w_full().px(sizes::SPACE_4).py(sizes::SPACE_3).gap(sizes::SPACE_2).items_center().child(agent.build(theme)).child(el().grow(1.0));
    let foot = foot.child(Button::new("mod-set-cancel", words.cancel).on_press(leave).build(theme));
    let foot = foot.child(Button::new("mod-set-save", words.save).tone(Tone::Primary).disabled(typed.is_empty() || env.is_none()).on_press(save).build(theme));

    let line = || el().w_full().h(1.0).fill(c.tint_2);
    let whole = col().w_full().min_h(0.0).shrink().role("form").label((words.title)(&of.name)).child(head).child(line()).child(content).child(line()).child(foot);
    let whole = if drawer { whole.h_full() } else { whole };
    if layer.is_empty() { whole } else { over(whole, layer) }
}
