//! Settings > Keys (`src/command/KeysPanel.tsx`): the names of the keys kept, who each is for, who used it and when, and
//! the way to add, replace or delete one. Their values are never here: one being typed goes with its form.

use rune::{Cx, El, Tx, col, row, text};
use snowkite_core::help::format::{ago, folder_name, home_relative};
use snowkite_core::protocol::{ClientMessage, KeyScope, KeysState, KeysStorage, Secret, StoredKey, VaultScope};
use snowkite_core::rules::js;
use snowkite_core::state::accounts::keys::{is_stale, project_choices, sort_keys};
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::list::labels::Words;
use snowkite_core::words::t;

use super::entries::{self, Entries, Entry, MAX_VALUE, is_name};
use super::look::{BODY, Column, Look, slot};
use super::{Mode, mode, put, send};
use crate::kit::{Button, Opt, Tone, icon_button, over, select};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// In the choices of who a key is for.
const ALL: &str = "*";
/// More projects, or more automations, are counted.
const MAX_NAMED: usize = 3;

/// The key being added, or the one being replaced.
struct Form {
    replaces: Option<StoredKey>,
    entries: Entries,
    /// a project's folder, or `ALL`
    scope: String,
    scope_open: bool,
}

#[derive(Default)]
pub struct Open {
    form: Option<Form>,
}

fn state(app: &Snowkite) -> KeysState {
    let none = || KeysState { storage: KeysStorage::Memory, ..KeysState::default() };
    app.state.accounts.keys().cloned().unwrap_or_else(none)
}

fn edit(app: &mut Snowkite, replaces: Option<StoredKey>, tx: &mut Tx) {
    let here = app.state.desk.focused().and_then(|id| app.state.sessions().iter().find(|session| session.id == id)).and_then(|session| session.project.clone());
    let entries = Entries::new(replaces.as_ref().map_or("", |key| key.name.as_str()));
    tx.focus_when_shown(if replaces.is_some() { "entry-1-value" } else { "entry-1-name" }, false);
    app.links.open.keys.form = Some(Form { replaces, entries, scope: here.unwrap_or_else(|| ALL.to_owned()), scope_open: false });
}

/// The rows that say something: a name and a value.
fn filled(form: &Form) -> Vec<&Entry> {
    form.entries.rows.iter().filter(|row| !row.name().is_empty() && !row.value().is_empty()).collect()
}

/// A name the server would drop without a word keeps the form open.
fn can_save(form: &Form) -> bool {
    let filled = filled(form);
    !filled.is_empty() && filled.iter().all(|row| is_name(row.name()))
}

fn save(app: &mut Snowkite, tx: &mut Tx) {
    let Some(form) = app.links.open.keys.form.as_ref().filter(|form| can_save(form)) else { return };
    let filled = filled(form);
    if filled.iter().any(|row| js::len(row.value()) > MAX_VALUE) {
        app.act(tx, |desk| desk.toast(ToastKind::Error, &(t().common.notices.too_long)(MAX_VALUE as f64)));
        return;
    }
    let messages: Vec<ClientMessage> = match &form.replaces {
        Some(key) => vec![ClientMessage::ReplaceKey { id: key.id.clone(), value: Secret(filled[0].value().to_owned()) }],
        None => {
            let scope = if form.scope == ALL { VaultScope::All } else { VaultScope::Project { path: form.scope.clone() } };
            filled.iter().map(|row| ClientMessage::SaveKey { name: row.name().to_owned(), value: Secret(row.value().to_owned()), scope: scope.clone() }).collect()
        }
    };
    if messages.iter().all(|message| send(app, message, tx)) {
        app.links.open.keys.form = None;
    }
}

pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let look = Look::new(app, "links-keys", cx);
    let words = &t().settings.keys;
    let state = state(app);
    let lasting = state.storage != KeysStorage::Memory;
    let shown = sort_keys(&state.keys);
    let form = app.links.open.keys.form.as_ref();
    let mut layer = vec![];
    let add = |small: bool| {
        let button = Button::new("keys-add", words.add).icon(icons::plus()).on_press(|app: &mut Snowkite, tx: &mut Tx| edit(app, None, tx));
        if small { button.small() } else { button }.build(look.theme)
    };
    let body = col().key("links-keys").w_full().role("region").label(t().settings.prefs.sections.keys);
    let tools = (!shown.is_empty() && lasting && form.is_none()).then(|| row().w_full().justify_end().px(look.side()).child(add(true)));
    let warned = state.unreachable.as_ref().map(|_| row().w_full().px(look.side()).child(look.warning("keys-unreachable", words.unreachable, false)));
    let typing = form.map(|form| look.card([draw_form(app, form, look, &mut layer)]));
    let list = if !shown.is_empty() {
        Some(look.card([list(app, &state, &shown, look)]))
    } else {
        let said = match (lasting, state.unreachable.is_some()) {
            (true, _) => words.empty,
            (false, true) => words.empty_session,
            (false, false) => words.empty_memory,
        };
        form.is_none().then(|| look.card([look.empty(icons::key(), words.empty_title, said, lasting.then(|| add(false)))]))
    };
    let body = body.child(slot(tools)).child(slot(warned)).child(slot(typing)).child(slot(list));
    let kept = words.storage.get(state.storage.as_str()).filter(|_| lasting);
    over(body.child(slot(kept.map(|said| look.kept(icons::lock(), said, look.theme.colors.reply)))), layer)
}

/// Who a key is for: every session, a project by its folder's name, a trigger or a mod by its name, or that it is gone.
fn owner(app: &Snowkite, state: &KeysState, key: &StoredKey) -> String {
    let words = &t().settings.keys;
    let id = key.owner.as_deref().unwrap_or_default();
    let named = match key.scope {
        KeyScope::All => return words.everywhere.to_owned(),
        KeyScope::Project => return folder_name(id).to_owned(),
        KeyScope::Trigger => app.state.teams.automations().triggers.iter().find(|trigger| trigger.id == id).map(|trigger| trigger.input.name.clone()),
        _ => app.state.store.mods().iter().find(|each| each.id == id).map(|each| each.name.clone()).or_else(|| state.trashed_mods.as_ref()?.get(id).cloned()),
    };
    named.unwrap_or_else(|| words.gone.to_owned())
}

/// The names of the automations a key is linked to.
fn automations<'a>(app: &'a Snowkite, key: &'a StoredKey) -> impl Iterator<Item = &'a str> {
    let linked = key.triggers.as_deref().unwrap_or_default();
    app.state.teams.automations().triggers.iter().filter(|trigger| linked.contains(&trigger.id)).map(|trigger| trigger.input.name.as_str())
}

fn used_by(app: &Snowkite, state: &KeysState, key: &StoredKey, owner: &str) -> String {
    let words = &t().settings.keys;
    let id = key.owner.as_deref().unwrap_or_default();
    match key.scope {
        KeyScope::Trigger => (words.trigger)(owner),
        KeyScope::Mod if !app.state.store.mods().iter().any(|each| each.id == id) && state.trashed_mods.as_ref().is_some_and(|all| all.contains_key(id)) => {
            words.mod_in_trash.to_owned()
        }
        KeyScope::Mod => (words.r#mod)(owner),
        _ => {
            let shown = |names: Vec<String>, many: fn(f64) -> String| if names.len() > MAX_NAMED { many(names.len() as f64) } else { names.join(", ") };
            let projects = shown(key.used_in.iter().map(|folder| folder_name(folder).to_owned()).collect(), words.projects);
            let automations = shown(automations(app, key).map(words.trigger).collect(), words.automata);
            let used: Vec<String> = [projects, automations].into_iter().filter(|each| !each.is_empty()).collect();
            if used.is_empty() { words.unused.to_owned() } else { used.join(", ") }
        }
    }
}

fn list(app: &Snowkite, state: &KeysState, keys: &[StoredKey], look: Look) -> El {
    let words = &t().settings.keys;
    let c = &look.theme.colors;
    let columns = &words.columns;
    let now = app.links.now;
    let rows = keys.iter().map(|key| {
        let line = format!("key-{}", key.id);
        let to = |mode: Mode| {
            let line = line.clone();
            move |app: &mut Snowkite, tx: &mut Tx| put(app, &line, mode, "", tx)
        };
        if mode(app, &line) == Mode::Ask {
            let removed = key.id.clone();
            let remove = move |app: &mut Snowkite, tx: &mut Tx| {
                send(app, &ClientMessage::DeleteKey { id: removed.clone() }, tx);
            };
            let yes = Button::new(format!("{line}-yes"), words.remove).small().tone(Tone::Danger).on_press(remove);
            let no = Button::new(format!("{line}-no"), words.cancel).small().on_press(to(Mode::Show));
            let ask = match automations(app, key).count() {
                0 => (words.remove_ask)(&key.name),
                count => (words.remove_linked)(&key.name, count as f64),
            };
            return (line.clone(), vec![look.question(&line, &ask, yes, no)]);
        }
        let owner = owner(app, state, key);
        let name = text(key.name.clone()).font(BODY.mono()).color(c.text).truncate().max_w(224.0).shrink().help_when_truncated(key.name.clone());
        let everywhere = key.scope == KeyScope::All;
        let pill = row().max_w(192.0).h(26.0).px(8.0).items_center().radius(13.0).shrink();
        let pill = pill.border(1.0, if everywhere { c.accent } else { c.border }).fill(if everywhere { c.accent_soft } else { c.canvas });
        let pill = pill.child(text(owner.clone()).font(sizes::SMALL).color(c.text).truncate().shrink());
        let pill = if key.scope == KeyScope::Project { pill.help(home_relative(key.owner.as_deref().unwrap_or_default())) } else { pill };
        let used = if key.unsaved { text(words.unsaved).color(c.error) } else { text(used_by(app, state, key, &owner)).color(c.text_muted) }.font(BODY);
        let when = key.last_used.as_ref().map_or_else(|| words.never.to_owned(), |used| ago(&Words, (now - used.at) as i64));
        let when = text(when).font(if look.narrow { sizes::SMALL } else { BODY }).color(if is_stale(key, now) { c.permission } else { c.text_muted }).truncate().shrink();
        let when = match &key.last_used {
            Some(used) if !used.by.is_empty() => when.help(used.by.clone()),
            _ => when,
        };
        let replaced = key.clone();
        let replace = move |app: &mut Snowkite, tx: &mut Tx| edit(app, Some(replaced.clone()), tx);
        let replace = icon_button(format!("{line}-replace"), words.replace, icons::pencil()).on_press(replace).build(look.theme).description(key.name.clone());
        let remove = icon_button(format!("{line}-remove"), words.remove, icons::close()).on_press(to(Mode::Ask)).build(look.theme).description(key.name.clone());
        let actions = row().gap(4.0).child(replace).child(remove);
        if look.narrow {
            let ends = |first: El, last: El| row().w_full().gap(8.0).items_center().child(row().grow(1.0).min_w(0.0).child(first)).child(last);
            return (line, vec![col().w_full().padding(12.0).gap(4.0).role("listitem").child(ends(name, pill)).child(used.wrap()).child(ends(when, actions))]);
        }
        (line, vec![name, pill, used.wrap().shrink().min_w(0.0), when, actions])
    });
    if look.narrow {
        return col().key("keys-list").w_full().role("list").label(t().settings.prefs.sections.keys).children(look.lines(rows.map(|(line, mut cells)| (line, cells.remove(0)))));
    }
    let all = [
        Column::share(columns.name, 357.0),
        Column::share(columns.scope, 175.0),
        Column::share(columns.used_by, 254.0),
        Column::wide(columns.last_used, 130.0),
        Column::actions(columns.actions, 84.0),
    ];
    look.table("keys-list", t().settings.prefs.sections.keys, &all, rows)
}

fn typed(app: &mut Snowkite) -> Option<&mut Entries> {
    app.links.open.keys.form.as_mut().map(|form| &mut form.entries)
}

fn draw_form(app: &Snowkite, form: &Form, look: Look, layer: &mut Vec<El>) -> El {
    let words = &t().settings.keys;
    let c = &look.theme.colors;
    let title = form.replaces.as_ref().map_or_else(|| words.add.to_owned(), |key| (words.replace_title)(&key.name));
    let body = look.inside().key("key-form").role("group").label(title.clone());
    let body = body.children(form.replaces.as_ref().map(|_| text(title).font(sizes::STRONG).color(c.text).wrap()));
    let body = body.child(entries::rows(&form.entries, form.replaces.is_some(), typed, save, look));
    let scope = form.replaces.is_none().then(|| {
        let keys = state(app).keys;
        let projects = project_choices(app.state.sessions().iter().map(|session| session.project.as_deref()), &keys);
        let all = std::iter::once(Opt::new(ALL, words.everywhere)).chain(projects.iter().map(|project| Opt::new(project, home_relative(project)))).collect();
        let pick = select("key-scope", words.scope, all, Some(&form.scope), form.scope_open).list_width(CHOICES);
        let set = |app: &mut Snowkite, with: &dyn Fn(&mut Form)| {
            if let Some(form) = &mut app.links.open.keys.form {
                with(form);
            }
        };
        let pick = pick.on_open(move |app: &mut Snowkite, open, _| set(app, &|form| form.scope_open = open));
        let pick = pick.on_choose(move |app: &mut Snowkite, scope, _| set(app, &|form| scope.clone_into(&mut form.scope)));
        row().w_full().gap(12.0).items_center().child(look.body(words.scope)).child(row().grow(1.0).min_w(0.0).child(pick.build(look.theme, layer)))
    });
    let cancel = Button::new("key-cancel", words.cancel).on_press(|app: &mut Snowkite, _: &mut Tx| app.links.open.keys.form = None).build(look.theme);
    let go = Button::new("key-save", words.save).tone(Tone::Primary).disabled(!can_save(form)).on_press(save).build(look.theme);
    body.children(scope).child(row().w_full().gap(8.0).justify_end().child(cancel).child(go))
}

/// How wide the list of the projects is.
const CHOICES: f32 = 320.0;

#[cfg(test)]
mod tests {
    use futures::channel::mpsc::unbounded;
    use rune::{AppSpec, Env, Runtime};
    use serde_json::{Value, json};
    use snowkite_core::net::link::{Outbox, news};
    use snowkite_core::state::desk::SettingsSection;
    use snowkite_core::words;

    use super::*;

    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(panel, app, cx)
    }

    fn draw(rt: &mut Runtime<Snowkite>) {
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
    }

    fn click(rt: &mut Runtime<Snowkite>, key: &str) {
        let found = rt.elements().into_iter().find(|one| one.key.as_deref() == Some(key) && !one.exiting);
        let [x, y, w, h] = found.unwrap_or_else(|| panic!("{key} is not drawn")).rect;
        rt.pointer_move(x + w / 2.0, y + h / 2.0);
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        draw(rt);
    }

    /// The panel, with the automations `named` and one key they use.
    fn used(named: &[&str], used_in: &[&str]) -> Runtime<Snowkite> {
        words::follow(Some("en"));
        let (outbox, _, _) = Outbox::kept();
        let (_, inbox) = unbounded();
        let size = (1440.0, 900.0);
        let mut spec = AppSpec::<Snowkite>::without_init("Keys", size, view);
        spec.poll = Some(crate::poll);
        spec.fonts = crate::theme::sizes::FONTS;
        spec.families = crate::theme::sizes::FAMILIES;
        let mut rt = spec.with_state(Snowkite::new(outbox, inbox, None, None)).headless_runtime(size, Env { system_dark: true, scale: 1.0 });
        let triggers: Vec<Value> = named.iter().map(|name| json!({ "id": name, "token": "made-up", "createdAt": 1, "name": name, "cwd": "/work", "prompt": "Go", "kind": "cron", "cron": "0 8 * * *", "enabled": true })).collect();
        // one that was deleted since is not counted
        let ids: Vec<&str> = named.iter().copied().chain(["gone"]).collect();
        let key = json!({ "id": "k1", "name": "SHOP_KEY", "scope": "all", "usedIn": used_in, "triggers": ids });
        for message in [
            json!({ "t": "hello", "sessions": [], "roots": ["/work"], "onboarded": true }),
            json!({ "t": "triggers", "state": { "triggers": triggers, "runs": [], "hookBase": "" } }),
            json!({ "t": "keys", "state": { "storage": "keychain", "keys": [key] } }),
        ] {
            let text = message.to_string();
            rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        }
        rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Keys), None)));
        draw(&mut rt);
        rt
    }

    #[test]
    fn a_key_says_which_automations_use_it_and_what_its_removal_breaks() {
        let reads = |rt: &Runtime<Snowkite>, words: &str| rt.accessibility_json().to_string().contains(words);
        let mut rt = used(&["Nightly", "Checks"], &["/work/shop"]);
        let said = &t().settings.keys;
        assert!(reads(&rt, "shop, automaton Nightly, automaton Checks"));
        click(&mut rt, "key-k1-remove");
        assert!(reads(&rt, &(said.remove_linked)("SHOP_KEY", 2.0)));

        let mut rt = used(&["A", "B", "C", "D"], &[]);
        assert!(reads(&rt, &(said.automata)(4.0)) && !reads(&rt, "automaton A"));
        click(&mut rt, "key-k1-remove");
        assert!(reads(&rt, &(said.remove_linked)("SHOP_KEY", 4.0)));

        let mut rt = used(&[], &[]);
        assert!(reads(&rt, said.unused));
        click(&mut rt, "key-k1-remove");
        assert!(reads(&rt, &(said.remove_ask)("SHOP_KEY")));
    }
}
