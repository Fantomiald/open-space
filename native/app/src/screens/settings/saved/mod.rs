//! What the user keeps under a name (`src/command/Snippets.tsx`, `ProjectScripts.tsx`): prompts, and a setup and an
//! archive script for each repository. Both are settings being changed (`settings::main`), which save themselves.

#[cfg(test)]
mod tests;

use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx, col, el, row, text};
use snowkite_core::help::format::{folder_name, home_relative, without_trailing_separator};
use snowkite_core::protocol::{Preferences, ProjectScripts, Snippet};
use snowkite_core::rules::app_preferences::{MAX_PROJECT_SCRIPTS, MAX_SCRIPT, MAX_SNIPPET_NAME, MAX_SNIPPET_TEXT, MAX_SNIPPETS};
use snowkite_core::rules::js;
use snowkite_core::rules::paths::is_full_path;
use snowkite_core::rules::tag_rules::seen_repos;
use snowkite_core::rules::tags::fold_tag;
use snowkite_core::state::{Change, desk, store};
use snowkite_core::words::t;

use crate::kit::{Button, Field, Opt, icon_button, over, select};
use crate::screens::settings::main::{
    self as settings,
    look::{HINT, PHONE, heavier},
};
use crate::theme::{Theme, sizes};
use crate::{Place, Snowkite, icons};

/// The choice of the list that leads to typing a path: no repository is named so.
const OTHER: &str = "other";
/// The first column: a name, or what a script is for.
const NAMES: f32 = 176.0;

/// What is typed of each prompt (its third field is never shown), or of each repository, by its id.
type Rows = Vec<(String, [TextEdit; 3])>;

#[derive(Default)]
pub struct Saved {
    prompts: Rows,
    /// in the order they were added while the settings are open
    projects: Rows,
    other: TextEdit,
    /// a path is typed in place of the list
    typing: bool,
    /// the list is open
    open: bool,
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

const NAME: Side = Side { rows: |saved| &mut saved.prompts, at: 0, most: MAX_SNIPPET_NAME };
const TEXT: Side = Side { rows: |saved| &mut saved.prompts, at: 1, most: MAX_SNIPPET_TEXT };
const SETUP: Side = Side { rows: |saved| &mut saved.projects, at: 0, most: MAX_SCRIPT };
const ARCHIVE: Side = Side { rows: |saved| &mut saved.projects, at: 1, most: MAX_SCRIPT };
const COMMANDS: Side = Side { rows: |saved| &mut saved.projects, at: 2, most: MAX_SCRIPT };

/// The rows say what is kept, but one that already does. Those that are new go last.
fn follow(rows: &mut Rows, kept: &[(&str, [&str; 3])]) {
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
        let prompts: Vec<_> = now.snippets.iter().flatten().map(|each| (each.id.as_str(), [each.name.as_str(), each.text.as_str(), ""])).collect();
        let projects: Vec<_> = now
            .project_scripts
            .iter()
            .flatten()
            .map(|(root, scripts)| (root.as_str(), [scripts.setup.as_str(), scripts.archive.as_str(), scripts.commands.as_deref().unwrap_or_default()]))
            .collect();
        follow(&mut saved.prompts, &prompts);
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
fn field(key: String, name: &str, id: &str, side: Side, typed: &[TextEdit; 3], set: fn(&mut Preferences, &str, String)) -> Field {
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

fn snippet<'a>(now: &'a mut Preferences, id: &str) -> Option<&'a mut Snippet> {
    now.snippets.iter_mut().flatten().find(|each| each.id == id)
}

fn prompt_row(app: &Snowkite, id: &str, typed: &[TextEdit; 3], phone: bool) -> El {
    let theme = &app.look.theme;
    let words = &t().settings.prefs.rows.snippets;
    let named = field(format!("snippet-name-{id}"), words.name, id, NAME, typed, |now, id, name| {
        if let Some(each) = snippet(now, id) {
            each.name = name;
        }
    });
    let written = field(format!("snippet-text-{id}"), words.text, id, TEXT, typed, |now, id, text| {
        if let Some(each) = snippet(now, id) {
            each.text = text;
        }
    });
    let named = named.placeholder(words.name_placeholder).build(theme);
    let written = written.placeholder(words.text_placeholder).rows(2, 10);
    let written = if typed[1].text.starts_with('!') { written.code() } else { written }.build(theme);
    let gone = id.to_owned();
    let remove = icon_button(format!("snippet-remove-{id}"), (words.remove)(&typed[0].text), icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        change(app, tx, |now| now.snippets.get_or_insert_default().retain(|each| each.id != gone));
    });
    let remove = remove.build(theme);
    let wide = |inner: El| col().grow(1.0).min_w(0.0).child(inner);
    let line = row().w_full().gap(8.0).items_start();
    let body = if phone {
        col().w_full().gap(8.0).child(line.child(wide(named)).child(remove)).child(written)
    } else {
        line.child(col().w(NAMES).child(named)).child(wide(written)).child(remove)
    };
    col().key(format!("snippet-{id}")).w_full().gap(12.0).child(body).child(el().w_full().h(1.0).fill(theme.colors.tint_1))
}

fn add_prompt(app: &mut Snowkite, tx: &mut Tx) {
    let id = js::random_id(16);
    tx.focus_when_shown(format!("snippet-name-{id}"), false);
    change(app, tx, |now| now.snippets.get_or_insert_default().push(Snippet { id, name: String::new(), text: String::new() }));
}

/// The saved prompts and commands.
pub fn prompts(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let words = &t().settings.prefs.rows.snippets;
    let phone = cx.window_width() <= PHONE;
    let full = app.saved.prompts.len() >= MAX_SNIPPETS;
    let add = Button::new("snippets-add", words.add).icon(icons::plus()).disabled(full).on_press(add_prompt);
    let add = if full { add.help(words.full) } else { add };
    let rows = app.saved.prompts.iter().map(|(id, typed)| prompt_row(app, id, typed, phone));
    col().key("snippets").w_full().gap(12.0).children(rows).child(row().child(add.build(&app.look.theme)))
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
    if let Some(root) = valid_root(&app.saved).map(str::to_owned) {
        add_project(app, &root, tx);
    }
}

fn project(app: &Snowkite, root: &str, typed: &[TextEdit; 3], phone: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().settings.prefs.rows.project_scripts;
    let name = folder_name(root);
    let gone = root.to_owned();
    let remove = icon_button(format!("scripts-remove-{root}"), (words.remove)(name), icons::close()).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        change(app, tx, |now| {
            now.project_scripts.get_or_insert_default().remove(&gone);
        });
    });
    let title = text(name.to_owned()).font(heavier(sizes::BODY, sizes::MEDIUM)).color(c.text);
    let place = text(home_relative(root)).font(HINT).color(c.text_muted).truncate().grow(1.0).min_w(0.0).help(root.to_owned());
    let head = row().w_full().gap(8.0).items_center().child(title).child(place).child(remove.build(theme));
    let one = |side: Side, name: &'static str, placeholder: &str, set: fn(&mut Preferences, &str, String)| {
        let which = ["setup", "archive", "commands"][side.at];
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
    let body = col().key(format!("scripts-{root}")).w_full().gap(8.0).role("region").label(name.to_owned()).child(head).child(setup).child(archive).child(commands);
    body.child(el().w_full().pt(8.0).child(el().w_full().h(1.0).fill(c.tint_1)))
}

/// What adds a repository: the list of those seen, or the field of its path.
fn adding(app: &Snowkite, theme: &Theme, layer: &mut Vec<El>) -> El {
    let words = &t().settings.prefs.rows.project_scripts;
    let saved = &app.saved;
    let free = free(app);
    if !saved.typing && !free.is_empty() {
        let options = free.iter().map(|root| Opt::new(root, home_relative(root))).chain([Opt::new(OTHER, words.other)]).collect();
        let list = select("scripts-add", words.add, options, None, saved.open).placeholder(words.pick).list_width(320.0);
        let list = list.on_open(|app: &mut Snowkite, open, _| app.saved.open = open).on_choose(|app: &mut Snowkite, picked: &str, tx| {
            if picked == OTHER {
                app.saved.typing = true;
                tx.focus_when_shown("scripts-other", false);
            } else {
                add_project(app, picked, tx);
            }
        });
        return row().w(320.0).max_w_full().child(list.build(theme, layer));
    }
    let typed = typed_root(saved);
    let field = Field::new("scripts-other", words.other, &saved.other).placeholder(words.other).on_edit(|app: &mut Snowkite| &mut app.saved.other);
    let field = field.on_submit(add_typed).on_key(leaves).build(theme);
    let add = Button::new("scripts-add-typed", words.add).icon(icons::plus()).disabled(valid_root(saved).is_none()).on_press(add_typed);
    let wrong = js::len(typed) > 2 && !is_full_path(typed);
    let wrong = wrong.then(|| text(words.invalid).key("scripts-invalid").font(HINT).color(theme.colors.text_muted).wrap().role("status"));
    let line = row().w_full().gap(8.0).items_center().child(col().grow(1.0).min_w(0.0).child(field)).child(add.build(theme));
    col().w_full().gap(8.0).child(line).children(wrong)
}

/// The scripts of each repository, picked among those seen or typed.
pub fn scripts(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let phone = cx.window_width() <= PHONE;
    let mut layer = vec![];
    let mut body = col().key("scripts").w_full().gap(12.0).children(app.saved.projects.iter().map(|(root, typed)| project(app, root, typed, phone)));
    if app.saved.projects.len() < MAX_PROJECT_SCRIPTS {
        body = body.child(adding(app, theme, &mut layer));
    }
    // left, a path half typed is not found again, as on the page
    let body = body.on_unmount(|app: &mut Snowkite, _: &mut Tx| {
        (app.saved.typing, app.saved.open) = (false, false);
        app.saved.other.clear();
    });
    over(body, layer)
}
