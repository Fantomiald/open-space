//! One pipeline: its head with the launch, its canvas, its settings and its runs, and what Claude is asked to change.

use atrium_core::help::format::home_relative;
use atrium_core::protocol::{AccountInfo, ClientMessage, PermissionMode, SessionState, SpawnedPolicy, TeamInput};
use atrium_core::rules::js;
use atrium_core::state::list::labels::mode_label;
use atrium_core::state::teams::triggers::folder_choices;
use atrium_core::state::teams::writer::Step;
use atrium_core::words::t;
use rune::{Cx, El, Key, KeyEvent, LiveRegion, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};

use super::list::{SIDE, tabs};
use super::{Detail, MAX_NAME, MAX_NOTE, NEW, View, allowed, cancel, change, create, describe, duplicate, follow, launch, open_launch, pick, runs};
use crate::icons::fibre::fibre;
use crate::kit::autosave::Status;
use crate::kit::{Button, Dialog, Field, Opt, Popover, Tone, frames, icon_button, over, select, shown};
use crate::screens::menus::{FolderPickerProps, Item, MenuItems, folder_picker, menu_under};
use crate::screens::pipelines::graph;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

const MODES: [PermissionMode; 4] = [PermissionMode::Auto, PermissionMode::AcceptEdits, PermissionMode::Manual, PermissionMode::Plan];
const SPAWNED: [SpawnedPolicy; 3] = [SpawnedPolicy::Close, SpawnedPolicy::Hide, SpawnedPolicy::Keep];
/// The conic gradient of the light round the field while Claude is at it (`fibre.css`).
const LIGHT: [(f32, f32); 5] = [(0.0, 0.0), (0.72, 0.0), (0.80, 0.15), (0.88, 0.9), (0.92, 0.0)];

fn title(detail: &Detail) -> String {
    let name = js::trim(&detail.draft.name);
    if name.is_empty() { t().teams.new_team.to_owned() } else { name.to_owned() }
}

/// Changes one thing of the draft shown.
fn set(app: &mut Atrium, id: &str, field: Option<&str>, tx: &mut Tx, with: impl FnOnce(&mut TeamInput)) {
    let Some(mut next) = super::draft(app, id).cloned() else { return };
    with(&mut next);
    if super::draft(app, id) != Some(&next) {
        change(app, id, next, field, tx);
    }
}

pub(super) fn draw(app: &Atrium, detail: &Detail, small: bool, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let manages = allowed(app, "saveTeam");
    let mut layer = vec![];
    let head = head(app, detail, small, &mut layer);
    // the launch says its own
    let problem = detail.problem.clone().filter(|_| !detail.launching);
    let error = problem.or_else(|| app.state.teams.team_error().map(|error| t().teams.errors.get(error).unwrap_or(error).to_owned()));
    let alert = error.map(|why| {
        let why = text(why).font(sizes::BODY).color(c.error).wrap().w_full();
        let alert = row().w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.error_soft).border(1.0, c.error).role("alert").live_region(LiveRegion::Assertive).child(why);
        row().key("pipe-alert").w_full().px(16.0).pt(8.0).pb(8.0).child(alert)
    });
    let foot = (detail.id == NEW && manages).then(|| {
        let quit = Button::new("pipe-cancel", t().teams.cancel).tone(Tone::Quiet).on_press(cancel).build(theme);
        let make = Button::new("pipe-create", t().teams.create).tone(Tone::Primary).on_press(create).build(theme);
        col().key("pipe-foot").w_full().child(frames::line(theme)).child(row().w_full().px(16.0).py(12.0).gap(8.0).justify_end().child(quit).child(make))
    });
    let work = if small && detail.view != View::Flow {
        let shown = match detail.view {
            View::Runs => runs::draw(app, &detail.id, cx),
            _ => col().w_full().gap(28.0).children(manages.then(|| describer(app, detail))).children(manages.then(|| settings(app, detail, cx, &mut layer))),
        };
        col().key("pipe-body").w_full().grow(1.0).min_h(0.0).px(16.0).py(24.0).scroll(ScrollSpec::default()).child(shown)
    } else {
        // the editor lays the field over its canvas: it keeps its own tools out of the way
        let around = graph::Around { prompt: manages.then(|| describer(app, detail)), ..graph::Around::default() };
        el().key("pipe-canvas").w_full().grow(1.0).min_h(0.0).fill(c.canvas).child(col().w_full().h_full().child(graph::editor_in(app, &detail.id, around, cx)))
    };
    let sheet = frames::card(theme)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(head)
        .children(small.then(|| row().key("pipe-views").w_full().px(8.0).pb(8.0).fill(c.head).child(views(detail, theme))))
        .child(frames::line(theme))
        .children(alert)
        .child(work)
        .children(foot);
    let panel = (!small).then(|| match app.pipelines.step_panel {
        Some(step) => step(app, cx),
        None => panel(app, detail, manages, cx, &mut layer),
    });
    let panel = panel.map(|inside| frames::card(theme).w(SIDE).h_full().child(inside));
    over(row().key("pipe-detail").w_full().h_full().gap(sizes::GAP).child(sheet).children(panel), layer)
}

/// Beside the canvas: the settings, or the runs.
fn panel(app: &Atrium, detail: &Detail, manages: bool, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let views = [("settings", words.pipes.views.settings, None), ("runs", words.pipes.views.runs, None)];
    let views = (detail.id != NEW).then(|| {
        let views = tabs("pipe-side", words.title, views, Some(usize::from(detail.runs)), true, theme, |app: &mut Atrium, at, _| {
            if let Some(detail) = super::detail(app) {
                detail.runs = at == 1;
            }
        });
        row().w_full().pt(8.0).px(8.0).pb(6.0).child(views)
    });
    let inside = if detail.runs && detail.id != NEW { Some(runs::draw(app, &detail.id, cx)) } else { manages.then(|| settings(app, detail, cx, layer)) };
    let body = col().key("pipe-panel-body").w_full().grow(1.0).min_h(0.0).px(14.0).pt(12.0).pb(24.0).scroll(ScrollSpec::default()).children(inside);
    col().key("pipe-panel").w_full().h_full().min_h(0.0).role("region").label(title(detail)).children(views).child(body)
}

fn head(app: &Atrium, detail: &Detail, small: bool, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let there = detail.id != NEW;
    let manages = there && allowed(app, "saveTeam");
    let meta = |said: &str, help: &str| text(said.to_owned()).font(sizes::BODY).color(c.text_muted).truncate().shrink().max_w(224.0).help(help.to_owned());
    let name = title(detail);
    let heading = text(name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate().shrink().role("heading").label(name);
    let mut head = row().key("pipe-head").w_full().h(48.0).pl(18.0).pr(8.0).gap(12.0).items_center().fill(c.head);
    if small {
        let back = |app: &mut Atrium, tx: &mut Tx| pick(app, None, tx);
        head = head.child(icon_button("pipe-back", t().settings.close, icons::chevron_left()).on_press(back).build(theme));
    }
    head = head.child(heading);
    if !small {
        let account = account_chip(app, &detail.draft);
        let dot = (account.is_some() && !detail.draft.cwd.is_empty()).then(|| text("·").font(sizes::BODY).color(c.text_faint).a11y_hidden());
        head = head.children(account.map(|said| meta(&said, words.account))).children(dot);
        head = head.children((!detail.draft.cwd.is_empty()).then(|| meta(&home_relative(&detail.draft.cwd), &detail.draft.cwd)));
    }
    head = head.child(el().grow(1.0));
    let saving = &detail.autosave;
    if manages && (*saving.status() != Status::Saved || saving.just_saved()) {
        head = head.child(shown::save_note("pipe-saved", saving.status(), saving.just_saved(), theme));
    }
    if manages {
        let more = icon_button("pipe-more", t().session.detail.more, icons::more()).build(theme);
        head = head.child(menu_under("pipe-more", more, more_menu));
    }
    if there && allowed(app, "launchTeam") {
        head = head.child(launcher(app, detail, layer));
    }
    head
}

/// With no room for a panel: the canvas, the runs or the settings.
fn views(detail: &Detail, theme: &Theme) -> El {
    let words = &t().teams;
    let (flow, runs, settings) = (("flow", words.pipes.views.flow, None), ("runs", words.pipes.views.runs, None), ("settings", words.pipes.views.settings, None));
    // one being made has no run
    if detail.id == NEW {
        let kinds = [View::Flow, View::Settings];
        return tabs("pipe-view", words.title, [flow, settings], kinds.iter().position(|kind| *kind == detail.view), true, theme, show(kinds));
    }
    let kinds = [View::Flow, View::Runs, View::Settings];
    tabs("pipe-view", words.title, [flow, runs, settings], kinds.iter().position(|kind| *kind == detail.view), true, theme, show(kinds))
}

fn show<const N: usize>(kinds: [View; N]) -> impl Fn(&mut Atrium, usize, &mut Tx) {
    move |app, at, _| {
        if let Some(detail) = super::detail(app) {
            detail.view = kinds[at];
        }
    }
}

fn more_menu(app: &Atrium) -> MenuItems {
    let words = &t().teams;
    let menu = MenuItems::new(t().session.detail.more);
    let Some(input) = super::current(app).and_then(|id| super::draft(app, &id).cloned()) else { return menu };
    let remove = |app: &mut Atrium, _: &mut Tx| {
        if let Some(detail) = super::detail(app) {
            detail.removing = true;
        }
    };
    menu.item(Item::new(words.pipes.duplicate).key("duplicate").icon(icons::duplicate()).on_select(move |app: &mut Atrium, tx| duplicate(app, &input, tx)))
        .item(Item::new(words.remove).key("remove").icon(icons::remove()).danger(true).apart(false).on_select(remove))
}

/// The button that launches, and what is asked first: a task, and the account of this launch.
fn launcher(app: &Atrium, detail: &Detail, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let words = &t().teams;
    let open = detail.launching;
    let toggle = move |app: &mut Atrium, tx: &mut Tx| open_launch(app, !open, tx);
    let button = Button::new("pipe-launch-button", words.pipes.launch).icon(icons::play()).tone(Tone::Primary).on_press(toggle).build(theme).expanded(open);
    let content = || {
        let task = Field::new("pipe-task", words.launch_title, &detail.task)
            .placeholder(words.task_placeholder)
            .rows(3, 12)
            .error(detail.problem.clone())
            .on_edit(|app: &mut Atrium| super::detail(app).map(|detail| &mut detail.task).expect("the launch of the pipeline shown"))
            .on_key(launch_key);
        let picked = detail.account.as_deref().or(detail.draft.account.as_deref()).unwrap_or_default();
        let choose = |app: &mut Atrium, account: &str, _: &mut Tx| {
            if let Some(detail) = super::detail(app) {
                detail.account = Some(account.to_owned());
            }
        };
        let account = account_menu(app, "launch", picked, words.launch_account, choose);
        let go = Button::new("pipe-go", words.launch).icon(icons::play()).tone(Tone::Primary).on_press(launch).build(theme);
        col().w(328.0).gap(8.0).child(task.build(theme)).children(account).child(row().w_full().justify_end().child(go))
    };
    // a press in the list of accounts, over it, is not a press elsewhere
    let close = |app: &mut Atrium, tx: &mut Tx| {
        if !app.menus.is_open() {
            open_launch(app, false, tx);
        }
    };
    Popover::new("pipe-launch", words.launch_title, button, open).padding(12.0).on_close(close).content(content).build(theme, layer)
}

/// Enter launches, Shift+Enter goes to the next line.
fn launch_key(app: &mut Atrium, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = super::detail(app).is_none_or(|detail| detail.task.is_composing());
    if event.key != Key::Enter || event.mods.shift || composing {
        return false;
    }
    launch(app, tx);
    true
}

/// Before a pipeline is deleted.
pub(super) fn question(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
    if !app.pipelines.open || app.pipelines.agents || cx.window_key().is_some_and(|key| key != crate::MAIN) {
        return None;
    }
    let detail = super::current(app).and_then(|id| app.pipelines.details.get(&id)).filter(|detail| detail.removing && detail.id != NEW)?;
    let theme = &app.look.theme;
    let words = &t().teams;
    let launchers = app.state.teams.automations().triggers.iter().filter(|trigger| trigger.input.team == detail.id && trigger.input.enabled).count();
    let said = if launchers > 0 { (words.remove_pauses)(launchers as f64) } else { words.remove_text.to_owned() };
    let close = |app: &mut Atrium, _: &mut Tx| {
        if let Some(detail) = super::detail(app) {
            detail.removing = false;
        }
    };
    let id = detail.id.clone();
    // it closes when the server says that the pipeline is gone
    let remove = move |app: &mut Atrium, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::DeleteTeam { id: id.clone() }));
    };
    let no = Button::new("pipe-remove-no", words.cancel).on_press(close).build(theme);
    let yes = Button::new("pipe-remove-yes", words.confirm_remove).icon(icons::remove()).tone(Tone::Danger).on_press(remove).build(theme).autofocus();
    let said = text(said).font(sizes::BODY.lh(sizes::TEXT_SM * sizes::LEADING)).color(theme.colors.text_muted).wrap().w_full();
    Some(Dialog::new("pipe-remove", &(words.remove_question)(&title(detail))).child(said).actions([no, yes]).on_close(close).build(theme, cx.window_size()))
}

/// Asks Claude to set the pipeline up, and follows it.
fn describer(app: &Atrium, detail: &Detail) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.describe;
    let writer = app.state.teams.writer(&detail.id);
    let writing = writer.is_some_and(|writer| writer.step == Step::Writing);
    let session = writer.and_then(|writer| writer.session_id.as_ref()).and_then(|id| app.state.sessions().iter().find(|session| session.id == *id));
    let asking = writing && session.is_some_and(|session| session.state == SessionState::Perm);
    let busy = writing && !asking;
    let answered = !writing && detail.describe.text.is_empty() && session.is_some() && writer.is_some_and(|writer| matches!(writer.step, Step::Unchanged | Step::Failed));
    let to = session.map(|session| session.id.clone());
    let see = move |app: &mut Atrium, tx: &mut Tx| {
        if let Some(id) = &to {
            follow(app, id, tx);
        }
    };
    let icon = icons::sized(icons::sparkles(), sizes::ICON_SM).color(c.text_secondary);
    let shadow = |y, blur, color| Shadow { x: 0.0, y, blur, spread: 0.0, color, inset: false };
    let field = row().key("pipe-describe-box").w_full().min_h(46.0).pl(14.0).pr(7.0).gap(18.0).items_center().radius(sizes::RADIUS_LG).fill(c.field).border(1.0, c.tint_2);
    let field = field.box_shadow(shadow(8.0, 24.0, c.shade_3)).box_shadow(shadow(1.0, 3.0, c.shade_2)).focus_within_ring(1.0, -1.0, c.tint_4).child(icon);
    if writing {
        let request = writer.map(|writer| writer.request.clone()).unwrap_or_default();
        let request = text(request.clone()).font(sizes::BODY).color(c.text_muted).truncate().grow(1.0).min_w(0.0).help(request);
        let said = busy.then(|| el().role("status").label(words.busy).live_region(LiveRegion::Polite));
        let action = if asking {
            Button::new("pipe-describe-see", words.asking).on_press(see).build(theme)
        } else {
            icon_button("pipe-describe-follow", words.follow, icons::starting()).disabled(session.is_none()).on_press(see).build(theme)
        };
        let light = LIGHT.map(|(at, alpha)| (at, c.text.alpha(alpha)));
        return field.child(request).children(said).child(action).children(busy.then(|| fibre(&light, 1.0, sizes::RADIUS_LG, 3.2)));
    }
    let typed = rune_kit::headless::text_field::TextField::input(&detail.describe, sizes::BODY)
        .key("pipe-describe")
        .label(words.title)
        .placeholder(words.title, c.text_faint)
        .on_edit(|app: &mut Atrium| super::detail(app).map(|detail| &mut detail.describe).expect("the field of the pipeline shown"))
        .on_submit(describe)
        .build()
        .color(c.text)
        .no_focus_ring();
    let field = field.child(typed.grow(1.0).min_w(0.0));
    let field = field.children(answered.then(|| Button::new("pipe-describe-see", words.see).on_press(see).build(theme)));
    field.children((!js::trim(&detail.describe.text).is_empty()).then(|| icon_button("pipe-describe-send", words.send, icons::send_up()).on_press(describe).build(theme)))
}

/// A setting: its title, what it does, and its control under them, as wide as the panel.
fn setting(theme: &Theme, name: &str, hint: String, control: El) -> El {
    let c = &theme.colors;
    let hint = text(hint).font(sizes::CAPTION.lh(sizes::TEXT_2XS * 1.4)).color(c.text_muted).wrap().w_full();
    let words = col().w_full().gap(2.0).child(text(name.to_owned()).font(sizes::LABEL).color(c.text).wrap().w_full()).child(hint);
    col().w_full().px(2.0).py(12.0).gap(6.0).child(words).child(row().w_full().child(control))
}

fn settings(app: &Atrium, detail: &Detail, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let id = &detail.id;
    let line = |key: &'static str, name: &str, hint: &str, edit: &rune::TextEdit, max: usize, part: fn(&mut Detail) -> &mut rune::TextEdit, put: fn(&mut TeamInput, String)| {
        let id = id.clone();
        let field =
            Field::new(key, name, edit).placeholder(hint).tall().on_edit(move |app: &mut Atrium| super::detail(app).map(part).expect("the field of the pipeline shown")).on_change(
                move |app: &mut Atrium, tx: &mut Tx| {
                    let Some(edit) = super::detail(app).map(part) else { return };
                    if js::len(&edit.text) > max {
                        let cut = js::slice(&edit.text, 0, max);
                        edit.replace_text(cut);
                    }
                    let typed = edit.text.clone();
                    set(app, &id, Some(key), tx, |draft| put(draft, typed));
                },
            );
        field.build(theme)
    };
    let name = line("pipe-name", words.name, words.name_placeholder, &detail.name, MAX_NAME, |detail| &mut detail.name, |draft, typed| draft.name = typed);
    let note = line("pipe-note", words.note, words.note_placeholder, &detail.note, MAX_NOTE, |detail| &mut detail.note, |draft, typed| draft.note = typed);

    let mode = detail.draft.permission_mode.as_str().to_owned();
    let modes = MODES.iter().map(|mode| Opt::new(mode.as_str(), mode_label(mode.clone(), true))).collect();
    let mode = select("pipe-mode", words.mode, modes, Some(&mode), detail.mode_open).tall().list_width(236.0);
    let mode = mode.on_open(|app: &mut Atrium, open, _| {
        if let Some(detail) = super::detail(app) {
            detail.mode_open = open;
        }
    });
    let of = id.clone();
    let mode = mode.on_choose(move |app: &mut Atrium, mode, tx| set(app, &of, None, tx, |draft| draft.permission_mode = PermissionMode::from(mode))).build(theme, layer);

    let of = id.clone();
    let choose = move |app: &mut Atrium, account: &str, tx: &mut Tx| set(app, &of, None, tx, |draft| draft.account = Some(account.to_owned()));
    let account = account_menu(app, "setting", detail.draft.account.as_deref().unwrap_or_default(), words.account, choose);

    let spawned = detail.draft.spawned.clone().unwrap_or(SpawnedPolicy::Keep);
    let policies = &t().automata.spawned;
    let of = id.clone();
    let put = move |app: &mut Atrium, at: usize, tx: &mut Tx| set(app, &of, None, tx, |draft| draft.spawned = SPAWNED.get(at).cloned());
    let choices = SPAWNED.each_ref().map(|policy| (policy.as_str(), policies.options.get(policy.as_str()).unwrap_or_default(), None));
    let spawns = tabs("pipe-spawned", policies.title, choices, SPAWNED.iter().position(|policy| *policy == spawned), false, theme, put);
    let hint = if spawned == SpawnedPolicy::Hide { format!("{} {}", policies.hint, policies.hide_hint) } else { policies.hint.to_owned() };

    let rows = [
        Some(setting(theme, words.name, words.name_hint.to_owned(), name)),
        Some(setting(theme, words.note, words.note_hint.to_owned(), note)),
        Some(setting(theme, words.folder, words.folder_hint.to_owned(), folder(app, detail, cx))),
        Some(setting(theme, words.mode, words.mode_hint.to_owned(), mode)),
        account.map(|account| setting(theme, words.account, words.account_hint.to_owned(), account)),
        Some(setting(theme, policies.title, hint, spawns)),
    ];
    let heading = text(words.settings).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.text_secondary).pl(4.0).pb(6.0);
    let group = col().key("pipe-settings").w_full().role("region").label(words.settings).child(heading).child(frames::line(theme));
    group.children(rows.into_iter().flatten().flat_map(|row| [row, frames::line(theme)]))
}

fn folder_edit(app: &mut Atrium) -> &mut rune::TextEdit {
    super::detail(app).map(|detail| &mut detail.folder).expect("the field of the pipeline shown")
}

fn folder(app: &Atrium, detail: &Detail, cx: &mut Cx<Atrium>) -> El {
    let id = detail.id.clone();
    let of = id.clone();
    let props = move |app: &Atrium| {
        let home = app.state.store.home(None);
        let mut directories = folder_choices(app.state.sessions(), &home.roots, |a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        directories.extend(home.directories.iter().filter(|folder| !directories.contains(folder)).cloned().collect::<Vec<_>>());
        let value = super::draft(app, &of).map(|draft| draft.cwd.clone()).unwrap_or_default();
        FolderPickerProps { directories, value, placeholder: home_relative(home.roots.first().map_or("", String::as_str)), field: true }
    };
    let chosen = move |app: &mut Atrium, cwd: &str, tx: &mut Tx| set(app, &id, Some("pipe-folder"), tx, |draft| draft.cwd = cwd.to_owned());
    // the shared field has no edge
    let c = &app.look.theme.colors;
    let field = folder_picker(app, "pipe-folder", &detail.folder, props, folder_edit, chosen, cx);
    row().w_full().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.line).padding(1.0).child(field)
}

/// How a pipeline names an account: the one of this computer has no id of its own.
fn kept(account: &AccountInfo) -> &str {
    if account.id.is_empty() { "main" } else { &account.id }
}

fn account_name(account: &AccountInfo) -> &str {
    if account.name.is_empty() { t().common.accounts.main } else { &account.name }
}

/// Which account the pipeline runs on, when there are several.
fn account_chip(app: &Atrium, draft: &TeamInput) -> Option<String> {
    let accounts = app.state.accounts.accounts();
    let words = &t().teams.pipes;
    if accounts.len() < 2 {
        return None;
    }
    let own = draft.account.as_deref().unwrap_or_default();
    if draft.members.iter().any(|member| member.account.as_deref().is_some_and(|account| !account.is_empty() && account != own)) {
        return Some(words.accounts_per_agent.to_owned());
    }
    let account = accounts.iter().find(|account| kept(account) == own);
    Some(account.map_or_else(|| words.account_default.to_owned(), |account| (words.account)(account_name(account))))
}

/// The accounts, after the one chosen in the settings; none with a single account.
fn account_menu(app: &Atrium, key: &str, picked: &str, heading: &'static str, choose: impl Fn(&mut Atrium, &str, &mut Tx) + Clone + 'static) -> Option<El> {
    let accounts = app.state.accounts.accounts();
    if accounts.len() < 2 {
        return None;
    }
    let inherit = t().teams.account_default;
    let current = accounts.iter().find(|account| kept(account) == picked);
    let shown = current.map_or(inherit, account_name).to_owned();
    // one that is gone is no choice: the default is what applies
    let picked = current.map(|account| kept(account).to_owned()).unwrap_or_default();
    let button = Button::new("account", shown.clone()).icon(icons::its_me()).after(icons::sized(icons::chevron_down(), sizes::ICON_XS)).build(&app.look.theme);
    let items = move |app: &Atrium| {
        let words = &t().common.accounts;
        let tick = |on: bool| if on { icons::check() } else { el() };
        let row = |id: &str, name: &str| {
            let (id, choose, on) = (id.to_owned(), choose.clone(), id == picked);
            let key = if id.is_empty() { "account-default".to_owned() } else { format!("account-{id}") };
            Item::new(name).key(key).icon(tick(on)).radio(on).on_select(move |app: &mut Atrium, tx| choose(app, &id, tx))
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
        let manage = |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(atrium_core::state::desk::SettingsSection::Accounts), None));
        menu.separator().item(Item::new(words.manage).key("manage").on_select(manage))
    };
    Some(menu_under(format!("pipe-account-{key}"), button.label(format!("{heading}: {shown}")), items))
}
