//! One pipeline over the whole page: its canvas, alive while it runs, or its runs; its settings slide beside.

use rune::{Cursor, Cx, El, Key, KeyEvent, LiveRegion, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::format::home_relative;
use snowkite_core::protocol::{AccountInfo, ClientMessage, PermissionMode, SpawnedPolicy, TeamInput, TeamMember};
use snowkite_core::rules::js;
use snowkite_core::state::list::labels::mode_label;
use snowkite_core::state::teams::agents::agent_of;
use snowkite_core::state::teams::graph::LEAD;
use snowkite_core::state::teams::live::steps_of;
use snowkite_core::state::teams::triggers::folder_choices;
use snowkite_core::words::t;

use super::list::describe_words;
use super::{Detail, MAX_NAME, MAX_NOTE, NEW, View, allowed, cancel, change, create, describe, duplicate, launch, on_the_canvas, open_launch, open_settings, pick, runs};
use crate::icons::marks::MarkSize;
use crate::kit::autosave::Status;
use crate::kit::choices::{Choice, segmented};
use crate::kit::{Button, Dialog, Field, Opt, Popover, Tone, chosen, frames, icon_button, over, select, shown};
use crate::screens::menus::{FolderPickerProps, Item, MenuItems, folder_picker, menu_under};
use crate::screens::mods::page as mods;
use crate::screens::pipelines::graph;
use crate::screens::shared::marks::team_face;
use crate::screens::shared::place::{self, Room};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// How wide what slides beside the canvas is, and the least a page is to keep both side by side.
const PANEL: f32 = 440.0;
const SIDE_BY_SIDE: f32 = 900.0;
const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
const SPAWNED: [SpawnedPolicy; 3] = [SpawnedPolicy::Close, SpawnedPolicy::Hide, SpawnedPolicy::Keep];

fn title(detail: &Detail) -> String {
    let name = js::trim(&detail.draft.name);
    if name.is_empty() { t().teams.new_team.to_owned() } else { name.to_owned() }
}

/// Changes one thing of the draft shown.
fn set(app: &mut Snowkite, id: &str, field: Option<&str>, tx: &mut Tx, with: impl FnOnce(&mut TeamInput)) {
    let Some(mut next) = super::draft(app, id).cloned() else { return };
    with(&mut next);
    if super::draft(app, id) != Some(&next) {
        change(app, id, next, field, tx);
    }
}

pub(super) fn draw(app: &Snowkite, detail: &Detail, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let manages = allowed(app, "saveTeam");
    let room = place::room("pipe-detail", cx);
    let mut layer = vec![];
    let head = head(app, detail, room, &mut layer);
    // the launch says its own
    let problem = detail.problem.clone().filter(|_| !detail.launching);
    let error = problem.or_else(|| app.state.teams.team_error().map(|error| t().teams.errors.get(error).unwrap_or(error).to_owned()));
    let alert = error.map(|why| {
        let why = text(why).font(sizes::BODY).color(c.error).wrap().w_full();
        let alert = row().w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error).role("alert").live_region(LiveRegion::Assertive).child(why);
        row().key("pipe-alert").w_full().px(16.0).pt(8.0).pb(8.0).child(alert)
    });
    let frame = frames::page(app, "pipe-main").key("pipe-detail").role("region").label(title(detail)).child(head).children(alert);
    if detail.view == View::Runs {
        return over(frame.child(runs::of_team(app, &detail.id, room)), layer);
    }
    let canvas = on_the_canvas(&detail.id);
    // the editor lays the field over its canvas: it keeps its own tools out of the way
    let around = graph::Around { prompt: manages.then(|| describer(app, detail)), apart: true, ..graph::Around::default() };
    let work = el().key("pipe-canvas").grow(1.0).min_w(0.0).h_full().child(graph::editor_in(app, canvas, around, cx));
    // a step opened, or an agent to add, takes the place of the settings
    let wide = is_wide(room);
    let opened = graph::opened(app, canvas, &mut layer, cx);
    let panel = opened.or_else(|| (manages && (wide || detail.settings)).then(|| panel(app, detail, wide, cx, &mut layer)));
    let inside = row().w_full().grow(1.0).min_h(0.0).child(work);
    if wide {
        let width = (room.width * 0.32).clamp(320.0, PANEL);
        return over(frame.child(inside.children(panel.map(|panel| frames::beside(panel, width, theme)))), layer);
    }
    over(frame.child(place::slide(inside, "pipe-detail", PANEL, panel, close_over, theme, cx)), layer)
}

/// Whether the settings stay beside the canvas.
pub(super) fn is_wide(room: Room) -> bool {
    room.width > SIDE_BY_SIDE
}

/// Closes what slid over the canvas.
fn close_over(app: &mut Snowkite, tx: &mut Tx) {
    open_settings(app, false, tx);
    if let Some(id) = super::current(app) {
        graph::close_panel(app, on_the_canvas(&id), tx);
    }
}

/// The settings, beside the canvas.
fn panel(app: &Snowkite, detail: &Detail, wide: bool, cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let new = detail.id == NEW;
    let head = place::panel_head("pipe-settings", |app, tx| open_settings(app, false, tx), [], theme);
    let (name, note) = if new { (words.new_team, words.page.draft) } else { (words.settings, "") };
    let inside = settings(app, detail, cx, layer);
    let all = col().key("pipe-panel").w_full().h_full().min_h(0.0).role("region").label(words.settings);
    let all = if wide { all.pt(20.0) } else { all.child(head) };
    all.child(place::panel_title(None, name, note, theme)).child(place::panel_body("pipe-settings", [inside]))
}

fn head(app: &Snowkite, detail: &Detail, room: Room, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let there = detail.id != NEW;
    let changes = allowed(app, "saveTeam");
    let small = room.narrow();
    let name = title(detail);
    let back = icon_button("pipe-back", words.page.back, icons::back()).on_press(|app: &mut Snowkite, tx: &mut Tx| pick(app, None, tx)).build(theme);
    let mut head = frames::page_head("pipe-head", theme).pl(8.0).gap(8.0).child(back).child(frames::page_title(&name, theme).shrink().min_w(0.0).label(name.clone()));
    if there && !small {
        head = head.child(views(detail, theme));
    }
    head = head.child(el().grow(1.0));
    let saving = &detail.autosave;
    if there && changes && (*saving.status() != Status::Saved || saving.just_saved()) {
        head = head.child(shown::save_note("pipe-saved", saving.status(), saving.just_saved(), theme));
    }
    if changes && !is_wide(room) {
        let open = detail.settings;
        let press = move |app: &mut Snowkite, tx: &mut Tx| open_settings(app, !open, tx);
        head = head.child(icon_button("pipe-settings-open", words.settings, icons::tune()).held(open).on_press(press).build(theme));
    }
    if there && changes {
        let more = icon_button("pipe-more", t().session.detail.more, icons::more()).build(theme);
        head = head.child(menu_under("pipe-more", more, more_menu));
    }
    if there && allowed(app, "launchTeam") {
        head = head.child(launcher(app, detail, layer));
    }
    if !there && changes {
        head = head.child(Button::new("pipe-cancel", words.cancel).tone(Tone::Quiet).on_press(cancel).build(theme));
        head = head.child(Button::new("pipe-create", words.create).tone(Tone::Primary).on_press(create).build(theme));
    }
    if there && small {
        return col().w_full().child(head).child(row().key("pipe-views-place").w_full().px(8.0).py(8.0).child(views(detail, theme))).child(frames::line(theme));
    }
    head
}

/// The diagram, or the runs.
fn views(detail: &Detail, theme: &Theme) -> El {
    let words = &t().teams.page.views;
    let choices = vec![Choice::new("flow", words.flow), Choice::new("runs", words.runs)];
    let choose = |app: &mut Snowkite, at: usize, _: &mut Tx| {
        if let Some(detail) = super::detail(app) {
            detail.view = if at == 1 { View::Runs } else { View::Flow };
        }
    };
    segmented("pipe-views", t().teams.title, choices, Some(usize::from(detail.view == View::Runs))).tabs().on_choose(choose).build(theme)
}

fn more_menu(app: &Snowkite) -> MenuItems {
    let words = &t().teams;
    let menu = MenuItems::new(t().session.detail.more);
    let Some(input) = super::current(app).and_then(|id| super::draft(app, &id).cloned()) else { return menu };
    let remove = |app: &mut Snowkite, _: &mut Tx| {
        if let Some(detail) = super::detail(app) {
            detail.removing = true;
        }
    };
    menu.item(Item::new(words.pipes.duplicate).key("duplicate").icon(icons::duplicate()).on_select(move |app: &mut Snowkite, tx| duplicate(app, &input, tx)))
        .item(Item::new(words.remove).key("remove").icon(icons::remove()).danger(true).on_select(remove))
}

/// The button that launches, and what is asked first: a task, and the account of this launch.
fn launcher(app: &Snowkite, detail: &Detail, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let open = detail.launching;
    let toggle = move |app: &mut Snowkite, tx: &mut Tx| open_launch(app, !open, tx);
    let button = Button::new("pipe-launch-button", words.pipes.launch).icon(icons::play()).tone(Tone::Primary).on_press(toggle).build(theme).expanded(open);
    let content = || {
        let task = Field::new("pipe-task", words.launch_title, &detail.task)
            .placeholder(words.task_placeholder)
            .rows(3, 12)
            .error(detail.problem.clone())
            .on_edit(|app: &mut Snowkite| super::detail(app).map(|detail| &mut detail.task).expect("the launch of the pipeline shown"))
            .on_key(launch_key);
        let picked = detail.account.as_deref().or(detail.draft.account.as_deref()).unwrap_or_default();
        let choose = |app: &mut Snowkite, account: &str, _: &mut Tx| {
            if let Some(detail) = super::detail(app) {
                detail.account = Some(account.to_owned());
            }
        };
        let account = account_menu(app, "launch", picked, words.launch_account, choose);
        let go = Button::new("pipe-go", words.launch).icon(icons::play()).tone(Tone::Primary).on_press(launch).build(theme);
        col().w(328.0).gap(8.0).child(task.build(theme)).children(account).child(row().w_full().justify_end().child(go))
    };
    // a press in the list of accounts, over it, is not a press elsewhere
    let close = |app: &mut Snowkite, tx: &mut Tx| {
        if !app.menus.is_open() {
            open_launch(app, false, tx);
        }
    };
    Popover::new("pipe-launch", words.launch_title, button, open).padding(12.0).on_close(close).content(content).build(theme, layer)
}

/// Enter launches, Shift+Enter goes to the next line.
fn launch_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = super::detail(app).is_none_or(|detail| detail.task.is_composing());
    if event.key != Key::Enter || event.mods.shift || composing {
        return false;
    }
    launch(app, tx);
    true
}

/// Before a pipeline is deleted.
pub(super) fn question(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    if !app.pipelines.open || app.pipelines.watched.is_some() || cx.window_key().is_some_and(|key| key != crate::MAIN) {
        return None;
    }
    let detail = super::current(app).and_then(|id| app.pipelines.details.get(&id)).filter(|detail| detail.removing && detail.id != NEW)?;
    let theme = &app.look.theme;
    let words = &t().teams;
    let launchers = app.state.teams.automations().triggers.iter().filter(|trigger| trigger.input.team == detail.id && trigger.input.enabled).count();
    let said = if launchers > 0 { (words.remove_pauses)(launchers as f64) } else { words.remove_text.to_owned() };
    let close = |app: &mut Snowkite, _: &mut Tx| {
        if let Some(detail) = super::detail(app) {
            detail.removing = false;
        }
    };
    let id = detail.id.clone();
    // it closes when the server says that the pipeline is gone
    let remove = move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::DeleteTeam { id: id.clone() }));
    };
    let no = Button::new("pipe-remove-no", words.cancel).on_press(close).build(theme);
    let yes = Button::new("pipe-remove-yes", words.confirm_remove).tone(Tone::Destroy).on_press(remove).build(theme).autofocus();
    let said = text(said).font(sizes::BODY.lh(sizes::TEXT_SM * sizes::LEADING)).color(theme.colors.text_muted).wrap().w_full();
    Some(Dialog::new("pipe-remove", &(words.remove_question)(&title(detail))).question().child(said).actions([no, yes]).on_close(close).build(theme, cx.window_size()))
}

/// Asks an agent to change the pipeline, and follows it: the field of the page.
fn describer(app: &Snowkite, detail: &Detail) -> El {
    fn edit(app: &mut Snowkite) -> &mut TextEdit {
        super::detail(app).map(|detail| &mut detail.describe).expect("the field of the pipeline shown")
    }
    mods::describe(app, "pipe-describe", describe_words(detail.id == NEW), app.state.teams.writer(&detail.id), &detail.describe, edit, describe)
}

fn settings(app: &Snowkite, detail: &Detail, cx: &mut Cx<Snowkite>, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let id = &detail.id;
    let line = |key: &'static str, name: &str, hint: &str, edit: &rune::TextEdit, max: usize, part: fn(&mut Detail) -> &mut rune::TextEdit, put: fn(&mut TeamInput, String)| {
        let id = id.clone();
        let field = Field::new(key, name, edit)
            .placeholder(hint)
            .on_edit(move |app: &mut Snowkite| super::detail(app).map(part).expect("the field of the pipeline shown"))
            .on_change(move |app: &mut Snowkite, tx: &mut Tx| {
                let Some(edit) = super::detail(app).map(part) else { return };
                if js::len(&edit.text) > max {
                    let cut = js::slice(&edit.text, 0, max);
                    edit.replace_text(cut);
                }
                let typed = edit.text.clone();
                set(app, &id, Some(key), tx, |draft| put(draft, typed));
            });
        field.build(theme)
    };
    let name = line("pipe-name", words.name, words.name_placeholder, &detail.name, MAX_NAME, |detail| &mut detail.name, |draft, typed| draft.name = typed);
    let note = line("pipe-note", words.note, words.note_placeholder, &detail.note, MAX_NOTE, |detail| &mut detail.note, |draft, typed| draft.note = typed);

    let mode = detail.draft.permission_mode.as_str().to_owned();
    let modes = MODES.iter().map(|mode| Opt::new(mode.as_str(), mode_label(mode.clone(), true))).collect();
    let mode = select("pipe-mode", words.mode, modes, Some(&mode), detail.mode_open).list_width(272.0);
    let mode = mode.on_open(|app: &mut Snowkite, open, _| {
        if let Some(detail) = super::detail(app) {
            detail.mode_open = open;
        }
    });
    let of = id.clone();
    let mode = mode.on_choose(move |app: &mut Snowkite, mode, tx| set(app, &of, None, tx, |draft| draft.permission_mode = PermissionMode::from(mode))).build(theme, layer);

    let of = id.clone();
    let choose = move |app: &mut Snowkite, account: &str, tx: &mut Tx| set(app, &of, None, tx, |draft| draft.account = Some(account.to_owned()));
    let account = account_menu(app, "setting", detail.draft.account.as_deref().unwrap_or_default(), words.account, choose);

    let spawned = detail.draft.spawned.clone().unwrap_or(SpawnedPolicy::Keep);
    let policies = &t().automata.spawned;
    let of = id.clone();
    let put = move |app: &mut Snowkite, at: usize, tx: &mut Tx| set(app, &of, None, tx, |draft| draft.spawned = SPAWNED.get(at).cloned());
    let choices = SPAWNED.iter().map(|policy| Choice::new(policy.as_str(), policies.options.get(policy.as_str()).unwrap_or_default())).collect();
    let spawns = segmented("pipe-spawned", policies.title, choices, SPAWNED.iter().position(|policy| *policy == spawned)).on_choose(put).build(theme);
    let hint = if spawned == SpawnedPolicy::Hide { format!("{} {}", policies.hint, policies.hide_hint) } else { policies.hint.to_owned() };

    let hinted = |control: El, hint: &str| col().w_full().gap(7.0).child(control).child(text(hint.to_owned()).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full());
    let parts = [
        Some(place::panel_part(words.name, None, name, theme)),
        Some(place::panel_part(words.note, None, note, theme)),
        Some(place::panel_part(words.page.agents, None, agents(app, detail), theme)),
        Some(place::panel_part(words.folder, None, folder(app, detail, cx), theme)),
        Some(place::panel_part(words.mode, None, hinted(mode, words.mode_hint), theme)),
        account.map(|account| place::panel_part(words.account, None, hinted(account, words.account_hint), theme)),
        Some(place::panel_part(policies.title, None, hinted(row().child(spawns), &hint), theme)),
    ];
    col().key("pipe-settings").w_full().role("region").label(words.settings).children(parts.into_iter().flatten())
}

/// Who is in it, in the order they work: pressed, one shows its own fields here.
fn agents(app: &Snowkite, detail: &Detail) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let (team, library) = (&detail.draft, app.state.teams.agents());
    let lead = if team.lead.name.is_empty() { words.lead_name } else { &team.lead.name };
    let role = |member: &TeamMember| {
        let role = agent_of(library, member.agent.as_deref()).map(|agent| agent.agent.role.clone()).filter(|role| !role.is_empty());
        role.unwrap_or_else(|| member.job.clone())
    };
    let first = (LEAD.to_owned(), lead.to_owned(), words.flow.lead.to_owned(), None);
    let steps = steps_of(&team.members).concat();
    let all = std::iter::once(first).chain(steps.into_iter().map(|member| (member.id.clone(), member.name.clone(), role(member), member.agent.clone())));
    let mut rows = Vec::new();
    for (id, name, role, agent) in all {
        if !rows.is_empty() {
            rows.push(frames::line(theme));
        }
        let face = team_face(&format!("pipe-agent-face-{id}"), &name, &team.members, library, agent.as_deref(), MarkSize::Md, None, theme);
        let said = col().grow(1.0).min_w(0.0).child(text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(20.0)).color(c.text).truncate());
        let said = said.children((!role.is_empty()).then(|| text(role.clone()).font(sizes::SMALL).color(c.text_muted).truncate()));
        let line = row()
            .key(format!("pipe-agent-{id}"))
            .w_full()
            .min_h(52.0)
            .pl(12.0)
            .pr(14.0)
            .py(8.0)
            .gap(12.0)
            .items_center()
            .hover_fill(c.tint_1)
            .cursor(Cursor::Pointer)
            .focus_ring(2.0, -2.0, c.focus);
        let line = line.child(face.a11y_hidden()).child(said.a11y_hidden()).child(icons::sized(icons::chevron_right(), sizes::ICON_SM).color(c.text_faint));
        let of = detail.id.clone();
        let press = move |app: &mut Snowkite, _: &mut Tx| graph::open_step(app, on_the_canvas(&of), &id);
        rows.push(headless::Button::new(line).label(format!("{name}, {role}")).on_press(press).build());
    }
    frames::block(theme).w_full().clip_rounded(sizes::RADIUS_LG).children(rows)
}

fn folder_edit(app: &mut Snowkite) -> &mut rune::TextEdit {
    super::detail(app).map(|detail| &mut detail.folder).expect("the field of the pipeline shown")
}

fn folder(app: &Snowkite, detail: &Detail, cx: &mut Cx<Snowkite>) -> El {
    let id = detail.id.clone();
    let of = id.clone();
    let props = move |app: &Snowkite| {
        let home = app.state.store.home(None);
        let mut directories = folder_choices(app.state.sessions(), &home.roots, |a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        directories.extend(home.directories.iter().filter(|folder| !directories.contains(folder)).cloned().collect::<Vec<_>>());
        let value = super::draft(app, &of).map(|draft| draft.cwd.clone()).unwrap_or_default();
        FolderPickerProps { directories, value, placeholder: home_relative(home.roots.first().map_or("", String::as_str)), field: true }
    };
    let put = move |app: &mut Snowkite, cwd: &str, tx: &mut Tx| set(app, &id, Some("pipe-folder"), tx, |draft| draft.cwd = cwd.to_owned());
    folder_picker(app, "pipe-folder", &detail.folder, props, folder_edit, put, cx)
}

/// How a pipeline names an account: the one of this computer has no id of its own.
fn kept(account: &AccountInfo) -> &str {
    if account.id.is_empty() { "main" } else { &account.id }
}

fn account_name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}

/// The accounts, after the one chosen in the settings; none with a single account.
fn account_menu(app: &Snowkite, key: &str, picked: &str, heading: &'static str, choose: impl Fn(&mut Snowkite, &str, &mut Tx) + Clone + 'static) -> Option<El> {
    let accounts = app.state.accounts.accounts();
    if accounts.len() < 2 {
        return None;
    }
    let inherit = t().teams.account_default;
    let current = accounts.iter().find(|account| kept(account) == picked);
    let shown = current.map_or(inherit, account_name).to_owned();
    // one that is gone is no choice: the default is what applies
    let picked = current.map(|account| kept(account).to_owned()).unwrap_or_default();
    let theme = &app.look.theme;
    let icon = icons::sized(icons::its_me(), sizes::ICON_SM).color(theme.colors.text_muted);
    let button = chosen(&shown, Some(icon), theme).role("button").focusable(true).press_on_return();
    let items = move |app: &Snowkite| {
        let words = &t().common.accounts;
        let row = |id: &str, name: &str| {
            let (id, choose, on) = (id.to_owned(), choose.clone(), id == picked);
            let key = if id.is_empty() { "account-default".to_owned() } else { format!("account-{id}") };
            Item::new(name).key(key).radio(on).on_select(move |app: &mut Snowkite, tx| choose(app, &id, tx))
        };
        let chosen = app.state.store.preferences().and_then(|preferences| preferences.default_account.clone()).unwrap_or_default();
        let mut accounts: Vec<&AccountInfo> = app.state.accounts.accounts().iter().collect();
        accounts.sort_by_key(|account| account.id != chosen);
        let menu = MenuItems::new(heading).group_label(heading).item(row("", inherit));
        let menu = accounts.into_iter().fold(menu, |menu, account| {
            let known = &account.claude;
            let said = if account.expired {
                words.expired.to_owned()
            } else if known.logged_in {
                [&known.plan, &known.email].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ")
            } else {
                words.signed_out.to_owned()
            };
            let row = row(kept(account), account_name(account)).disabled(account.needs_sign_in());
            menu.item(if said.is_empty() { row } else { row.description(said) })
        });
        let manage = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(snowkite_core::state::desk::SettingsSection::Accounts), None));
        menu.separator().item(Item::new(words.manage).key("manage").on_select(manage))
    };
    Some(menu_under(format!("pipe-account-{key}"), button.label(format!("{heading}: {shown}")), items))
}
