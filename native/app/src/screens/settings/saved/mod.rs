//! What the user keeps under a name (`src/command/ProjectScripts.tsx`): a setup and an archive script and a check for
//! each repository. They are settings being changed (`settings::main`), which save themselves.

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use rune::{Cursor, Cx, El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use snowkite_core::help::format::{folder_name, home_relative, without_trailing_separator};
use snowkite_core::protocol::{ClientMessage, PermissionMode, Preferences, ProjectScripts};
use snowkite_core::rules::app_preferences::{MAX_PROJECT_SCRIPTS, MAX_SCRIPT};
use snowkite_core::rules::js;
use snowkite_core::rules::paths::is_full_path;
use snowkite_core::rules::providers::agent_clis;
use snowkite_core::rules::scripts::MAX_SCRIPT_MINUTES;
use snowkite_core::rules::tag_rules::seen_repos;
use snowkite_core::rules::tags::fold_tag;
use snowkite_core::state::teams::agents::agent_name;
use snowkite_core::state::{Change, desk, store};
use snowkite_core::words::t;

use crate::desktop::server;
use crate::kit::frames::empty;
use crate::kit::{Button, Create, Field, NumberField, Opt, Tone, Typed, icon_button, over, select};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::settings::main::{
    self as settings,
    look::{HINT, PHONE, heavier},
};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};
use rune_kit::headless;

/// The first column: a name, or what a script is for.
const NAMES: f32 = 176.0;

/// What is typed of each repository, by its path.
type Rows = Vec<(String, [TextEdit; 4])>;

#[derive(Default)]
pub struct Saved {
    /// in the order they were added while the settings are open
    projects: Rows,
    other: TextEdit,
    /// a path is typed in place of the list
    typing: bool,
    /// the one whose settings are shown, by its path
    unfolded: Option<String>,
    /// the menu open among what the sessions of a project start on
    choosing: Option<String>,
    /// what is typed of the minutes of each check, by the repository's path
    minutes: BTreeMap<String, Typed>,
    /// what a field writes in during the frame that closes it
    spare: TextEdit,
}

/// One of the fields of a row: whose rows, which side, and how many letters it takes.
#[derive(Clone, Copy)]
struct Side {
    rows: fn(&mut Saved) -> &mut Rows,
    at: usize,
    most: usize,
}

const SETUP: Side = Side { rows: |saved| &mut saved.projects, at: 0, most: MAX_SCRIPT };
const ARCHIVE: Side = Side { rows: |saved| &mut saved.projects, at: 1, most: MAX_SCRIPT };
const COMMANDS: Side = Side { rows: |saved| &mut saved.projects, at: 2, most: MAX_SCRIPT };
const CHECK: Side = Side { rows: |saved| &mut saved.projects, at: 3, most: MAX_SCRIPT };
/// What the queue stops the check after when nothing is given (`ProjectScripts::check_minutes`).
const USUAL_MINUTES: u64 = 20;

/// The rows say what is kept, but one that already does. Those that are new go last.
fn follow(rows: &mut Rows, kept: &[(&str, [&str; 4])]) {
    rows.retain(|(id, _)| kept.iter().any(|(there, _)| there == id));
    for (id, values) in kept {
        let at = rows.iter().position(|(there, _)| there == id).unwrap_or_else(|| {
            rows.push(((*id).to_owned(), Default::default()));
            rows.len() - 1
        });
        for (typed, value) in rows[at].1.iter_mut().zip(values) {
            if typed.text != *value {
                typed.replace_text(*value);
            }
        }
    }
}

/// Reads the settings as they are being changed.
fn told(app: &mut Snowkite) {
    let mut saved = std::mem::take(&mut app.saved);
    if let Some(now) = settings::draft(app) {
        let projects: Vec<_> = now
            .project_scripts
            .iter()
            .flatten()
            .map(|(root, scripts)| {
                let (commands, check) = (scripts.commands.as_deref().unwrap_or_default(), scripts.check.as_deref().unwrap_or_default());
                (root.as_str(), [scripts.setup.as_str(), scripts.archive.as_str(), commands, check])
            })
            .collect();
        follow(&mut saved.projects, &projects);
    }
    app.saved = saved;
}

/// Changes the settings, and the rows with them.
fn change(app: &mut Snowkite, tx: &mut Tx, edit: impl FnOnce(&mut Preferences)) {
    settings::change(app, tx, edit);
    told(app);
}

impl Place for Saved {
    fn changed(app: &mut Snowkite, change: &Change, _: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) if !app.state.desk.ui().settings_open => app.saved = Self::default(),
            Change::Desk(desk::Change::Dialogs) | Change::Store(store::Change::Preferences) => told(app),
            _ => {}
        }
    }
}

/// Escape leaves the field, not the settings.
fn leaves(_: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let leaves = event.key == Key::Escape;
    if leaves {
        tx.blur();
    }
    leaves
}

/// The field of one side of the row `id`; `set` keeps what is typed.
fn field(key: String, name: &str, id: &str, side: Side, typed: &[TextEdit; 4], set: fn(&mut Preferences, &str, String)) -> Field {
    let (read, id) = (id.to_owned(), id.to_owned());
    let field = Field::new(key, name, &typed[side.at]).on_key(leaves).on_edit(move |app: &mut Snowkite| {
        let Some(at) = (side.rows)(&mut app.saved).iter().position(|(there, _)| *there == read) else { return &mut app.saved.spare };
        &mut (side.rows)(&mut app.saved)[at].1[side.at]
    });
    field.on_change(move |app: &mut Snowkite, tx| {
        let Some((_, typed)) = (side.rows)(&mut app.saved).iter().find(|(there, _)| *there == id) else { return };
        let kept = js::head(&typed[side.at].text, side.most);
        // what is over is taken off the field too
        change(app, tx, |now| set(now, &id, kept));
    })
}

/// The repositories of the sessions that have no script yet.
fn free(app: &Snowkite) -> Vec<String> {
    let repos = app.state.sessions().iter().map(|session| session.repo.as_ref());
    let seen = seen_repos(repos, |a, b| fold_tag(a).cmp(&fold_tag(b)).then_with(|| b.cmp(a)));
    seen.into_iter().flat_map(|folder| folder.repos).map(|repo| repo.main).filter(|root| !app.saved.projects.iter().any(|(there, _)| there == root)).collect()
}

fn add_project(app: &mut Snowkite, root: &str, tx: &mut Tx) {
    change(app, tx, |now| {
        now.project_scripts.get_or_insert_default().insert(root.to_owned(), ProjectScripts::default());
    });
    app.saved.typing = false;
    app.saved.unfolded = Some(root.to_owned());
    app.saved.other.clear();
}

/// The path typed, as it is kept.
fn typed_root(saved: &Saved) -> &str {
    without_trailing_separator(saved.other.text.trim())
}

/// The path typed, when it is one that can be added.
fn valid_root(saved: &Saved) -> Option<&str> {
    Some(typed_root(saved)).filter(|root| is_full_path(root) && !saved.projects.iter().any(|(there, _)| there == root))
}

fn add_typed(app: &mut Snowkite, tx: &mut Tx) {
    if let Some(root) = valid_root(&app.saved).map(server::folder_there) {
        add_project(app, &root, tx);
    }
}

/// One choice of what the sessions of a project start on: "" leaves them as any other.
fn start(
    app: &Snowkite,
    root: &str,
    (which, name): (&str, &'static str),
    options: Vec<Opt>,
    chosen: &str,
    set: fn(&mut ProjectScripts, Option<String>),
    layer: &mut Vec<El>,
) -> El {
    let key = format!("scripts-{which}-{root}");
    let (opens, id) = (key.clone(), root.to_owned());
    let menu = select(&key, name, options, Some(chosen), app.saved.choosing.as_ref() == Some(&key)).list_width(320.0);
    let menu = menu.on_open(move |app: &mut Snowkite, open, _| app.saved.choosing = open.then(|| opens.clone()));
    let menu = menu.on_choose(move |app: &mut Snowkite, picked: &str, tx| {
        let picked = Some(picked.to_owned()).filter(|picked| !picked.is_empty());
        change(app, tx, |now| {
            if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(&id)) {
                set(scripts, picked);
            }
        });
    });
    row().grow(1.0).flex_basis(0.0).min_w(0.0).child(menu.build(&app.look.theme, layer))
}

/// The agent, the model, the permissions and the branch its new sessions start with.
fn starts(app: &Snowkite, root: &str, layer: &mut Vec<El>) -> Vec<(&'static str, El)> {
    let words = &t().settings.prefs.rows.project_scripts;
    let none = ProjectScripts::default();
    let draft = settings::draft(app);
    let scripts = draft.and_then(|now| now.project_scripts.as_ref()?.get(root)).unwrap_or(&none);
    let home = app.state.store.home(None);
    let known = app.state.store.preferences();
    let added = known.and_then(|known| known.agents.as_deref()).unwrap_or_default();
    let usual = || vec![Opt::new("", words.usual)];
    let mut agents = usual();
    agents.push(Opt::new("claude", "Claude"));
    let here = agent_clis(added).into_iter().filter(|cli| home.worker_status.contains_key(cli) || scripts.provider.as_ref() == Some(cli));
    agents.extend(here.map(|cli| Opt::new(&cli, agent_name(&cli, known))));
    let provider = scripts.provider.as_deref().unwrap_or_default();
    let mut models = vec![Opt::new("", words.usual)];
    if provider.is_empty() || provider == "claude" {
        models.extend(home.models.iter().map(|model| Opt::new(&model.value, &model.label)));
    } else if let Some(details) = home.worker_details.get(provider) {
        models.extend(details.models.iter().map(|model| Opt::new(&model.id, &model.name)));
    }
    let model = scripts.model.as_deref().unwrap_or_default();
    let offered = home.models.iter().any(|each| each.value == model) || home.worker_details.get(provider).is_some_and(|details| details.models.iter().any(|each| each.id == model));
    if !model.is_empty() && !offered {
        models.push(Opt::new(model, model));
    }
    let short = &t().session.modes.short;
    let modes = [("auto", short.auto), ("acceptEdits", short.accept_edits), ("manual", short.manual), ("plan", short.plan)];
    let modes = usual().into_iter().chain(modes.map(|(mode, name)| Opt::new(mode, name))).collect();
    let branch = usual().into_iter().chain([Opt::new("on", words.isolate_on), Opt::new("off", words.isolate_off)]).collect();
    let mode = scripts.permission_mode.as_ref().map_or("", |mode| mode.as_str());
    let own = scripts.isolate.map_or("", |own| if own { "on" } else { "off" });
    let agent = start(app, root, ("agent", words.agent), agents, provider, |scripts, picked| (scripts.provider, scripts.model) = (picked, None), layer);
    let model = start(app, root, ("model", words.model), models, model, |scripts, picked| scripts.model = picked, layer);
    let mode =
        start(app, root, ("mode", words.permissions), modes, mode, |scripts, picked| scripts.permission_mode = picked.map(|mode| PermissionMode::from(mode.as_str())), layer);
    let branch = start(app, root, ("branch", words.isolate), branch, own, |scripts, picked| scripts.isolate = picked.map(|own| own == "on"), layer);
    vec![(words.agent, agent), (words.model, model), (words.permissions, mode), (words.isolate, branch)]
}

fn project(app: &Snowkite, root: &str, typed: &[TextEdit; 4], phone: bool, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.project_scripts;
    let name = folder_name(root);
    let gone = root.to_owned();
    let open = app.saved.unfolded.as_deref() == Some(root);
    let remove = icon_button(format!("scripts-remove-{root}"), (words.remove)(name), icons::remove()).tone(Tone::Danger);
    let sure = &t().common.sure;
    let remove = sure::button(
        remove,
        Ask::new((sure.remove)(name), sure.remove_yes).said(sure.project),
        move |app: &mut Snowkite, tx: &mut Tx| {
            change(app, tx, |now| {
                now.project_scripts.get_or_insert_default().remove(&gone);
            });
        },
        theme,
    );
    let title = text(name.to_owned()).font(heavier(sizes::BODY, sizes::MEDIUM)).color(c.text).shrink_by(0.0);
    let place = text(home_relative(root)).font(HINT).color(c.text_muted).truncate().grow(1.0).min_w(0.0).help(root.to_owned());
    let turn = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_SM).color(c.text_muted).group_color(c.text);
    let folds =
        row().key(format!("scripts-fold-{root}")).grow(1.0).min_w(0.0).h(sizes::HEIGHT).gap(8.0).items_center().radius(sizes::RADIUS_SM).hover_group().cursor(Cursor::Pointer);
    let folds = folds.focus_ring(2.0, 2.0, c.focus).child(turn).child(title).child(place);
    let of = root.to_owned();
    let folds = headless::Button::new(folds).label(name.to_owned());
    let folds = folds.on_press(move |app: &mut Snowkite, _: &mut Tx| app.saved.unfolded = (!open).then(|| of.clone())).build().expanded(open);
    let head = row().w_full().gap(8.0).items_center().child(folds).child(remove);
    let region = col().key(format!("scripts-{root}")).w_full().role("region").label(name.to_owned()).child(head);
    if !open {
        return region;
    }
    let one = |side: Side, name: &'static str, placeholder: &str, set: fn(&mut Preferences, &str, String)| {
        let which = ["setup", "archive", "commands", "check"][side.at];
        let field = field(format!("scripts-{which}-{root}"), name, root, side, typed, set).placeholder(placeholder).code().rows(1, 12).build(theme);
        let said = text(name).font(HINT.lh(28.0)).color(c.text_secondary).a11y_hidden();
        if phone { col().w_full().child(said).child(field) } else { row().w_full().gap(8.0).items_start().child(said.w(NAMES)).child(col().grow(1.0).min_w(0.0).child(field)) }
    };
    let setup = one(SETUP, words.setup, words.placeholders.setup, |now, root, said| {
        if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(root)) {
            scripts.setup = said;
        }
    });
    let archive = one(ARCHIVE, words.archive, words.placeholders.archive, |now, root, said| {
        if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(root)) {
            scripts.archive = said;
        }
    });
    let commands = one(COMMANDS, words.commands, words.placeholders.commands, |now, root, said| {
        if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(root)) {
            scripts.commands = Some(said).filter(|said| !said.is_empty());
        }
    });
    let check = one(CHECK, words.check, words.placeholders.check, |now, root, said| {
        if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(root)) {
            scripts.check = Some(said).filter(|said| !said.is_empty());
        }
    });
    let check_hint = text(words.check_hint).font(HINT).color(c.text_muted).wrap().w_full().pl(if phone { 0.0 } else { NAMES + 8.0 });
    let line = |(name, control): (&'static str, El)| {
        let said = text(name).font(HINT.lh(28.0)).color(c.text_secondary).a11y_hidden();
        if phone { col().w_full().child(said).child(control) } else { row().w_full().gap(8.0).items_center().child(said.w(NAMES)).child(control) }
    };
    let minutes = line((words.check_minutes, minutes(app, root)));
    let starts: Vec<El> = starts(app, root, layer).into_iter().map(line).collect();
    let shared = root.to_owned();
    let share = Button::new(format!("scripts-share-{root}"), words.share).icon(icons::forward()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::ShareProject { root: shared.clone() }));
    });
    let hint = text(words.share_hint).font(HINT).color(c.text_muted).wrap().grow(1.0).min_w(0.0);
    let share = row().w_full().gap(12.0).items_center().child(hint).child(share.build(theme).shrink_by(0.0));
    region.child(
        col()
            .w_full()
            .pt(8.0)
            .pb(12.0)
            .pl(if phone { 0.0 } else { 22.0 })
            .gap(8.0)
            .children(starts)
            .child(setup)
            .child(archive)
            .child(check)
            .child(check_hint)
            .child(minutes)
            .child(commands)
            .child(share),
    )
}

/// How long the check of a project may take.
fn minutes(app: &Snowkite, root: &str) -> El {
    let words = &t().settings.prefs.rows.project_scripts;
    let kept = settings::draft(app).and_then(|now| now.project_scripts.as_ref()?.get(root)?.check_minutes);
    let none = Typed::default();
    let typed = app.saved.minutes.get(root).unwrap_or(&none);
    let (of, id) = (root.to_owned(), root.to_owned());
    let field = NumberField::new(&format!("scripts-minutes-{root}"), words.check_minutes, typed, kept, 1..=MAX_SCRIPT_MINUTES, USUAL_MINUTES);
    let field = field.on_change(
        move |app: &mut Snowkite| app.saved.minutes.entry(of.clone()).or_default(),
        move |app: &mut Snowkite, minutes, tx| {
            change(app, tx, |now| {
                if let Some(scripts) = now.project_scripts.as_mut().and_then(|all| all.get_mut(&id)) {
                    scripts.check_minutes = minutes;
                }
            });
        },
    );
    row().grow(1.0).min_w(0.0).child(field.build(&app.look.theme))
}

/// Asks for the path of a repository that was not seen.
fn type_path(app: &mut Snowkite, tx: &mut Tx) {
    app.saved.typing = true;
    tx.focus_when_shown("scripts-other", false);
}

/// What adds a repository, at the right of the title: one of those seen, or the path of another.
pub fn add_button(app: &Snowkite) -> Option<El> {
    if app.saved.projects.len() >= MAX_PROJECT_SCRIPTS {
        return None;
    }
    let theme = &app.look.theme;
    let words = &t().settings.prefs.rows.project_scripts;
    if free(app).is_empty() {
        return Some(Create::new("scripts-add", words.add).on(app.saved.typing).on_press(type_path, theme));
    }
    Some(menu_under("scripts-add", Create::new("scripts-add-trigger", words.add).build(theme), |app| {
        let words = &t().settings.prefs.rows.project_scripts;
        let seen = free(app).into_iter().fold(MenuItems::new(words.add), |menu, root| {
            let name = home_relative(&root);
            menu.item(Item::new(name).key(format!("scripts-add-{root}")).icon(icons::folder()).on_select(move |app: &mut Snowkite, tx: &mut Tx| add_project(app, &root, tx)))
        });
        seen.item(Item::new(words.elsewhere).key("scripts-add-other").icon(icons::folder_open()).apart(true).on_select(type_path))
    }))
}

/// The field of the path of a repository.
fn typing(app: &Snowkite, theme: &Theme) -> El {
    let words = &t().settings.prefs.rows.project_scripts;
    let saved = &app.saved;
    let typed = typed_root(saved);
    let field = Field::new("scripts-other", words.other, &saved.other).placeholder(words.other).on_edit(|app: &mut Snowkite| &mut app.saved.other);
    let field = field.on_submit(add_typed).on_key(|app: &mut Snowkite, event, tx| {
        let leaves = leaves(app, event, tx);
        app.saved.typing &= !leaves;
        leaves
    });
    let add = Button::new("scripts-add-typed", words.add).tone(Tone::Primary).disabled(valid_root(saved).is_none()).on_press(add_typed);
    let wrong = js::len(typed) > 2 && !is_full_path(typed);
    let wrong = wrong.then(|| text(words.invalid).key("scripts-invalid").font(HINT).color(theme.colors.text_muted).wrap().role("status"));
    let line = row().w_full().gap(8.0).items_center().child(col().grow(1.0).min_w(0.0).child(field.build(theme))).child(add.build(theme));
    col().key("scripts-typing").w_full().pb(8.0).gap(8.0).child(line).children(wrong)
}

/// The scripts of each repository, picked among those seen or typed.
pub fn scripts(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let phone = cx.window_width() <= PHONE;
    let mut layer = vec![];
    let projects: Vec<El> = app.saved.projects.iter().map(|(root, typed)| project(app, root, typed, phone, &mut layer)).collect();
    let words = &t().settings.prefs.rows.project_scripts;
    let none = projects.is_empty() && !app.saved.typing;
    let line = || el().w_full().py(6.0).child(el().w_full().h(1.0).fill(theme.colors.tint_2));
    let mut body = col().key("scripts").w_full().children(app.saved.typing.then(|| typing(app, theme)));
    if none {
        body = body.child(empty(icons::folder(), words.none, Some(words.none_text), theme).key("scripts-none").py(20.0));
    }
    for (at, one) in projects.into_iter().enumerate() {
        body = if at > 0 { body.child(line()) } else { body };
        body = body.child(one);
    }
    if !none {
        body = body.child(line()).child(text(words.shared).font(HINT).color(theme.colors.text_muted).wrap().w_full().pt(4.0));
    }
    // left, a path half typed is not found again, as on the page
    let body = body.on_unmount(|app: &mut Snowkite, _: &mut Tx| {
        (app.saved.typing, app.saved.choosing) = (false, None);
        app.saved.other.clear();
    });
    over(body, layer)
}
