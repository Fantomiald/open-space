//! What the editor draws in the panel: what the automation does and when, then all the rest under Advanced.

use rune::{Cursor, Cx, El, TextEdit, Tx, col, row, text};
use snowkite_core::help::format::{capitalized, home_relative};
use snowkite_core::protocol::{AccountInfo, AccountsBrowser, Effort, PermissionMode, Preferences, RunPlace, SpawnedPolicy, Trigger, TriggerInput, TriggerKind, TriggerScript};
use snowkite_core::rules::places::{DEFAULT_MAX_LIVE, shared_places};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::triggers::{ALL_PLUGINS, MAX_HOOK_RUNS, no_restrict};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::{mode_label, models};
use snowkite_core::state::teams::agents::run_options;
use snowkite_core::state::teams::triggers::Schedule;
use snowkite_core::state::teams::triggers::{SCRIPT_ONLY, folder_choices, schedule_of, starts_changed, with_condition};
use snowkite_core::words::t;

use super::draft::{Draft, error_words, proposed};
use super::fields::Text;
use super::{Ui, counted, create, edit_of, edited, history, kept, keys, schedule, script, try_hook, typed};
use crate::icons::marks::{ChatApp, chat_app};
use crate::kit::sheet;
use crate::kit::shown::{copy_button, copyable, save_note};
use crate::kit::{Button, Choice, Field, NumberField, Opt, Tone, chosen, digits, over, ring, segmented, select, switch};
use crate::screens::automations::board::clock::Clock;
use crate::screens::automations::board::{self, Tab, shell};
use crate::screens::menus::{FolderPickerProps, Item, MenuItems, folder_picker, menu_under};
use crate::screens::shared::marks::{agent_choices, agent_models, agent_select, offers_agents};
use crate::screens::shared::place;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The runs at once of a webhook, when it has no number of its own.
const RUNS: u64 = 3;
/// How many of its next starts are said.
const NEXTS: usize = 3;

const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
const PLACES: [&str; 3] = ["new", "worktree", "same"];
const SPAWNED: [SpawnedPolicy; 3] = [SpawnedPolicy::Close, SpawnedPolicy::Hide, SpawnedPolicy::Keep];
/// What a run may do without asking, by the names of the shortcuts (`ALLOW_PRESETS` of `shared/triggers.ts`).
const PRESETS: [(&str, &[&str]); 6] = [
    ("read", &["Read", "Grep", "Glob"]),
    ("edit", &["Edit", "Write"]),
    ("test", &["Bash(npm test *)", "Bash(npm run *)"]),
    ("commit", &["Bash(git add *)", "Bash(git commit *)"]),
    ("push", &["Bash(git push *)"]),
    ("pullRequest", &["Bash(gh pr create *)"]),
];

/// What the form is drawn from.
pub struct Form<'a> {
    pub app: &'a Snowkite,
    pub ui: &'a Ui,
    pub input: &'a TriggerInput,
    pub theme: &'a Theme,
    pub clock: Clock<'static>,
    draft: &'a Draft,
    /// the one that exists
    trigger: Option<&'a Trigger>,
    /// the lists that are open
    layer: Vec<El>,
}

/// It starts a session of its own: neither a pipeline nor a script run alone.
fn agentic(input: &TriggerInput) -> bool {
    input.team.is_empty() && !only(input)
}

fn only(input: &TriggerInput) -> bool {
    input.script.as_ref().is_some_and(|script| script.only)
}

/// Whether the open editor has the row to try the webhook.
pub fn may_try(app: &Snowkite) -> bool {
    app.editor.draft().is_some_and(|draft| draft.input.kind == TriggerKind::Webhook && agentic(&draft.input))
}

fn kind_icon(kind: &TriggerKind) -> El {
    if *kind == TriggerKind::Webhook { icons::webhook() } else { icons::clock() }
}

/// A group of the panel.
fn part(name: &str, count: Option<&str>, rows: Vec<El>, theme: &Theme) -> El {
    let count = count.map(|count| text(count.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted));
    place::panel_part(name, count, sheet::rows(rows, theme), theme)
}

/// A setting: its title, what it does, and its control beside them or, `wide`, under them.
struct Row<'a> {
    key: &'static str,
    title: &'a str,
    hint: Option<&'a str>,
    extra: Option<String>,
    wide: bool,
}

impl<'a> Row<'a> {
    fn new(key: &'static str, title: &'a str, hint: &'a str) -> Self {
        Self { key, title, hint: Some(hint).filter(|hint| !hint.is_empty()), extra: None, wide: false }
    }

    fn wide(key: &'static str, title: &'a str, hint: &'a str) -> Self {
        Self { wide: true, ..Self::new(key, title, hint) }
    }

    fn build(self, control: El, theme: &Theme) -> El {
        let line = sheet::Row::new(self.key, self.title).hint(self.hint.unwrap_or_default(), theme).hint(self.extra.as_deref().unwrap_or_default(), theme);
        let line = if self.wide { line.wide().control(control.w_full()) } else { line.control(control) };
        line.build(theme, false, false)
    }
}

fn sized(width: f32, control: El) -> El {
    col().w(width).child(control)
}

pub fn editor(app: &Snowkite, draft: &Draft, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let trigger = draft.id.as_ref().and_then(|id| app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == *id));
    let mut form = Form { app, ui: &app.editor.ui, input: &draft.input, theme, clock: Clock::at(app, app.editor.now), draft, trigger, layer: vec![] };
    let tab = board::tab(app);
    let mut body: Vec<El> = form.problem().into_iter().collect();
    body.extend(if tab == Tab::Advanced { form.advanced(cx) } else { form.settings(cx) });
    let note = trigger.map(|_| save_note("auto-saved", &draft.status(app.state.teams.trigger_error()), draft.just_saved(), theme));
    let words = &t().automata.triggers;
    let cancel = Button::new("auto-cancel", words.cancel_new).tone(Tone::Quiet).on_press(super::cancel).build(theme);
    let create = Button::new("auto-create", words.create).tone(Tone::Primary).busy(draft.is_asked()).on_press(create).build(theme);
    over(shell(app, trigger, tab, note, vec![cancel, create], body), form.layer)
}

impl Form<'_> {
    fn preferences(&self) -> Option<&Preferences> {
        self.app.state.store.preferences()
    }

    /// A field of the draft, dressed as asked.
    pub fn field(&self, what: Text, label: &str, dress: impl FnOnce(Field) -> Field) -> El {
        let mut typing = self.ui.texts.get(&what).cloned().unwrap_or_default();
        typing.follow(&what.read(self.input));
        let mut field =
            Field::new(what.key(), label, &typing.edit).on_edit(move |app: &mut Snowkite| edit_of(app, what)).on_change(move |app: &mut Snowkite, tx| typed(app, what, tx));
        if what.steps().is_some() {
            field = field.on_key(move |app: &mut Snowkite, event, tx| counted(app, what, event, tx)).on_blur(move |app: &mut Snowkite, _| {
                if let Some(typing) = kept(app).texts.get_mut(&what) {
                    typing.left();
                }
            });
        }
        dress(field).build(self.theme)
    }

    pub fn select(&mut self, key: &'static str, label: &str, options: Vec<Opt>, chosen: &str, choose: impl Fn(&mut Snowkite, &str, &mut Tx) + 'static) -> El {
        select(key, label, options, Some(chosen), self.ui.select == Some(key))
            .on_open(move |app: &mut Snowkite, open, _| kept(app).select = open.then_some(key))
            .on_choose(choose)
            .build(self.theme, &mut self.layer)
    }

    fn switch(&self, key: &str, label: &str, on: bool, set: impl Fn(&mut TriggerInput, bool) + 'static) -> El {
        switch(key, label, on).on_change(move |app: &mut Snowkite, on, tx| edited(app, |input| set(input, on), tx)).build(self.theme)
    }

    /// Why it cannot be created or saved.
    fn problem(&self) -> Option<El> {
        let c = &self.theme.colors;
        let why = self.draft.problem.clone().or_else(|| self.app.state.teams.trigger_error().map(|error| error_words(error).to_owned()))?;
        let why = text(why).font(sizes::BODY).color(c.error).wrap().w_full();
        let ground = row().key("auto-problem").w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error);
        Some(col().w_full().pt(16.0).child(ground.role("alert").child(why)))
    }

    /// What it is, when it starts, what it does and with what.
    fn settings(&mut self, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let theme = self.theme;
        let fields = &t().automata.triggers.fields;
        let groups = &t().automata.triggers.groups;
        let name = self.field(Text::Name, fields.name, |field| field.placeholder(fields.name_placeholder)).min_h(34.0).fill(theme.block);
        let what = match &self.input.script {
            Some(script) if script.only => sheet::rows(self.script(script, cx), theme),
            _ => {
                let (title, placeholder) = if self.input.team.is_empty() { (fields.prompt, fields.prompt_placeholder) } else { (fields.task, fields.task_placeholder) };
                self.field(Text::Prompt, title, |field| field.placeholder(placeholder).rows(5, 18)).py(4.0).fill(theme.block)
            }
        };
        let kind = self.kind();
        vec![
            place::panel_part(fields.name, None, name, theme),
            place::panel_part(groups.when, Some(kind), sheet::rows(self.when(), theme), theme),
            place::panel_part(groups.what, None, what, theme),
            part(groups.with, None, self.with(cx), theme),
        ]
    }

    /// The rest, each part only where it means something.
    fn advanced(&mut self, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let (theme, input) = (self.theme, self.input);
        let groups = &t().automata.triggers.groups;
        let mut all = vec![part(groups.start, None, self.start(), theme)];
        if agentic(input) {
            all.push(part(groups.how, None, self.how(), theme));
        }
        let caps = self.caps();
        if !caps.is_empty() {
            all.push(part(groups.caps, None, caps, theme));
        }
        if !only(input) {
            all.push(part(groups.condition, None, self.condition(cx), theme));
        }
        let rules = self.rules();
        if !rules.is_empty() {
            all.push(part(groups.rules, None, rules, theme));
        }
        if agentic(input) && provider_can(input.provider.as_deref(), Capability::Restrict) {
            let off = &input.restrict;
            let count = off.plugins.len() + off.mcp_servers.len() + off.claude_md.len() + off.skills.len() + off.tools.len() + usize::from(off.auto_memory_off);
            let count = (count > 0).then(|| (t().automata.board.editor.off)(count as f64));
            all.push(part(groups.restrict, count.as_deref(), self.restrict(), theme));
        }
        // a script run alone only has its bots to set among the alerts
        let options = if input.team.is_empty() { self.options() } else { vec![] };
        if !options.is_empty() {
            all.push(part(groups.options, None, options, theme));
        }
        all.extend(self.trigger.and_then(|trigger| history::panel(self, &trigger.id)));
        all
    }

    /// The pipeline it starts, while it is there.
    fn team(&self) -> Option<&str> {
        self.app.state.teams.pipelines().teams.iter().find(|team| team.id == self.input.team).map(|team| team.input.name.as_str())
    }

    fn folder(&self, key: &'static str, own: bool, placeholder: String, cx: &mut Cx<Snowkite>) -> El {
        let value = move |input: &TriggerInput| if own { input.cwd.clone() } else { input.script.as_ref().map(|script| script.cwd.clone()).unwrap_or_default() };
        let props = move |app: &Snowkite| {
            let home = app.state.store.home(None);
            let mut directories = folder_choices(app.state.sessions(), &home.roots, |a, b| a.to_lowercase().cmp(&b.to_lowercase()));
            directories.extend(home.directories.iter().filter(|folder| !directories.contains(folder)).cloned().collect::<Vec<_>>());
            let value = app.editor.draft().map(|draft| value(&draft.input)).unwrap_or_default();
            FolderPickerProps { directories, value, placeholder: placeholder.clone(), field: true }
        };
        let edit = if own { &self.ui.folder } else { &self.ui.script_folder };
        let put = move |app: &mut Snowkite, folder: &str, tx: &mut Tx| {
            let folder = folder.to_owned();
            edited(
                app,
                |input| match (&mut input.script, own) {
                    (_, true) => input.cwd = folder,
                    (Some(script), false) => script.cwd = folder,
                    _ => {}
                },
                tx,
            );
        };
        folder_picker(self.app, key, edit, props, if own { own_folder } else { script_folder }, put, cx)
    }

    /// What it starts, where, and on which agent.
    fn with(&mut self, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let words = &t().automata.triggers;
        let fields = &words.fields;
        let (theme, input) = (self.theme, self.input);
        let (only, piped) = (only(input), !input.team.is_empty());
        let mut rows = Vec::new();
        let mut options = vec![Opt::new("", fields.a_session)];
        if piped && self.team().is_none() {
            options.push(Opt::new(&input.team, words.errors.team));
        }
        options.extend(self.app.state.teams.pipelines().teams.iter().map(|team| Opt::new(&team.id, &team.input.name)));
        options.push(Opt::new(SCRIPT_ONLY, fields.a_script));
        let chosen = if only { SCRIPT_ONLY } else { &input.team };
        let starts = self.select("auto-launches", fields.launches, options, chosen, |app, chosen, tx| {
            let folder = proposed(&app.state);
            edited(app, |input| *input = starts_changed(input, chosen, &folder), tx);
        });
        rows.push(Row::new("launches", fields.launches, fields.launches_hint).build(sized(sheet::CONTROL, starts), theme));

        if !piped {
            let root = home_relative(self.app.state.store.home(None).roots.first().map_or("", String::as_str));
            rows.push(Row::new("folder", fields.folder, "").build(sized(sheet::CONTROL, self.folder("auto-folder", true, root, cx)), theme));
        }
        if agentic(input) {
            rows.extend(self.agent());
        }
        rows
    }

    /// A script run before anything starts.
    fn condition(&mut self, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let condition = switch("auto-condition", fields.condition, self.input.script.is_some()).on_change(|app: &mut Snowkite, on, tx| {
            let folder = proposed(&app.state);
            edited(app, |input| input.script = with_condition(input, on, &folder), tx);
        });
        let mut rows = vec![Row::new("condition", fields.condition, fields.condition_hint).build(condition.build(self.theme), self.theme)];
        rows.extend(self.input.script.as_ref().map(|script| self.script(script, cx)).into_iter().flatten());
        rows
    }

    /// Its script: the command and its time, the folder it runs in, and for a condition whether the run gets its output.
    fn script(&self, script: &TriggerScript, cx: &mut Cx<Snowkite>) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let mut rows = vec![Row::wide("script", fields.script, if script.only { fields.script_hint } else { "" }).build(script::fields(self, &script.script), self.theme)];
        // a script run alone runs in the folder of the automation, above
        if !script.only || !script.cwd.is_empty() {
            let hint = if self.input.team.is_empty() { fields.script_folder_hint } else { fields.folder_hint };
            let folder = self.folder("auto-script-folder", false, home_relative(&self.input.cwd), cx);
            rows.push(Row::wide("script-folder", fields.script_folder, hint).build(folder, self.theme));
        }
        if !script.only {
            let give = self.switch("auto-give", fields.give, script.give, |input, give| {
                if let Some(script) = &mut input.script {
                    script.give = give;
                }
            });
            rows.push(Row::new("script-give", fields.give, fields.give_hint).build(give, self.theme));
        }
        rows
    }

    fn at_once(&self) -> Option<El> {
        let input = self.input;
        if input.kind != TriggerKind::Webhook || (agentic(input) && input.run_in == Some(RunPlace::Same)) {
            return None;
        }
        let fields = &t().automata.triggers.fields;
        let max = self.preferences().and_then(|preferences| preferences.max_live).and_then(|max| u32::try_from(max).ok()).unwrap_or(DEFAULT_MAX_LIVE);
        let shared = self.app.editor.shared.unwrap_or_else(|| shared_places(max));
        let mut row = Row::new("at-once", fields.at_once, fields.at_once_hint);
        row.extra = (input.at_once.unwrap_or(RUNS) > u64::from(shared)).then(|| (fields.at_once_above)(f64::from(shared)));
        let number = NumberField::new("auto-at-once", fields.at_once, &self.ui.at_once, input.at_once, 1..=u64::from(MAX_HOOK_RUNS), RUNS)
            .on_change(|app: &mut Snowkite| &mut kept(app).at_once, |app: &mut Snowkite, at_once, tx| edited(app, |input| input.at_once = at_once, tx));
        Some(row.build(number.build(self.theme), self.theme))
    }

    /// On a schedule, or called by another program.
    fn kind(&self) -> El {
        let fields = &t().automata.triggers.fields;
        let hooked = self.input.kind == TriggerKind::Webhook;
        let kinds = vec![Choice::new("cron", fields.cron).icon(icons::clock()), Choice::new("webhook", fields.webhook).icon(icons::webhook())];
        let kinds = segmented("auto-kind", fields.kind, kinds, Some(usize::from(hooked))).on_choose(|app: &mut Snowkite, at, tx| {
            edited(
                app,
                |input| {
                    if at == 1 {
                        input.kind = TriggerKind::Webhook;
                        return;
                    }
                    input.kind = TriggerKind::Cron;
                    if input.cron.is_empty() {
                        input.cron = snowkite_core::rules::triggers::default_trigger().cron;
                    }
                },
                tx,
            );
            let custom = app.editor.draft().is_some_and(|draft| schedule_of(&draft.input.cron) == Schedule::Custom);
            kept(app).custom = custom;
        });
        kinds.build(self.theme)
    }

    fn when(&mut self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        if input.kind == TriggerKind::Webhook {
            return self.hook();
        }
        let next = match self.clock.next(input, self.clock.now) {
            None => fields.schedule_hint.to_owned(),
            Some(None) => fields.no_next.to_owned(),
            Some(Some(_)) => {
                let starts = self.clock.nexts(input, NEXTS).into_iter().map(|at| format!("{} {}", self.clock.short_weekday(at), self.clock.time(at)));
                format!("{}: {}", t().automata.board.editor.nexts, starts.collect::<Vec<_>>().join(", "))
            }
        };
        let schedule = schedule::field(self);
        let next = digits(text(next).key("auto-nexts").font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full());
        vec![col().key("setting-schedule").w_full().px(sheet::BLOCK_SIDE).py(14.0).gap(10.0).child(schedule).child(next)]
    }

    /// How it starts, besides when.
    fn start(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        let mut rows = Vec::new();
        if input.kind != TriggerKind::Webhook {
            let catch_up = self.switch("auto-catch-up", fields.catch_up, input.catch_up, |input, on| input.catch_up = on);
            rows.push(Row::new("catch-up", fields.catch_up, fields.catch_up_hint).build(catch_up, theme));
        }
        let once = self.switch("auto-once", fields.once, input.once, |input, on| input.once = on);
        rows.push(Row::new("once", fields.once, fields.once_hint).build(once, theme));
        if agentic(input) {
            rows.push(self.run_in());
            rows.push(self.spawned());
        }
        rows
    }

    /// What stops its runs, and how many work at once.
    fn caps(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let mut rows = Vec::new();
        if agentic(self.input) {
            for (what, key, title, hint) in
                [(Text::MaxCost, "max-cost", fields.max_cost, fields.max_cost_hint), (Text::MaxMinutes, "max-minutes", fields.max_minutes, fields.max_minutes_hint)]
            {
                let number = self.field(what, title, |field| field.placeholder(fields.no_cap));
                rows.push(Row::new(key, title, hint).build(sized(88.0, number), self.theme));
            }
        }
        rows.extend(self.at_once());
        rows
    }

    /// Where each run works.
    fn run_in(&self) -> El {
        let words = &t().automata.run_in;
        let chosen = self.input.run_in.as_ref().map_or("new", RunPlace::as_str);
        let choices = PLACES.iter().map(|place| Choice::new(*place, words.options.get(place).unwrap_or_default())).collect();
        let control = segmented("auto-run-in", words.title, choices, PLACES.iter().position(|place| *place == chosen)).on_choose(|app: &mut Snowkite, at, tx| {
            edited(app, |input| input.run_in = PLACES.get(at).filter(|place| **place != "new").map(|place| RunPlace::from(*place)), tx);
        });
        Row::new("run-in", words.title, words.hints.get(chosen).unwrap_or_default()).build(control.build(self.theme), self.theme)
    }

    /// What becomes of the sessions its runs start themselves.
    fn spawned(&self) -> El {
        let words = &t().automata.spawned;
        let chosen = SPAWNED.iter().position(|policy| *policy == self.input.spawned);
        let hint = if self.input.spawned == SpawnedPolicy::Hide { format!("{} {}", words.hint, words.hide_hint) } else { words.hint.to_owned() };
        let choices = SPAWNED.iter().map(|policy| Choice::new(policy.as_str(), words.options.get(policy.as_str()).unwrap_or_default())).collect();
        let control = segmented("auto-spawned", words.title, choices, chosen).on_choose(|app: &mut Snowkite, at, tx| {
            edited(app, |input| input.spawned = SPAWNED.get(at).cloned().unwrap_or(SpawnedPolicy::Close), tx);
        });
        Row::new("spawned", words.title, &hint).build(control.build(self.theme), self.theme)
    }

    /// The address of its webhook, once it has one, and a try of it.
    fn hook(&self) -> Vec<El> {
        let words = &t().automata.triggers;
        let c = &self.theme.colors;
        let note = |words: &str| text(words.to_owned()).font(sizes::SMALL).color(c.text_muted).wrap();
        let Some(trigger) = self.trigger.filter(|trigger| trigger.input.kind == TriggerKind::Webhook) else {
            let said = if self.trigger.is_some() { words.hook_saving } else { words.hook_after_create };
            return vec![Row::wide("hook", words.hook_url, "").build(note(said).w_full(), self.theme)];
        };
        let public = self.preferences().and_then(|preferences| preferences.hooks_address.as_deref()).filter(|address| !address.is_empty());
        let base = public.map_or_else(|| self.app.state.teams.automations().hook_base.clone(), |address| format!("{address}/hooks"));
        let address = format!("{base}/{}/{}", trigger.id, *trigger.token);
        let copy = copy_button("auto-hook-copy", &address, &self.ui.copied, |app: &mut Snowkite| &mut kept(app).copied);
        let mut shown = col().w_full().gap(8.0).child(copyable(&address, false, copy, self.theme));
        if public.is_none() {
            let go = |app: &mut Snowkite, tx: &mut Tx| {
                app.act(tx, |desk| {
                    desk.open_automata(false, None, None, false);
                    desk.open_settings(true, Some(SettingsSection::Connections), Some("hooksAddress"));
                });
            };
            let link = row().key("auto-hook-public").role("button").label(words.hook_go_public).w_fit().shrink().focusable(true).press_on_return().cursor(Cursor::Pointer);
            let link =
                ring(link, self.theme).border_sides([0.0, 0.0, 1.0, 0.0], c.accent).child(text(words.hook_go_public).font(sizes::SMALL).color(c.accent).a11y_hidden()).on_press(go);
            let link = row().child(link).child(note(".").a11y_hidden());
            shown = shown.child(row().w_full().flex_wrap().gap(4.0).child(note(words.hook_local_only.trim())).child(link));
        }
        let hint = if only(self.input) { words.hook_script_hint } else { words.hook_hint };
        let mut rows = vec![Row::wide("hook", words.hook_url, hint).build(shown, self.theme)];
        if agentic(self.input) {
            let id = trigger.id.clone();
            let body = Field::new(super::TRY, words.test_body, &self.ui.body).rows(3, 12).code().on_edit(|app: &mut Snowkite| &mut kept(app).body);
            let test = Button::new("auto-test", words.test).icon(icons::test()).on_press(move |app: &mut Snowkite, tx: &mut Tx| try_hook(app, &id, tx));
            let control = col().w_full().gap(8.0).child(body.build(self.theme)).child(row().w_full().justify_end().child(test.build(self.theme)));
            rows.push(Row::wide("test-body", words.test_body, words.test_body_hint).build(control, self.theme));
        }
        rows
    }

    /// Who does the work, and with which model.
    fn agent(&mut self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input, app) = (self.theme, self.input, self.app);
        let store = &app.state.store;
        let provider = input.provider.as_deref();
        let mut rows = Vec::new();
        if offers_agents(store, None, provider) {
            let choices = agent_choices(store, None, provider);
            let open = self.ui.select == Some("auto-agent");
            let agent = agent_select(
                "auto-agent",
                &choices,
                store.preferences(),
                provider,
                open,
                theme,
                &mut self.layer,
                |app: &mut Snowkite, open, _| kept(app).select = open.then_some("auto-agent"),
                |app: &mut Snowkite, provider, tx| edited(app, |input| on_provider(input, provider), tx),
            );
            rows.push(Row::new("agent", fields.agent, fields.agent_hint).build(sized(sheet::CONTROL, agent), theme));
        }

        let model = self.model();
        let hint = if provider.is_some() { fields.agent_model_hint } else { "" };
        rows.push(Row::new("model", fields.model, hint).build(sized(sheet::CONTROL, model), theme));

        rows
    }

    /// How its session works, besides its agent and its model.
    fn how(&mut self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input, app) = (self.theme, self.input, self.app);
        let store = &app.state.store;
        let provider = input.provider.as_deref();
        let mut rows = Vec::new();
        let roles = app.state.teams.roles_in(input.cwd.trim());
        let mut options = vec![Opt::new("", fields.no_role)];
        if !input.role.is_empty() && !roles.iter().any(|role| role.name == input.role) {
            options.push(Opt::new(&input.role, &input.role));
        }
        options.extend(roles.iter().map(|role| {
            let option = Opt::new(&role.name, capitalized(&role.name.replace(['-', '_'], " ")));
            if role.description.is_empty() { option } else { option.detail(&role.description) }
        }));
        let role = self.select("auto-role", fields.role, options, &input.role, |app, role, tx| edited(app, |input| role.clone_into(&mut input.role), tx));
        let hint = if provider_can(provider, Capability::Roles) { fields.role_hint } else { fields.role_agent_note };
        rows.push(Row::new("role", fields.role, hint).build(sized(sheet::CONTROL, role), theme));

        let (efforts, _) = run_options(store, provider);
        if !efforts.is_empty() {
            let names = &t().composer.tune.efforts;
            let mut options = vec![Opt::new("", fields.effort_default)];
            options.extend(efforts.iter().map(|effort| Opt::new(effort.as_str(), capitalized(names.get(effort.as_str()).unwrap_or(effort.as_str())))));
            let effort = self.select("auto-effort", fields.effort, options, input.effort.as_str(), |app, effort, tx| edited(app, |input| input.effort = Effort::from(effort), tx));
            rows.push(Row::new("effort", fields.effort, fields.effort_hint).build(sized(sheet::CONTROL, effort), theme));
        }
        let modes = MODES.iter().map(|mode| Opt::new(mode.as_str(), mode_label(mode.clone(), true))).collect();
        let mode = self
            .select("auto-mode", fields.mode, modes, input.permission_mode.as_str(), |app, mode, tx| edited(app, |input| input.permission_mode = PermissionMode::from(mode), tx));
        rows.push(Row::new("mode", fields.mode, fields.mode_hint).build(sized(sheet::CONTROL, mode), theme));

        if provider_can(provider, Capability::Chrome) {
            let named = |browser: &str| fields.browsers.get(browser).unwrap_or_default();
            let usual = store.preferences().and_then(|preferences| preferences.accounts_browser.as_ref()).map_or("shared", AccountsBrowser::as_str);
            let mut options = vec![Opt::new("", (fields.browser_default)(named(usual)))];
            options.extend(["shared", "chrome"].map(|browser| Opt::new(browser, named(browser))));
            let browser = self.select("auto-browser", fields.browser, options, input.browser.as_str(), |app, browser, tx| {
                let browser = if browser.is_empty() { AccountsBrowser::default() } else { AccountsBrowser::from(browser) };
                edited(app, |input| input.browser = browser, tx);
            });
            rows.push(Row::new("browser", fields.browser, fields.browser_hint).build(sized(sheet::CONTROL, browser), theme));
        }
        let accounts = app.state.accounts.accounts();
        if accounts.len() > 1 && provider_can(provider, Capability::Account) {
            let title = t().common.accounts.session;
            rows.push(Row::new("account", title, fields.account_hint).build(sized(sheet::CONTROL, self.account(accounts)), theme));
        }
        rows
    }

    fn model(&mut self) -> El {
        let input = self.input;
        let choose = |app: &mut Snowkite, model: &str, tx: &mut Tx| edited(app, |input| model.clone_into(&mut input.model), tx);
        let Some(provider) = &input.provider else {
            let mut options: Vec<Opt> = models().into_iter().map(|(model, name)| Opt::new(model, name)).collect();
            // one the list does not have, named by another program
            if !models().iter().any(|(model, _)| *model == input.model) {
                options.push(Opt::new(&input.model, &input.model));
            }
            return self.select("auto-model", t().automata.triggers.fields.model, options, &input.model, choose);
        };
        let tune = &t().composer.tune;
        let named = agent_models(&self.app.state.store, None, provider);
        if named.is_empty() {
            return self.field(Text::Model, tune.model, |field| field.placeholder(tune.agent_default));
        }
        let mut options = vec![Opt::new("", tune.agent_default)];
        options.extend(named.iter().map(|model| Opt::new(&model.id, if model.name.is_empty() { &model.id } else { &model.name })));
        if !input.model.is_empty() && !named.iter().any(|model| model.id == input.model) {
            options.push(Opt::new(&input.model, &input.model));
        }
        self.select("auto-model", tune.model, options, &input.model, choose)
    }

    /// The Claude account its runs use.
    fn account(&self, accounts: &[AccountInfo]) -> El {
        let heading = t().common.accounts.session;
        let inherit = t().automata.triggers.fields.account_default;
        let name = accounts.iter().find(|account| stored(account) == self.input.account).map_or(inherit, account_name).to_owned();
        let icon = icons::sized(icons::its_me(), sizes::ICON_SM).color(self.theme.colors.text_muted);
        let trigger = chosen(&name, Some(icon), self.theme).role("button").label(format!("{heading}: {name}")).focusable(true).press_on_return();
        menu_under("auto-account", trigger, move |app: &Snowkite| {
            let words = &t().common.accounts;
            let picked = app.editor.draft().map(|draft| draft.input.account.clone()).unwrap_or_default();
            let row = |id: &str, name: &str| {
                let id = id.to_owned();
                Item::new(name).key(format!("auto-account-{id}")).radio(id == picked).on_select(move |app, tx| edited(app, |input| input.account.clone_from(&id), tx))
            };
            let menu = MenuItems::new(heading).group_label(heading).item(row("", inherit));
            let menu = app.state.accounts.accounts().iter().fold(menu, |menu, account| {
                let known = &account.claude;
                let said = if account.expired {
                    words.expired.to_owned()
                } else if known.logged_in {
                    [&known.plan, &known.email].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ")
                } else {
                    words.signed_out.to_owned()
                };
                let row = row(stored(account), account_name(account)).disabled(account.needs_sign_in());
                menu.item(if said.is_empty() { row } else { row.description(said) })
            });
            menu.separator()
                .item(Item::new(words.manage).key("auto-account-manage").on_select(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Accounts), None))))
        })
    }

    /// Buttons that each stay on, on as many lines as it takes.
    fn presets(key: &str, name: &str, buttons: Vec<El>) -> El {
        row().key(key.to_owned()).role("group").label(name.to_owned()).w_full().flex_wrap().gap(8.0).children(buttons)
    }

    fn rules(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        let mut rows = Vec::new();
        if agentic(input) {
            let shortcuts = PRESETS.map(|(name, rules)| {
                let on = rules.iter().all(|rule| input.allowed_tools.iter().any(|each| each == rule));
                let toggle = move |app: &mut Snowkite, tx: &mut Tx| {
                    edited(
                        app,
                        |input| {
                            if on {
                                input.allowed_tools.retain(|rule| !rules.contains(&rule.as_str()));
                            } else {
                                let missing: Vec<_> = rules.iter().filter(|rule| !input.allowed_tools.iter().any(|each| each == *rule)).map(|rule| (*rule).to_owned()).collect();
                                input.allowed_tools.extend(missing);
                            }
                        },
                        tx,
                    );
                };
                Button::new(format!("auto-preset-{name}"), fields.preset.get(name).unwrap_or(name)).among(on).help(rules.join(", ")).on_press(toggle).build(theme)
            });
            let rules = self.field(Text::Rules, fields.rules, |field| field.placeholder(fields.rules_placeholder).rows(3, 12).code());
            let control = col().w_full().gap(12.0).child(Self::presets("auto-presets", fields.presets, shortcuts.into())).child(rules);
            rows.push(Row::wide("rules", fields.rules, fields.rules_hint).build(control, theme));

            let own = self.trigger.map(|trigger| trigger.id.as_str());
            let others = self.app.state.teams.automations().triggers.iter().filter(|other| Some(other.id.as_str()) != own);
            let others: Vec<El> = others
                .map(|other| {
                    let id = other.id.clone();
                    let toggle = move |app: &mut Snowkite, tx: &mut Tx| edited(app, |input| toggled(&mut input.may_start, &id), tx);
                    let button = Button::new(format!("auto-may-start-{}", other.id), &*other.input.name).icon(kind_icon(&other.input.kind));
                    button.among(input.may_start.contains(&other.id)).on_press(toggle).build(theme)
                })
                .collect();
            if !others.is_empty() {
                rows.push(Row::wide("may-start", fields.may_start, fields.may_start_hint).build(Self::presets("auto-may-start", fields.may_start, others), theme));
            }
        }
        if input.kind == TriggerKind::Webhook && !input.team.is_empty() {
            let choices = self.switch("auto-launch-choices", fields.launch_choices, input.launch_choices, |input, on| input.launch_choices = on);
            rows.push(Row::new("launch-choices", fields.launch_choices, fields.launch_choices_hint).build(choices, theme));
        }
        if let Some(trigger) = self.trigger.filter(|_| agentic(input) || input.script.is_some()) {
            let hint = if agentic(input) { fields.keys_hint } else { fields.keys_script_hint };
            rows.push(Row::wide("keys", fields.keys, hint).build(keys::panel(self, &trigger.id), theme));
        }
        rows
    }

    /// What its runs start without.
    fn restrict(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let lists = [
            (Text::Plugins, "plugins-off", fields.plugins_off, fields.plugins_off_hint, ALL_PLUGINS),
            (Text::Servers, "servers-off", fields.servers_off, fields.servers_off_hint, "github"),
            (Text::ClaudeMd, "claude-md-off", fields.claude_md_off, fields.claude_md_off_hint, "/path/to/CLAUDE.md"),
            (Text::Skills, "skills-off", fields.skills_off, fields.skills_off_hint, "deploy"),
            (Text::Tools, "tools-off", fields.tools_off, fields.tools_off_hint, "Workflow"),
        ];
        let mut rows: Vec<El> = lists
            .into_iter()
            .map(|(what, key, title, hint, placeholder)| {
                Row::wide(key, title, hint).build(self.field(what, title, |field| field.placeholder(placeholder).rows(3, 12).code()), self.theme)
            })
            .collect();
        let memory = self.switch("auto-memory-off", fields.memory_off, self.input.restrict.auto_memory_off, |input, off| input.restrict.auto_memory_off = off);
        rows.push(Row::new("memory-off", fields.memory_off, fields.memory_off_hint).build(memory, self.theme));
        rows
    }

    fn options(&self) -> Vec<El> {
        let fields = &t().automata.triggers.fields;
        let (theme, input) = (self.theme, self.input);
        let bots = &self.app.state.teams.automations().messengers;
        let mut rows = Vec::new();
        if !bots.is_empty() {
            let buttons = bots.iter().map(|bot| {
                let id = bot.id.clone();
                let toggle = move |app: &mut Snowkite, tx: &mut Tx| edited(app, |input| toggled(&mut input.messengers, &id), tx);
                let button = Button::new(format!("auto-bot-{}", bot.id), &*bot.name).icon(chat_app(ChatApp::of(&bot.kind), sizes::ICON_SM));
                button.among(input.messengers.contains(&bot.id)).on_press(toggle).build(theme)
            });
            rows.push(Row::wide("messengers", fields.messengers, fields.messengers_hint).build(Self::presets("auto-bots", fields.messengers, buttons.collect()), theme));
            if !input.messengers.is_empty() && !only(input) {
                let done = self.switch("auto-notify-done", fields.notify_done, input.notify_done, |input, on| input.notify_done = on);
                rows.push(Row::new("notify-done", fields.notify_done, fields.notify_done_hint).build(done, theme));
            }
        }
        if !only(input) && provider_can(input.provider.as_deref(), Capability::Remote) {
            let remote = self.switch("auto-remote", fields.remote, input.remote, |input, on| input.remote = on);
            rows.push(Row::new("remote", fields.remote, fields.remote_hint).build(remote, theme));
        }
        rows
    }
}

fn own_folder(app: &mut Snowkite) -> &mut TextEdit {
    &mut kept(app).folder
}

fn script_folder(app: &mut Snowkite) -> &mut TextEdit {
    &mut kept(app).script_folder
}

/// On when it was off, and the other way round.
fn toggled(ids: &mut Vec<String>, id: &str) {
    if ids.iter().any(|each| each == id) {
        ids.retain(|each| each != id);
    } else {
        ids.push(id.to_owned());
    }
}

/// Its runs work on another agent: what only the one before took goes.
fn on_provider(input: &mut TriggerInput, provider: Option<String>) {
    input.model = String::new();
    if provider.is_some() {
        (input.effort, input.remote, input.browser, input.account, input.restrict) = (Effort::default(), false, AccountsBrowser::default(), String::new(), no_restrict());
    }
    input.provider = provider;
}

/// How an automation names an account: the one of this computer has no id of its own.
fn stored(account: &AccountInfo) -> &str {
    if account.id.is_empty() { "main" } else { &account.id }
}

fn account_name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}
