//! The settings of a mod (`src/command/ModSettings.tsx`): its name, what it wears, when it refreshes, what
//! its button does, the variables its page reads.

use std::collections::BTreeMap;

use rune::tok::TextStyle;
use rune::{Color, Cursor, Cx, El, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, Mod, ModEnvValue, ModFileAccess, ModIcon, ModSettings};
use snowkite_core::rules::js;
use snowkite_core::rules::mods::tool_of_mod;
use snowkite_core::words::t;

use super::listed;
use crate::icons::tools::{has_logo, mod_mark};
use crate::kit::fields::Field;
use crate::kit::over::{Opt, over, select};
use crate::kit::{Button, Tone, icon_button, ring};
use crate::screens::mods::connect::{self, account_name};
use crate::screens::mods::files;
use crate::screens::mods::page::{Picker, picker as pick_icon};
use crate::screens::questions::{KeyRows, secret_rows};
use crate::screens::shared::marks::can;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// Where the rows of the variables are kept.
pub(super) const ROWS: &str = "mod-settings-keys";
/// `MOD_REFRESH`, `MAX_MOD_NAME` and `MAX_MOD_DESCRIPTION`, shared/mods.ts.
const PACES: [u64; 7] = [0, 60, 300, 900, 1800, 3600, 21600];
const MAX_NAME: usize = 40;
const MAX_DESCRIPTION: usize = 120;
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

/// The ground of the choices.
fn sunken(theme: &Theme) -> Color {
    theme.colors.shade_2
}

/// The choice of what the mod wears.
pub fn picker(app: &mut Snowkite) -> &mut Picker {
    &mut app.mod_windows.form.picker
}

/// A list or a search of the settings has an Escape of its own.
pub fn takes_escape(app: &Snowkite) -> bool {
    app.mod_windows.form.picking || app.mod_windows.form.picker.searching()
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
    let c = &theme.colors;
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
        let away = Button::new("mod-set-disconnect", words.disconnect).tone(Tone::Quiet).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.send(&ClientMessage::DisconnectMod { id: id.clone() }));
        });
        let change = tool_of_mod(service).map(|_| Button::new("mod-set-change", words.change).small().on_press(connect).build(theme));
        row().gap(sizes::SPACE_1).shrink_by(0.0).children(change).child(away.build(theme))
    } else {
        row().shrink_by(0.0).child(Button::new("mod-set-connect", words.connect).small().on_press(connect).build(theme))
    };
    let name = text(connect::name_of(service).to_owned()).font(sizes::BODY).color(c.text).nowrap();
    let with = with.map(|with| text(with).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0));
    let line = row().w_full().gap(sizes::SPACE_2).items_center().child(name).children(with).child(el().grow(1.0)).child(acts);
    let title = text(words.row).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_muted);
    Some(col().w_full().gap(sizes::SPACE_2).role("group").label(words.row).child(title.a11y_hidden()).child(line))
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
    let title = text(words.row).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(theme.colors.text_muted);
    Some(col().w_full().gap(sizes::SPACE_2).role("group").label(words.row).child(title.a11y_hidden()).children(lines.collect::<Vec<_>>()))
}

/// The settings of one mod, beside the page of the mods or in the drawer of the dashboards: those
/// `desk.open_mod_settings` opened.
pub fn settings(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let form = &app.mod_windows.form;
    let Some(of) = listed(app, id).filter(|_| form.id.as_deref() == Some(id)) else { return el() };
    let (words, theme) = (&t().mods.settings_view, &app.look.theme);
    let c = &theme.colors;
    let mut layer = vec![];
    let small = |said: String| text(said).font(sizes::SMALL).color(c.text_muted).wrap();
    let named = |name: &str| text(name.to_owned()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text_muted);
    let field = |name: &str, control: El| col().w_full().gap(sizes::SPACE_2).child(named(name).a11y_hidden()).child(control);

    // its head
    let look = &form.picker.look;
    let badge = mod_mark(of.catalog.as_ref().map(|origin| origin.id.as_str()), &look.icon, look.logo.as_deref(), sizes::ICON_MD, c.text);
    let badge = row().size(32.0, 32.0).center().radius(sizes::RADIUS_MD).fill(sunken(theme)).border(1.0, c.tint_2).child(badge);
    let typed = js::trim(&form.name.text);
    let title = (words.title)(if typed.is_empty() { &of.name } else { typed });
    let head = row().w_full().h(48.0).shrink_by(0.0).pl(sizes::SPACE_4).pr(10.0).gap(sizes::SPACE_2).items_center().fill(c.head);
    let head = head.child(badge).child(text(title).font(sizes::STRONG).color(c.text).truncate().grow(1.0).min_w(0.0).role("heading"));
    let head = head.child(icon_button("mod-set-close", words.close, icons::close()).on_press(leave).build(theme));

    // its fields
    let name = Field::new("mod-set-name", words.name, &form.name).on_change(|app: &mut Snowkite, _| cut(&mut app.mod_windows.form.name, MAX_NAME)).on_submit(save);
    let description = Field::new("mod-set-description", words.description, &form.description).placeholder(words.description_placeholder);
    let description = description.on_change(|app: &mut Snowkite, _| cut(&mut app.mod_windows.form.description, MAX_DESCRIPTION)).on_submit(save);
    let mut content = col().key("mod-set-content").w_full().min_h(0.0).shrink().padding(sizes::SPACE_4).gap(sizes::SPACE_4).scroll(ScrollSpec::default());
    content = content.children(service(app, of)).children(outside(app, of));
    content = content.child(field(words.name, name.tall().on_edit(|app: &mut Snowkite| &mut app.mod_windows.form.name).build(theme)));
    content = content.child(field(words.description, description.tall().on_edit(|app: &mut Snowkite| &mut app.mod_windows.form.description).build(theme)));

    let choice = |key: String, said: &str, on: bool| {
        let ink = if on { c.accent } else { c.text };
        let said = text(said.to_owned()).key("words").font(sizes::BODY).color(ink).truncate().shrink().a11y_hidden();
        let body = row().key(key).h(sizes::HEIGHT_LARGE).px(sizes::SPACE_2).center().radius(sizes::RADIUS_MD).fill(if on { c.accent_soft } else { sunken(theme) });
        let body = ring(body.border(1.0, if on { c.accent } else { c.tint_2 }), theme).child(said);
        body.cursor(Cursor::Pointer).hover_border(if on { c.accent } else { c.tint_3 })
    };

    if !official(of) {
        content = content.child(pick_icon(app, &form.picker, picker, cx));
    }

    let paces = PACES.iter().map(|pace| {
        let said = (words.pace)(*pace as f64);
        let body = choice(format!("mod-set-pace-{pace}"), &said, *pace == form.refresh).grow(1.0).flex_basis(60.0).min_w(60.0);
        headless::RadioItem::new(pace.to_string(), said).visual(body)
    });
    let group = headless::RadioGroup::new("mod-set-paces").label(words.refresh_label).selected_opt(PACES.iter().position(|pace| *pace == form.refresh)).items(paces);
    let group = group.on_select_tx(|app: &mut Snowkite, at: usize, _: &str, _: &mut Tx| app.mod_windows.form.refresh = PACES[at]);
    let hint = if form.refresh == 0 { words.refresh_never.to_owned() } else { (words.refresh_hint)(form.refresh as f64) };
    content = content.child(field(words.refresh_label, group.container(row().w_full().flex_wrap().gap(sizes::SPACE_1)).build()).child(small(hint)));

    // what its button does
    let triggers = triggers(app);
    let find = |id: &Option<String>| triggers.iter().find(|each| Some(&each.id) == id.as_ref());
    // one it is linked to in some way; with none, the button only reloads and nothing is to be chosen
    if let Some(linked) = find(&form.trigger).or_else(|| find(&of.refresh_trigger)).or_else(|| find(&of.trigger)) {
        let runs = form.trigger.is_some();
        let half = |body: El| body.grow(1.0).flex_basis(0.0).min_w(0.0);
        let run = (words.button_run)(&linked.input.name);
        let run_body = half(choice("mod-set-button-run".to_owned(), &run, runs));
        let items = [
            headless::RadioItem::new("reload", words.button_reload).visual(half(choice("mod-set-button-reload".to_owned(), words.button_reload, !runs))),
            headless::RadioItem::new("run", run).visual(run_body),
        ];
        let picked = linked.id.clone();
        let group = headless::RadioGroup::new("mod-set-button").label(words.button).selected_opt(Some(usize::from(runs))).items(items);
        let group = group.on_select_tx(move |app: &mut Snowkite, at: usize, _: &str, _: &mut Tx| app.mod_windows.form.trigger = (at == 1).then(|| picked.clone()));
        let mut button = field(words.button, group.container(row().w_full().gap(sizes::SPACE_1)).build());
        if runs && triggers.len() > 1 {
            let options = triggers.iter().map(|each| Opt::new(&each.id, &each.input.name)).collect();
            let pick = select("mod-set-trigger", words.button_pick, options, form.trigger.as_deref(), form.picking).tall().list_width(360.0);
            let pick = pick.on_open(|app: &mut Snowkite, open, _| app.mod_windows.form.picking = open);
            let pick = pick.on_choose(|app: &mut Snowkite, id, _| app.mod_windows.form.trigger = Some(id.to_owned()));
            button = button.child(pick.build(theme, &mut layer));
        }
        content = content.child(button.child(small(if runs { words.button_run_hint } else { words.button_reload_hint }.to_owned())));
    }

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
    // a mod of the catalogue that asks for none has none to add
    if of.catalog.is_none() || KeyRows::get(app, ROWS).is_some_and(|rows| rows.entries().iter().any(|entry| !entry.name.is_empty())) {
        content = content.child(variables);
    }

    // as tall as the page, its buttons at the foot
    content = content.grow(1.0);

    // its foot
    let edited = id.to_owned();
    let agent =
        Button::new("mod-set-agent", words.edit_with_agent).icon(icons::sparkles()).on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.edit_mod(&edited)));
    let foot = row().w_full().px(sizes::SPACE_4).py(sizes::SPACE_3).gap(sizes::SPACE_2).items_center().child(agent.build(theme)).child(el().grow(1.0));
    let foot = foot.child(Button::new("mod-set-cancel", words.cancel).on_press(leave).build(theme));
    let foot = foot.child(Button::new("mod-set-save", words.save).tone(Tone::Primary).disabled(typed.is_empty() || env.is_none()).on_press(save).build(theme));

    let line = || el().w_full().h(1.0).fill(c.tint_2);
    let whole = col().w_full().min_h(0.0).shrink().role("form").label((words.title)(&of.name)).child(head).child(line()).child(content).child(line()).child(foot);
    let whole = whole.h_full();
    if layer.is_empty() { whole } else { over(whole, layer) }
}
