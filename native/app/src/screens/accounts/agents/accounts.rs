//! The agents found or added, as accounts of the settings: their rows in the list, their sheet, and who draws the images.

use rune::time::LocalTime;
use rune::{Cursor, Cx, El, Key, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{TimeWords, capitalized};
use snowkite_core::protocol::{ClientMessage, Preferences, WorkerDetails, WorkerLimit, WorkerSignIn};
use snowkite_core::rules::custom_command::{MAX_CUSTOM_COMMAND, parse_custom_command};
use snowkite_core::rules::js;
use snowkite_core::rules::providers::{AccountKind, IMAGE_AGENTS, account_base, account_kind, added_agent, agent_clis, image_order, is_built_in, tells_usage};
use snowkite_core::state::accounts::agents::{agent_default, agent_name, worker_limit};
use snowkite_core::state::accounts::catalog::without_agent;
use snowkite_core::state::accounts::windows::live_limits;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::list::queue::agent_on;
use snowkite_core::words::{language, t};

use super::catalog::copied;
use super::{actions, another, badge, command_error, hold, make_default, muted, node_text, now, preferences, recheck, set, stack, status};
use crate::kit::frames::line;
use crate::kit::{Button, Dialog, Field, Opt, Popover, Tone, icon_button, over, select, switch};
use crate::screens::accounts::claude::panel::{automations, tag};
use crate::screens::accounts::claude::relay;
use crate::screens::accounts::claude::usage::agent_row as usage_row;
use crate::screens::accounts::roster::{self, Entry};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::settings::main::look;
use crate::screens::shared::marks::account_meter;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MAX_NAME: usize = 30;
const MAX_MODEL: usize = 100;
pub(super) const MAX_KEY: usize = 500;
/// A field, a menu of a row.
const CONTROL: f32 = 256.0;
const TITLE: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);

/// A line saved when it is left or at Enter, not at each key.
#[derive(Default)]
struct Line {
    edit: TextEdit,
    /// what the settings have
    saved: String,
}

impl Line {
    fn of(saved: &str) -> Self {
        let mut line = Self { saved: saved.to_owned(), ..Self::default() };
        line.edit.replace_text(saved);
        line
    }

    fn typed(&self) -> bool {
        self.edit.text != self.saved
    }

    /// Changed elsewhere: shown, unless something is being typed here.
    fn follow(&mut self, saved: &str) {
        if !self.typed() && self.saved != saved {
            self.edit.replace_text(saved);
        }
        saved.clone_into(&mut self.saved);
    }
}

/// What an agent's sheet keeps while it is open.
#[derive(Default)]
pub(super) struct Sheet {
    name: Line,
    command: Line,
    model: Line,
    /// of another account of an agent, never told back: an empty line keeps the one it has
    key: Line,
    models: bool,
    /// its account is about to be removed: the button asks once more
    sure: bool,
}

impl Sheet {
    fn of(cli: &str, preferences: &Preferences) -> Self {
        let added = added_agent(preferences.agents.as_deref().unwrap_or_default(), cli);
        Self {
            name: Line::of(added.map_or("", |agent| &agent.name)),
            command: Line::of(added.and_then(|agent| agent.command.as_ref()).map_or("", |command| command.as_str())),
            model: Line::of(&agent_model(cli, preferences)),
            key: Line::default(),
            models: false,
            sure: false,
        }
    }

    fn typed(&self) -> bool {
        self.name.typed() || self.command.typed() || self.model.typed() || self.key.typed()
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Name,
    Command,
    Model,
    Key,
}

impl Part {
    fn line(self, sheet: &mut Sheet) -> &mut Line {
        match self {
            Self::Name => &mut sheet.name,
            Self::Command => &mut sheet.command,
            Self::Model => &mut sheet.model,
            Self::Key => &mut sheet.key,
        }
    }

    fn most(self) -> usize {
        match self {
            Self::Name => MAX_NAME,
            Self::Command => MAX_CUSTOM_COMMAND,
            Self::Model => MAX_MODEL,
            Self::Key => MAX_KEY,
        }
    }
}

/// The model an agent runs on when nothing else names one, "" for its own (`agentModel`, shared/protocol.ts).
fn agent_model(cli: &str, preferences: &Preferences) -> String {
    let named = match cli {
        "codex" => &preferences.codex_model,
        "gemini" => &preferences.gemini_model,
        "kimi" => &preferences.kimi_model,
        "opencode" => &preferences.opencode_model,
        _ => return added_agent(preferences.agents.as_deref().unwrap_or_default(), cli).map(|agent| agent.model.clone()).unwrap_or_default(),
    };
    named.clone().unwrap_or_default()
}

/// The settings to change for an agent to be on or off, or on another model (`agentChange`, shared/protocol.ts).
fn agent_change(cli: &str, preferences: &Preferences, on: Option<bool>, model: Option<String>) -> Preferences {
    let mut change = Preferences::default();
    match cli {
        "codex" => (change.codex_worker, change.codex_model) = (on, model),
        "gemini" => (change.gemini_worker, change.gemini_model) = (on, model),
        "kimi" => (change.kimi_worker, change.kimi_model) = (on, model),
        "opencode" => (change.opencode_worker, change.opencode_model) = (on, model),
        _ => {
            let mut agents = preferences.agents.clone().unwrap_or_default();
            if let Some(agent) = agents.iter_mut().find(|agent| agent.id == cli) {
                agent.on = on.unwrap_or(agent.on);
                agent.model = model.unwrap_or(std::mem::take(&mut agent.model));
            }
            change.agents = Some(agents);
        }
    }
    change
}

/// Saves what was typed in a line: true when nothing is left to save.
fn save(app: &mut Snowkite, cli: &str, part: Part, tx: &mut Tx) -> bool {
    let Some(line) = app.agents.sheets.get_mut(cli).map(|sheet| part.line(sheet)) else { return true };
    if !line.typed() {
        return true;
    }
    let typed = line.edit.text.clone();
    if part == Part::Key {
        let key = js::trim(&typed).to_owned();
        let sent = key.is_empty() || app.act(tx, |desk| desk.send(&ClientMessage::AgentAccountKey { cli: cli.to_owned(), key: key.into() }));
        if let Some(sheet) = app.agents.sheets.get_mut(cli).filter(|_| sent) {
            sheet.key = Line::default();
        }
        return sent;
    }
    let known = preferences(app);
    let change = match part {
        Part::Key => return true,
        Part::Model => agent_change(cli, known, None, Some(typed.clone())),
        // an agent keeps its command: an empty line is not one
        Part::Command if js::trim(&typed).is_empty() => return true,
        Part::Name | Part::Command => {
            let mut agents = known.agents.clone().unwrap_or_default();
            let Some(agent) = agents.iter_mut().find(|agent| agent.id == cli) else { return true };
            if part == Part::Name {
                agent.name.clone_from(&typed);
            } else {
                agent.command = Some(typed.clone().into());
            }
            Preferences { agents: Some(agents), ..Preferences::default() }
        }
    };
    let sent = set(app, change, tx);
    if let Some(line) = app.agents.sheets.get_mut(cli).map(|sheet| part.line(sheet)).filter(|_| sent) {
        line.saved = typed;
    }
    sent
}

fn open(app: &mut Snowkite, cli: &str) {
    let fresh = Sheet::of(cli, preferences(app));
    app.agents.sheets.entry(cli.to_owned()).or_insert(fresh);
    app.agents.sheet = Some(cli.to_owned());
}

/// Closes the sheet: what is typed is saved, or kept for the next time when it cannot be.
pub(super) fn close(app: &mut Snowkite, tx: &mut Tx) {
    let Some(cli) = app.agents.sheet.take() else { return };
    if [Part::Name, Part::Command, Part::Model, Part::Key].into_iter().all(|part| save(app, &cli, part, tx)) {
        app.agents.sheets.remove(&cli);
    }
}

fn remove(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    if set(app, without_agent(preferences(app), cli), tx) {
        app.agents.sheets.remove(cli);
        if app.agents.sheet.as_deref() == Some(cli) {
            app.agents.sheet = None;
        }
    }
}

/// Asks once more, then forgets another account of an agent, its sign-in with it.
fn remove_account(app: &mut Snowkite, cli: &str, tx: &mut Tx) {
    let Some(sheet) = app.agents.sheets.get_mut(cli) else { return };
    if !std::mem::replace(&mut sheet.sure, true) {
        return;
    }
    if app.act(tx, |desk| desk.send(&ClientMessage::RemoveAgentAccount { cli: cli.to_owned() })) {
        app.agents.sheets.remove(cli);
        app.agents.sheet = None;
    }
}

/// The settings changed, here or elsewhere.
pub(super) fn follow(app: &mut Snowkite) {
    let known = preferences(app);
    let there: Vec<(String, Sheet)> = app
        .agents
        .sheets
        .keys()
        .filter(|cli| is_built_in(cli) || added_agent(known.agents.as_deref().unwrap_or_default(), cli).is_some())
        .map(|cli| (cli.clone(), Sheet::of(cli, known)))
        .collect();
    app.agents.sheets.retain(|cli, _| there.iter().any(|(each, _)| each == cli));
    for (cli, now) in there {
        if let Some(sheet) = app.agents.sheets.get_mut(&cli) {
            for (line, now) in [(&mut sheet.name, now.name), (&mut sheet.command, now.command), (&mut sheet.model, now.model)] {
                line.follow(&now.saved);
            }
        }
    }
    let open = app.agents.sheet.take().filter(|cli| app.agents.sheets.contains_key(cli));
    // closed, and nothing left to save
    app.agents.sheets.retain(|cli, sheet| open.as_ref() == Some(cli) || sheet.typed());
    app.agents.sheet = open;
}

/// How an agent stands: signed in, signed out and what to run, not found, or off.
fn hint(app: &Snowkite, cli: &str) -> String {
    let words = &t().common.accounts.agents;
    let rows = &t().settings.prefs.rows;
    let known = preferences(app);
    if !agent_on(cli, known) {
        return words.off.to_owned();
    }
    if lacks_node(app, cli) {
        return (words.needs_node)(&agent_name(cli, known));
    }
    if let Some(base) = account_base(cli) {
        let said = &words.account;
        return match status(app).get(cli) {
            Some(WorkerSignIn::Ready) => (words.ready)(details(app, cli).and_then(|details| details.plan.as_deref()).map(capitalized).as_deref()),
            Some(_) if account_kind(&base) == Some(AccountKind::Key) => said.key_missing.to_owned(),
            Some(_) => t().common.accounts.signed_out.to_owned(),
            None => (said.missing)(&agent_name(&base, known)),
        };
    }
    let (signed_out, missing) = match cli {
        "codex" => (rows.codex_worker.signed_out, Some(rows.codex_worker.missing)),
        "gemini" => (rows.gemini_worker.signed_out, Some(rows.gemini_worker.missing)),
        "kimi" => (rows.kimi_worker.signed_out, Some(rows.kimi_worker.missing)),
        "opencode" => (rows.opencode_worker.signed_out, Some(rows.opencode_worker.missing)),
        _ => (words.signed_out, None),
    };
    match status(app).get(cli) {
        Some(WorkerSignIn::Ready) => {
            let plan = details(app, cli).and_then(|details| details.plan.as_deref()).map(capitalized);
            (words.ready)(plan.as_deref())
        }
        Some(_) => signed_out.to_owned(),
        None => missing
            .unwrap_or_else(|| {
                let command = added_agent(known.agents.as_deref().unwrap_or_default(), cli).and_then(|agent| agent.command.as_ref());
                match command.map(|command| parse_custom_command(command)) {
                    None => words.on_computer,
                    Some(Ok(_)) => words.not_found,
                    Some(Err(error)) => command_error(error),
                }
            })
            .to_owned(),
    }
}

fn details<'a>(app: &'a Snowkite, cli: &str) -> Option<&'a WorkerDetails> {
    app.state.store.home(None).worker_details.get(cli)
}

fn lacks_node(app: &Snowkite, cli: &str) -> bool {
    app.state.store.home(None).lacks_node(cli)
}

fn ready(app: &Snowkite, cli: &str) -> bool {
    status(app).get(cli) == Some(&WorkerSignIn::Ready)
}

/// "today at 19:40", "Monday at 14:00": `help::format::reset_label` on the system's clock, whose time zone only the
/// core's own library reads. Both in milliseconds.
fn reset_label(at: f64, now: f64, zone: fn(i64) -> LocalTime) -> String {
    // the server says some in seconds
    let at = if at < 1e12 { at * 1000.0 } else { at } as i64;
    let (then, today) = (zone(at), zone(now as i64));
    let day_of = |ms: i64, time: LocalTime| (ms.div_euclid(1000) + i64::from(time.offset)).div_euclid(86_400);
    let day = day_of(at, then);
    let name = match day - day_of(now as i64, today) {
        ..=0 => Words.today(),
        1 => Words.tomorrow(),
        2..7 => {
            let french = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
            let english = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
            // 1 January 1970 was a Thursday
            (if language() == "fr" { french } else { english })[(day + 3).rem_euclid(7) as usize].to_owned()
        }
        _ => Words.on_date(then.day as u8, &format!("{:02}", then.month)),
    };
    Words.at(&name, &format!("{:02}:{:02}", then.hour, then.minute))
}

fn usage(key: &str, limit: &WorkerLimit, theme: &Theme) -> El {
    let window = (t().settings.prefs.rows.codex_worker.window)(limit.window_minutes);
    let label = format!("{window} · {}", reset_label(limit.resets_at, now(), LocalTime::at));
    account_meter(key, &label, Some(js::round(limit.percent)), None, theme)
}

/// An agent found or added, as a row of the list; none for one not installed, which is only in the catalogue.
pub fn entry(app: &Snowkite, cli: &str) -> Option<Entry> {
    let known = preferences(app);
    let missing = !status(app).contains_key(cli);
    let needs_node = lacks_node(app, cli);
    if missing && !needs_node && added_agent(known.agents.as_deref().unwrap_or_default(), cli).is_none() {
        return None;
    }
    let theme = &app.look.theme;
    let words = &t().common.accounts;
    let name = agent_name(cli, known);
    let limit = if ready(app, cli) { worker_limit(details(app, cli), now()) } else { None };
    let default = agent_default(known, status(app)).as_deref() == Some(cli);
    let tags = [default.then(|| tag(words.is_default, false, theme)), limit.filter(|limit| limit.percent >= 90.0).map(|_| tag(words.near_limit, true, theme))];
    let used = usage_row(app, cli, false, now());
    let id = cli.to_owned();
    let more = icon_button("more", (words.more)(&name), icons::more()).build(theme);
    Some(Entry {
        key: format!("setting-agent-{cli}"),
        badge: badge(cli, missing, 36.0, &theme.colors),
        title: roster::title(&name, tags.into_iter().flatten().collect(), theme),
        // the sentence about Node is read whole, with its link; the others keep to one line
        meta: vec![if needs_node { node_text(&hint(app, cli), sizes::SMALL.lh(17.0), theme) } else { roster::meta(&hint(app, cli), theme) }],
        note: used.note.clone().filter(|_| ready(app, cli)).map(|note| text(note).font(sizes::SMALL).color(theme.colors.text_faint).wrap()),
        used,
        menu: menu_under(format!("agent-{cli}"), more, move |app| row_menu(app, &id)),
        under: None,
        name,
    })
}

fn row_menu(app: &Snowkite, cli: &str) -> MenuItems {
    let words = &t().common.accounts;
    let known = preferences(app);
    let mut menu = MenuItems::new((words.more)(&agent_name(cli, known)));
    if ready(app, cli) && agent_default(known, status(app)).as_deref() != Some(cli) {
        let cli = cli.to_owned();
        menu = menu.item(Item::new(words.make_default).key("default").icon(icons::star()).on_select(move |app, tx| make_default(app, &cli, tx)));
    }
    let id = cli.to_owned();
    menu = menu.item(Item::new(words.agents.settings).key("agent-settings").icon(icons::settings()).on_select(move |app, _| open(app, &id)));
    if account_base(cli).is_none() && status(app).contains_key(cli) {
        let base = cli.to_owned();
        let add = Item::new(words.agents.add_account).key("another").icon(icons::plus());
        menu = menu.item(if account_kind(cli).is_some() {
            add.on_select(move |app: &mut Snowkite, tx| another::open(app, &base, tx))
        } else {
            let said = &words.agents.account;
            add.disabled(true).help(if cli == "opencode" { said.opencode.to_owned() } else { (said.only_one)(&agent_name(cli, known)) })
        });
    }
    if let Some(standing) = roster::standing(app, cli).filter(|standing| standing.up || standing.down) {
        let step = |by: isize| {
            let id = cli.to_owned();
            move |app: &mut Snowkite, tx: &mut Tx| relay::step(app, &id, by, tx)
        };
        menu = menu.item(Item::new(words.agents.move_up).key("up").icon(icons::chevron_up()).disabled(!standing.up).on_select(step(-1)));
        menu = menu.item(Item::new(words.agents.move_down).key("down").icon(icons::chevron_down()).disabled(!standing.down).on_select(step(1)));
    }
    if is_built_in(cli) || account_base(cli).is_some() {
        return menu;
    }
    let id = cli.to_owned();
    menu.item(Item::new(words.agents.remove_custom).key("remove").icon(icons::remove()).danger(true).apart(false).on_select(move |app, tx| remove(app, &id, tx)))
}

/// The sheet of an agent: its usage, its switch, its model, and the name and the command of one the user added.
pub(super) fn sheet(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let cli = app.agents.sheet.as_deref()?;
    let sheet = app.agents.sheets.get(cli)?;
    let theme = &app.look.theme;
    let words = &t().common.accounts.agents;
    let known = preferences(app);
    let name = agent_name(cli, known);
    let command = added_agent(known.agents.as_deref().unwrap_or_default(), cli).is_some_and(|agent| agent.command.is_some());
    let mut layer = vec![];

    let limits = if ready(app, cli) { details(app, cli).map(|details| live_limits(&details.limits, now())).unwrap_or_default() } else { vec![] };
    let usage = (!limits.is_empty()).then(|| stack(8.0).children(limits.iter().enumerate().map(|(at, limit)| usage(&format!("agent-window-{at}"), limit, theme))));

    let base = account_base(cli);
    let silent = (ready(app, cli) && limits.is_empty()).then(|| {
        let said = if tells_usage(cli) { t().common.accounts.no_usage.to_owned() } else { (words.no_usage)(&name) };
        muted(&said, sizes::SMALL, theme)
    });
    let mut card = col().w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(theme.colors.node).border(1.0, theme.colors.border);
    let field = |key: &str, part: Part, line: &Line, name: &str, placeholder: &str| line_field(cli, key, part, line, name, placeholder);
    if let Some(base) = &base {
        let own = field("agent-name", Part::Name, &sheet.name, words.name, words.name_placeholder).build(theme);
        card = card.child(sheet_row(icons::r#type(), words.name, words.name_hint, col().w(CONTROL).child(own), false, theme)).child(line(theme));
        if account_kind(base) == Some(AccountKind::Key) {
            let key = field("agent-key", Part::Key, &sheet.key, words.account.key, if ready(app, cli) { words.account.key_kept } else { "" }).secret().build(theme);
            card = card.child(sheet_row(icons::key(), words.account.key, words.account.key_hint, col().w(CONTROL).child(key), false, theme)).child(line(theme));
        } else if let Some(run) = details(app, cli).and_then(|details| details.sign_in.as_deref()).filter(|_| !ready(app, cli)) {
            let run = copied(app, 1, "", run);
            card = card.child(sheet_row(icons::terminal(), words.sign_in, words.account.run, run, true, theme)).child(line(theme));
        }
    }
    if command {
        let own = field("agent-name", Part::Name, &sheet.name, words.name, words.name_placeholder).build(theme);
        card = card.child(sheet_row(icons::r#type(), words.name, words.name_hint, col().w(CONTROL).child(own), false, theme)).child(line(theme));
        let command = field("agent-command", Part::Command, &sheet.command, words.command, words.command_placeholder).code().build(theme);
        card = card.child(sheet_row(icons::terminal(), words.command, words.command_hint, command, true, theme)).child(line(theme));
    }
    let id = cli.to_owned();
    let on = switch("agent-use", (words.r#use)(&name), agent_on(cli, known)).on_change(move |app: &mut Snowkite, on, tx| {
        let change = agent_change(&id, preferences(app), Some(on), None);
        set(app, change, tx);
    });
    card = card.child(sheet_row(icons::power(), &(words.r#use)(&name), words.use_hint, on.build(theme), false, theme)).child(line(theme));
    let models = details(app, cli).map(|details| details.models.as_slice()).unwrap_or_default();
    let model = if models.is_empty() {
        field("agent-model", Part::Model, &sheet.model, words.model, words.model_placeholder).build(theme)
    } else {
        let chosen = agent_model(cli, known);
        let mut options = vec![Opt::new("", words.model_placeholder)];
        options.extend(models.iter().map(|model| Opt::new(&model.id, &model.name)));
        if !chosen.is_empty() && !models.iter().any(|model| model.id == chosen) {
            options.push(Opt::new(&chosen, &chosen));
        }
        let (id, own) = (cli.to_owned(), cli.to_owned());
        select("agent-model", words.model, options, Some(&chosen), sheet.models)
            .tall()
            .list_width(CONTROL)
            .on_open(move |app: &mut Snowkite, open, _| {
                if let Some(sheet) = app.agents.sheets.get_mut(&own) {
                    sheet.models = open;
                }
            })
            .on_choose(move |app: &mut Snowkite, model, tx| {
                let change = agent_change(&id, preferences(app), None, Some(model.to_owned()));
                set(app, change, tx);
            })
            .build(theme, &mut layer)
    };
    card = card.child(sheet_row(icons::sparkles(), words.model, words.model_hint, col().w(CONTROL).child(model), false, theme));

    let mut buttons = vec![];
    if command {
        let id = cli.to_owned();
        let press = move |app: &mut Snowkite, tx: &mut Tx| remove(app, &id, tx);
        buttons.push(Button::new("agent-remove", words.remove_custom).icon(icons::remove()).tone(Tone::Danger).on_press(press).build(theme));
    }
    if base.is_some() {
        let id = cli.to_owned();
        let name = if sheet.sure { words.account.remove_sure } else { words.account.remove };
        buttons.push(
            Button::new("agent-remove-account", name)
                .icon(icons::remove())
                .tone(Tone::Danger)
                .on_press(move |app: &mut Snowkite, tx: &mut Tx| remove_account(app, &id, tx))
                .build(theme),
        );
    }
    if ready(app, cli) && agent_default(known, status(app)).as_deref() != Some(cli) {
        let id = cli.to_owned();
        let press = move |app: &mut Snowkite, tx: &mut Tx| make_default(app, &id, tx);
        buttons.push(Button::new("agent-default", t().common.accounts.make_default).icon(icons::star()).on_press(press).build(theme));
    }
    if lacks_node(app, cli) || base.is_some() && !ready(app, cli) {
        buttons.push(recheck(app, "agent-recheck").build(theme));
    }
    buttons.push(Button::new("agent-done", words.done).tone(Tone::Primary).on_press(close).build(theme).autofocus());

    let dialog = Dialog::new("agent-sheet", &name)
        .child(node_text(&hint(app, cli), sizes::READING, theme))
        .on_close(close)
        .child(stack(16.0).children(usage).children(silent).child(card).children(base.is_none().then(|| muted(words.claude_only, sizes::READING, theme))).child(actions(buttons)));
    Some(over(dialog.build(theme, cx.window_size()), layer).absolute(0.0, 0.0).w_full().h_full())
}

fn line_field(cli: &str, key: &str, part: Part, line: &Line, name: &str, placeholder: &str) -> Field {
    let [edits, changes, enters, leaves] = [(); 4].map(|()| cli.to_owned());
    Field::new(key, name, &line.edit)
        .placeholder(placeholder)
        .tall()
        .on_edit(move |app: &mut Snowkite| &mut part.line(app.agents.sheets.entry(edits.clone()).or_default()).edit)
        .on_change(move |app: &mut Snowkite, _| {
            if let Some(sheet) = app.agents.sheets.get_mut(&changes) {
                hold(&mut part.line(sheet).edit, part.most());
            }
        })
        .on_submit(move |app: &mut Snowkite, tx| {
            save(app, &enters, part, tx);
        })
        .on_blur(move |app: &mut Snowkite, tx| {
            save(app, &leaves, part, tx);
        })
}

/// A setting in a dialog: its icon in a tile, its words, and its control on the right, or under them for a wide one.
fn sheet_row(icon: El, title: &str, hint: &str, control: El, wide: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let tile = row().size(32.0, 32.0).center().self_start().radius(sizes::RADIUS_SM).fill(c.tint_1).child(icons::sized(icon, sizes::ICON_MD).color(c.text_muted));
    let words = col().w_full().gap(2.0).child(text(title.to_owned()).font(TITLE).color(c.text).wrap()).child(muted(hint, sizes::SMALL, theme));
    let line = row().w_full().px(16.0).py(12.0).gap(12.0).items_start().child(tile);
    if wide {
        return line.child(col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(4.0).child(words).child(control));
    }
    line.items_center().child(col().grow(1.0).flex_basis(0.0).min_w(0.0).child(words)).child(control)
}

/// Why an agent that draws cannot be picked for the images.
fn blocked(app: &Snowkite, cli: &str) -> Option<&'static str> {
    let words = &t().common.accounts.agents.images;
    if lacks_node(app, cli) {
        return Some(t().onboarding.check.needs_node);
    }
    if !status(app).contains_key(cli) {
        return Some(words.not_found);
    }
    (!agent_on(cli, preferences(app))).then_some(words.off)
}

/// Which agent draws the pictures Claude is asked for, and whether another takes over: its rows, and its menu in `layer`.
fn image_rows(app: &Snowkite, phone: bool, layer: &mut Vec<El>) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().common.accounts.agents.images;
    let known = preferences(app);
    let usable: Vec<String> = IMAGE_AGENTS.iter().filter(|cli| blocked(app, cli).is_none()).map(|&cli| cli.to_owned()).collect();
    let chosen = match known.image_agent.as_deref() {
        Some("off") => "off",
        Some(cli) if usable.iter().any(|each| each == cli) => cli,
        _ => "auto",
    };
    let named = agent_name(chosen, known);
    let name = match chosen {
        "off" => words.none,
        "auto" => words.auto,
        _ => &named,
    };
    let mark = |id: &str| {
        let plain = |icon: El| el().size(24.0, 24.0).center().radius(12.0).fill(c.tint_2).child(icons::sized(icon, 14.0).color(c.text_muted)).a11y_hidden();
        match id {
            "off" => plain(icons::off()),
            "auto" => plain(icons::image()),
            cli => badge(cli, !status(app).contains_key(cli), 24.0, c),
        }
    };
    let open = app.agents.images;
    let said = format!("{}: {name}", words.who);
    let body = row().key("agent-images").w(CONTROL).h(sizes::CONTROL).pl(4.0).pr(12.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line);
    let body = body.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(mark(chosen));
    let body = body.child(text(name.to_owned()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden());
    let body = body.child(icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted));
    let toggle = move |app: &mut Snowkite, _: &mut Tx| app.agents.images = !open;
    let button = headless::Button::new(body).label(said).on_press(toggle).build().expanded(open);

    let menu = || {
        let heading = |words: &str| row().w_full().px(8.0).pt(4.0).pb(8.0).child(muted(words, sizes::SMALL, theme));
        let line = || el().mx(8.0).my(4.0).h(1.0).fill(c.tint_2);
        let choice = |id: &'static str, name: &str, meta: &str, off: bool| {
            let on = chosen == id;
            let said = col().grow(1.0).flex_basis(0.0).min_w(0.0).child(text(name.to_owned()).font(TITLE).color(c.text).truncate());
            let said = said.child(text(meta.to_owned()).font(sizes::SMALL.lh(18.0)).color(c.text_muted).wrap().w_full());
            let body = row().key(format!("agent-images-{id}")).w_full().padding(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).no_focus_ring();
            let body = body.child(if off { mark(id).opacity(0.5) } else { mark(id) }).child(if off { said.opacity(0.5) } else { said }.a11y_hidden());
            let body = body.children(on.then(|| icons::sized(icons::check(), sizes::ICON_MD).color(c.text)));
            let body = if on { body.fill(c.tint_2) } else { body };
            let body = if off { body } else { body.cursor(Cursor::Pointer).hover_fill(c.tint_2).focus_fill(c.tint_2) };
            let pick = move |app: &mut Snowkite, tx: &mut Tx| {
                app.agents.images = false;
                tx.return_focus("agent-images", true);
                set(app, Preferences { image_agent: Some(id.to_owned()), ..Preferences::default() }, tx);
            };
            headless::Button::new(body).label(name.to_owned()).description(meta.to_owned()).disabled(off).on_press(pick).build().role("menuitemradio").checked(on)
        };
        let automatic: Vec<String> =
            image_order(Some("auto"), None, known.provider_fallback_order.as_deref().unwrap_or_default(), &usable).iter().map(|cli| agent_name(cli, known)).collect();
        let order = if automatic.is_empty() { words.none_ready.to_owned() } else { (words.auto_order)(&automatic) };
        let mut menu = col().w(288.0).gap(2.0).role("menu").label(words.who).on_key(arrows);
        menu = menu.child(heading(words.who)).child(choice("off", words.none, words.none_hint, false)).child(choice("auto", words.auto, &order, false)).child(line());
        for cli in IMAGE_AGENTS {
            let tool = match cli {
                "codex" => words.tool.codex,
                "gemini" => words.tool.gemini,
                _ => words.tool.opencode,
            };
            let why = blocked(app, cli);
            let meta = why.unwrap_or(if status(app).get(cli) == Some(&WorkerSignIn::SignedOut) { words.signed_out } else { tool });
            menu = menu.child(choice(cli, &agent_name(cli, known), meta, why.is_some()));
        }
        let others: Vec<String> = agent_clis(known.agents.as_deref().unwrap_or_default())
            .iter()
            .filter(|cli| !IMAGE_AGENTS.contains(&cli.as_str()) && status(app).contains_key(*cli))
            .map(|cli| agent_name(cli, known))
            .collect();
        if others.is_empty() { menu } else { menu.child(line()).child(heading(&(words.others)(&others))) }
    };
    let who = Popover::new("agent-images-menu", words.who, button, open).on_close(|app: &mut Snowkite, _| app.agents.images = false).content(menu).build(theme, layer);

    let fixed = chosen == "auto" || chosen == "off";
    let relay = switch("agent-images-relay", words.relay, known.image_relay != Some(false)).on_change(|app: &mut Snowkite, on, tx| {
        set(app, Preferences { image_relay: Some(on), ..Preferences::default() }, tx);
    });
    let setting = |id: &str, title: &str, hint: &str, control: El| look::Row::new(id, title).hint(hint, theme).control(control);
    let mut rows = vec![setting("imageAgent", words.who, words.who_hint, who).build(theme, phone, false)];
    // automatic always hands over, and with none there is nothing to
    rows.extend((!fixed).then(|| setting("imageRelay", words.relay, words.relay_hint, relay.build(theme)).beside().build(theme, phone, false)));
    rows
}

/// The arrows go from one choice of an open menu to the next, as Tab does.
fn arrows(_: &mut Snowkite, event: &rune::KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Down => tx.focus_next_in("agent-images-menu-content", true),
        Key::Up => tx.focus_previous_in("agent-images-menu-content", true),
        _ => return false,
    }
    true
}

/// What accounts and agents are for besides sessions, under the list of the settings: automations and images.
pub fn signed_in(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let phone = cx.window_width() <= look::PHONE;
    let mut layer = vec![];
    let mut rows: Vec<El> = automations(app, cx).into_iter().collect();
    rows.extend(image_rows(app, phone, &mut layer));
    over(look::group("uses", Some(t().common.accounts.uses), look::rows(rows, theme, phone), false, theme, phone), layer)
}

#[cfg(test)]
mod tests {
    use rune::time::LocalTime;
    use snowkite_core::words;

    use super::reset_label;

    #[test]
    fn a_reset_is_said_by_its_day() {
        words::follow(Some("en"));
        // Monday 14 December 2026, 23:30 one hour east of Greenwich
        let (now, hour) = (1_797_287_400_000.0, 3_600_000.0);
        let label = |hours: f64| reset_label(now + hours * hour, now, |at| LocalTime::at_offset(at, 3600));
        assert_eq!(label(0.25), "today at 23:45");
        assert_eq!(label(1.0), "tomorrow at 00:30");
        assert_eq!(label(48.0), "Wednesday at 23:30");
        assert!(label(24.0 * 9.0).contains("12"), "{}", label(24.0 * 9.0));
        assert_eq!(reset_label((now + 48.0 * hour) / 1000.0, now, |at| LocalTime::at_offset(at, 3600)), "Wednesday at 23:30", "in seconds");
        words::follow(Some("fr"));
        assert!(label(48.0).starts_with("mercredi"));
    }
}
