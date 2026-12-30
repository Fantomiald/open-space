//! Session actions.

use std::rc::Rc;

use rune::{El, Tx};
use snowkite_core::protocol::{ClientMessage, ListSections, OpenTarget, Preferences, Session, SessionState};
use snowkite_core::rules::js;
use snowkite_core::rules::list_sections::{Listed, add_section, is_pinned, pin_session, place_run, place_session, placement_of};
use snowkite_core::rules::providers::{Capability, provider_can};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::ToastKind;
use snowkite_core::state::list::queue::can_mark_unread;
use snowkite_core::state::store::scope;
use snowkite_core::words::t;

use super::{Item, MenuItems, context_menu, menu_under};
use crate::{Snowkite, icons};

/// A screen action which needs the session id, such as renaming it.
pub type SessionCallback = Rc<dyn Fn(&mut Snowkite, &str, &mut Tx)>;
/// A screen action for resting or switching off a session.
pub type LeaveCallback = Rc<dyn Fn(&mut Snowkite, &str, Leaving, &mut Tx)>;
/// Rows only the calling screen can provide (search, keys, window actions).
pub type SessionRows = Rc<dyn Fn(&Snowkite, &str) -> Vec<Item>>;

/// The parts of the web menu which belong to its calling screen.
#[derive(Clone, Default)]
pub struct SessionActions {
    pub on_rename: Option<SessionCallback>,
    pub on_leave: Option<LeaveCallback>,
    pub find: Option<SessionRows>,
    pub keys: Option<SessionRows>,
    pub view: Option<SessionRows>,
    /// The web hides the new-section and open-in rows on a phone.
    pub phone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Rest,
    Off,
}

impl Leaving {
    /// The message to send after the screen has asked any question it needs.
    pub fn message(self, session_id: &str) -> ClientMessage {
        match self {
            Self::Rest => ClientMessage::Rest { session_id: session_id.to_owned() },
            Self::Off => ClientMessage::Forget { session_id: session_id.to_owned(), branch: None },
        }
    }
}

/// Sends a leaving choice after the calling screen's confirmation.
pub fn send_leaving(app: &mut Snowkite, tx: &mut Tx, session_id: &str, leaving: Leaving) {
    let message = leaving.message(session_id);
    app.act(tx, |desk| desk.send(&message));
}

fn find_session<'a>(app: &'a Snowkite, session_id: &str) -> Option<&'a Session> {
    app.state.sessions().iter().find(|session| session.id == session_id)
}

fn sections(app: &Snowkite) -> ListSections {
    app.state.store.preferences().and_then(|preferences| preferences.list_sections.clone()).unwrap_or_default()
}

fn by_tag(app: &Snowkite) -> bool {
    app.state.store.preferences().and_then(|preferences| preferences.sections_by_tag).unwrap_or(true)
}

fn can(app: &Snowkite, session: &Session, kind: &str) -> bool {
    let machine = session.machine.as_deref().and_then(|id| app.state.store.machine(id)).and_then(|machine| machine.scope.as_ref());
    scope::can(app.state.store.scope(), kind, machine)
}

fn tags(app: &Snowkite, session: &Session) -> Vec<String> {
    session
        .team
        .as_ref()
        .and_then(|team| app.state.teams.pipelines().runs.iter().find(|run| run.id == team.run_id).and_then(|run| run.tags.clone()))
        .or_else(|| session.tags.clone())
        .unwrap_or_default()
}

fn listed<'a>(session: &'a Session, tags: &'a [String]) -> Listed<'a> {
    Listed { id: &session.id, run_id: session.team.as_ref().map(|team| team.run_id.as_str()), tags }
}

fn send(app: &mut Snowkite, tx: &mut Tx, message: ClientMessage) {
    app.act(tx, |desk| desk.send(&message));
}

fn send_sections(app: &mut Snowkite, tx: &mut Tx, list_sections: ListSections) {
    let preferences = Preferences { list_sections: Some(list_sections), ..Preferences::default() };
    send(app, tx, ClientMessage::Preferences { preferences: Box::new(preferences) });
}

fn message_row(label: impl Into<String>, key: impl Into<String>, icon: El, message: ClientMessage) -> Item {
    Item::new(label).key(key).icon(icon).on_select(move |app: &mut Snowkite, tx| send(app, tx, message.clone()))
}

fn callback_row(label: impl Into<String>, key: impl Into<String>, icon: El, session_id: &str, callback: SessionCallback) -> Item {
    let session_id = session_id.to_owned();
    Item::new(label).key(key).icon(icon).on_select(move |app: &mut Snowkite, tx| callback(app, &session_id, tx))
}

fn leave_row(label: impl Into<String>, key: impl Into<String>, icon: El, session_id: &str, leaving: Leaving, callback: LeaveCallback) -> Item {
    let session_id = session_id.to_owned();
    Item::new(label).key(key).icon(icon).on_select(move |app: &mut Snowkite, tx| callback(app, &session_id, leaving, tx))
}

fn blocked_row(label: impl Into<String>, key: impl Into<String>, icon: El) -> Item {
    Item::new(label).key(key).icon(icon).description(t().composer.composer.claude_only).aria_disabled(true).wrap(true)
}

fn with_rows(mut menu: MenuItems, rows: Option<&SessionRows>, app: &Snowkite, session_id: &str) -> MenuItems {
    if let Some(rows) = rows {
        for item in rows(app, session_id) {
            menu = menu.item(item);
        }
    }
    menu
}

fn file_session_in(app: &mut Snowkite, tx: &mut Tx, session_id: &str, section: Option<&str>, current: ListSections) {
    let Some(session) = find_session(app, session_id).cloned() else { return };
    let by_tag = by_tag(app);
    let (next, notice) = if let Some(team) = session.team.as_ref() {
        let members: Vec<String> =
            app.state.sessions().iter().filter(|each| each.team.as_ref().is_some_and(|each| each.run_id == team.run_id)).map(|each| each.id.clone()).collect();
        (place_run(&current, &team.run_id, &members, section), None)
    } else {
        let next = place_session(&current, session_id, section);
        let tags = session.tags.clone().unwrap_or_default();
        let holder = placement_of(&next, Listed { id: &session.id, run_id: None, tags: &tags }, by_tag)
            .and_then(|placement| next.sections.iter().find(|each| each.id == placement))
            .filter(|holder| Some(holder.id.as_str()) != section)
            .map(|holder| (t().session.list.held_by_tag)(&holder.name));
        (next, holder)
    };
    send_sections(app, tx, next);
    if let Some(notice) = notice {
        app.act(tx, |desk| desk.toast(ToastKind::Info, &notice));
    }
}

fn file_session(app: &mut Snowkite, tx: &mut Tx, session_id: &str, section: Option<&str>) {
    let current = sections(app);
    file_session_in(app, tx, session_id, section, current);
}

fn new_section(app: &mut Snowkite, tx: &mut Tx, session_id: &str) {
    let current = sections(app);
    let id = js::random_id(16);
    let next = add_section(&current, &id, t().session.list.new_section);
    if next == current {
        return;
    }
    file_session_in(app, tx, session_id, Some(&id), next);
    app.act(tx, |desk| {
        desk.name_section(Some(&id));
        desk.hide_list(false);
    });
}

pub fn turn_pin(app: &mut Snowkite, session_id: &str, tx: &mut Tx) -> bool {
    let may = scope::can_set(app.state.store.scope(), "listSections") && find_session(app, session_id).is_some_and(|session| session.trigger.is_none());
    if may {
        toggle_pin(app, tx, session_id);
    }
    may
}

fn toggle_pin(app: &mut Snowkite, tx: &mut Tx, session_id: &str) {
    let Some(session) = find_session(app, session_id).cloned() else { return };
    let current = sections(app);
    let tags = tags(app, &session);
    let listed = listed(&session, &tags);
    let next = pin_session(&current, listed, !is_pinned(&current, listed));
    send_sections(app, tx, next);
}

fn open_terminal(app: &mut Snowkite, tx: &mut Tx, session_id: &str) {
    let effects = app.state.edit(|state, effects| state.workspace.tabs.open_terminal(Some(session_id), Some(session_id), &state.store, effects)).1;
    app.apply(effects, tx);
}

/// The localized rows for one session. The id is read again for every frame, so an open menu follows server news.
pub fn menu_items(app: &Snowkite, session_id: &str, actions: &SessionActions) -> MenuItems {
    rows(app, session_id, actions, false)
}

/// The same from the list of sessions, where one that was read can be marked as unread.
pub fn list_menu_items(app: &Snowkite, session_id: &str, actions: &SessionActions) -> MenuItems {
    rows(app, session_id, actions, true)
}

fn rows(app: &Snowkite, session_id: &str, actions: &SessionActions, in_list: bool) -> MenuItems {
    let words = &t().session.detail;
    let Some(session) = find_session(app, session_id) else { return MenuItems::new(words.more) };
    let mut menu = MenuItems::new(display_name(&session.name, session.title.as_deref()));
    let asleep = session.resting || session.state == SessionState::Closed;
    let current = sections(app);
    let tags = tags(app, session);
    let listed = listed(session, &tags);
    let pinned = is_pinned(&current, listed);
    let shown_in = placement_of(&current, listed, by_tag(app)).filter(|placement| current.sections.iter().any(|section| section.id == *placement)).map(str::to_owned);
    let files = scope::can_set(app.state.store.scope(), "listSections");
    let rules = scope::can_set(app.state.store.scope(), "tagRules");
    let here = session.machine.is_none();
    let remotes = here && can(app, session, "remoteControl");
    let remote_blocked = !provider_can(session.provider.as_deref(), Capability::Remote) && session.remote.is_none();
    let terminal = can(app, session, if here { "openTerminal" } else { "terminalOpen" });
    let opens = here && can(app, session, "openIn");

    if asleep {
        menu = menu.item(message_row(words.wake, "wake", icons::wake(), ClientMessage::Wake { session_id: session.id.clone() }).help(words.wake_title));
    }
    if in_list && can(app, session, "unread") && can_mark_unread(session, app.state.store.seen()) {
        menu = menu.item(message_row(words.mark_unread, "unread", icons::unread(), ClientMessage::Unread { session_id: session.id.clone() }));
    }
    if !asleep && files && session.trigger.is_none() {
        let id = session.id.clone();
        menu = menu.item(
            Item::new(if pinned { words.unpin } else { words.pin })
                .key(if pinned { "unpin" } else { "pin" })
                .icon(if pinned { icons::unpin() } else { icons::pin() })
                .on_select(move |app: &mut Snowkite, tx| toggle_pin(app, tx, &id)),
        );
        let id = session.id.clone();
        let mut choices =
            vec![Item::new(t().session.list.unsorted).key("file-unsorted").radio(shown_in.is_none()).on_select(move |app: &mut Snowkite, tx| file_session(app, tx, &id, None))];
        for section in &current.sections {
            let id = session.id.clone();
            let section_id = section.id.clone();
            choices.push(
                Item::new(section.name.clone())
                    .key(format!("file-{}", section.id))
                    .radio(shown_in.as_deref() == Some(section.id.as_str()))
                    .on_select(move |app: &mut Snowkite, tx| file_session(app, tx, &id, Some(&section_id))),
            );
        }
        if !actions.phone {
            let id = session.id.clone();
            choices
                .push(Item::new(t().session.list.new_section).key("file-new").icon(icons::plus()).apart(true).on_select(move |app: &mut Snowkite, tx| new_section(app, tx, &id)));
        }
        menu = menu.item(Item::new(words.file_in).key("file-in").icon(icons::inbox()).submenu(choices));
        if rules && session.team.is_none() {
            let id = session.id.clone();
            menu = menu.item(Item::new(words.make_rule).key("make-rule").icon(icons::layers()).on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.make_rule(&id))));
        }
    }

    if actions.on_rename.is_some() && (asleep || (files && session.trigger.is_none())) {
        menu = menu.separator();
    }
    if let Some(callback) = actions.on_rename.clone() {
        menu = menu.item(callback_row(words.rename, "rename", icons::pencil(), &session.id, callback));
        if session.resumable {
            if provider_can(session.provider.as_deref(), Capability::Duplicate) {
                let id = session.id.clone();
                menu = menu.item(
                    Item::new(words.duplicate)
                        .key("duplicate")
                        .icon(icons::duplicate())
                        .help(words.duplicate_title)
                        .on_select(move |app: &mut Snowkite, tx| app.act(tx, |desk| desk.duplicate(&id))),
                );
            } else {
                menu = menu.item(blocked_row(words.duplicate, "duplicate", icons::duplicate()));
            }
        }
    }
    menu = with_rows(menu, actions.find.as_ref(), app, session_id);
    menu = with_rows(menu, actions.view.as_ref(), app, session_id);

    if actions.on_rename.is_some() && (remotes || actions.keys.is_some() || opens || terminal) {
        menu = menu.separator();
    }
    if actions.on_rename.is_some() && remotes {
        if remote_blocked {
            menu = menu.item(blocked_row(t().focus.remote_on, "remote", icons::phone()));
        } else {
            let helped = session.remote.as_ref().map_or_else(
                || t().session.remote.off.to_owned(),
                |remote| {
                    let state = t().session.remote.states.get(remote.state.as_str()).unwrap_or(remote.state.as_str());
                    (t().session.remote.on)(state)
                },
            );
            let enabled = session.remote.is_none();
            menu = menu.item(
                message_row(t().focus.remote_on, "remote", icons::phone(), ClientMessage::RemoteControl { session_id: session.id.clone(), enabled }).checked(!enabled).help(helped),
            );
        }
    }
    menu = with_rows(menu, actions.keys.as_ref(), app, session_id);

    if actions.on_rename.is_some() && (opens || terminal) && !actions.phone {
        let mut choices = vec![];
        if opens {
            let folder = if cfg!(target_os = "macos") {
                "Finder"
            } else if cfg!(windows) {
                words.explorer
            } else {
                words.files
            };
            choices.push(message_row(folder, "open-folder", icons::folder(), ClientMessage::OpenIn { session_id: session.id.clone(), target: OpenTarget::Folder, file: None }));
        }
        if terminal {
            let id = session.id.clone();
            choices.push(Item::new(words.terminal).key("open-terminal").icon(icons::terminal()).on_select(move |app: &mut Snowkite, tx| open_terminal(app, tx, &id)));
        }
        if opens {
            for editor in app.state.store.editors() {
                let target = OpenTarget::from(editor.id.as_str());
                choices.push(message_row(
                    editor.name.clone(),
                    format!("open-{}", editor.id.as_str()),
                    icons::code(),
                    ClientMessage::OpenIn { session_id: session.id.clone(), target, file: None },
                ));
            }
        }
        menu = menu.item(Item::new(words.open_in).key("open-in").icon(icons::folder_open()).submenu(choices));
    }

    if let Some(callback) = actions.on_leave.clone() {
        menu = menu.separator();
        if !asleep {
            menu = menu.item(leave_row(words.rest, "rest", icons::rest(), &session.id, Leaving::Rest, callback.clone()).help(words.rest_title));
        }
        menu = menu.item(leave_row(words.switch_off, "off", icons::power(), &session.id, Leaving::Off, callback).help(words.switch_off_title).danger(true).apart(false));
    }
    menu
}

/// A context area which opens the session menu at the press point.
pub fn session_context_menu(key: impl Into<String>, area: El, session_id: impl Into<String>, actions: SessionActions) -> El {
    let session_id = session_id.into();
    context_menu(key, area, move |app| menu_items(app, &session_id, &actions))
}

/// A trigger which opens the session menu below it.
pub fn session_menu_under(key: impl Into<String>, trigger: El, session_id: impl Into<String>, actions: SessionActions) -> El {
    let session_id = session_id.into();
    menu_under(key, trigger, move |app| menu_items(app, &session_id, &actions))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;
    use std::sync::mpsc::Receiver;

    use futures::channel::mpsc::unbounded;
    use rune::{Cx, El, Env, Runtime, el};
    use serde_json::{Value, json};
    use snowkite_core::net::link::{News, Outbox};
    use snowkite_core::protocol;
    use snowkite_core::words::t;

    use super::{Leaving, MenuItems, SessionActions, list_menu_items, menu_items, session_context_menu, session_menu_under};
    use crate::Snowkite;
    use crate::screens::menus::{Action, Entry, Item};

    fn actions() -> SessionActions {
        SessionActions { on_rename: Some(Rc::new(|_, _, _| {})), on_leave: Some(Rc::new(|_, _, _, _| {})), ..SessionActions::default() }
    }

    fn context_body(_: &Snowkite, _: &mut Cx<Snowkite>) -> El {
        session_context_menu("context", el().key("area").w_full().h_full(), "a", actions())
    }

    fn under_body(_: &Snowkite, _: &mut Cx<Snowkite>) -> El {
        session_menu_under("under", el().w_full().h_full(), "a", actions())
    }

    fn context_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(context_body, app, cx)
    }

    fn under_view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        crate::frame(under_body, app, cx)
    }

    fn window(view: fn(&Snowkite, &mut Cx<Snowkite>) -> El) -> (Runtime<Snowkite>, Receiver<String>) {
        let (outbox, _, sent) = Outbox::kept();
        let (_, news) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, news, None, None), view, (500.0, 400.0), Env::new(true, 1.0));
        rt.frame(0.0);
        (rt, sent)
    }

    fn frame(rt: &mut Runtime<Snowkite>) {
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
            rt.settle_all();
        }
    }

    fn hears(rt: &mut Runtime<Snowkite>, value: Value) {
        let message = protocol::parse(&value.to_string()).expect("a message");
        rt.update(|app, tx| app.hear(News::Message(Box::new(message)), tx));
        frame(rt);
    }

    fn session(extra: Value) -> Value {
        let mut base = json!({ "id": "a", "name": "A", "state": "wait", "resumable": true });
        for (key, value) in extra.as_object().expect("session fields") {
            base[key] = value.clone();
        }
        base
    }

    fn hello(session: Value) -> Value {
        json!({
            "t": "hello",
            "sessions": [session],
            "preferences": { "listSections": { "sections": [{ "id": "one", "name": "One" }], "placed": {} } },
            "editors": [{ "id": "vscode", "name": "VS Code" }]
        })
    }

    fn messages(sent: &Receiver<String>) -> Vec<Value> {
        sent.try_iter().map(|text| serde_json::from_str(&text).expect("a sent message")).collect()
    }

    fn find_in_items<'a>(items: &'a [Item], key: &str) -> Option<&'a Item> {
        items.iter().find_map(|item| if item.key.as_deref() == Some(key) { Some(item) } else { item.children.as_deref().and_then(|children| find_in_items(children, key)) })
    }

    fn find_item<'a>(entries: &'a [Entry], key: &str) -> Option<&'a Item> {
        entries.iter().find_map(|entry| {
            let Entry::Item(item) = entry else { return None };
            if item.key.as_deref() == Some(key) { Some(item.as_ref()) } else { item.children.as_deref().and_then(|children| find_in_items(children, key)) }
        })
    }

    fn find_action(entries: &[Entry], key: &str) -> Option<Action> {
        find_item(entries, key).and_then(|item| item.action.clone())
    }

    fn pick(rt: &mut Runtime<Snowkite>, actions: &SessionActions, key: &str) {
        rt.update(|app, tx| {
            let menu = menu_items(app, "a", actions);
            let action = find_action(&menu.entries, key).unwrap_or_else(|| panic!("no action for {key}"));
            action(app, tx);
        });
        frame(rt);
    }

    #[test]
    fn context_and_under_button_open_the_session_menu() {
        let (mut context, _) = window(context_view);
        hears(&mut context, hello(session(json!({}))));
        context.secondary_down(20.0, 20.0);
        context.secondary_up(20.0, 20.0);
        frame(&mut context);
        assert!(context.presented("context-menu").is_some());

        let (mut under, _) = window(under_view);
        hears(&mut under, hello(session(json!({}))));
        under.click("under-trigger");
        frame(&mut under);
        assert!(under.presented("under-menu").is_some());
    }

    #[test]
    fn session_actions_keep_the_protocol_message_shapes() {
        let (mut rt, sent) = window(context_view);
        hears(&mut rt, hello(session(json!({ "resting": true }))));
        pick(&mut rt, &actions(), "wake");
        assert!(messages(&sent).contains(&json!({ "t": "wake", "sessionId": "a" })));

        let (mut rt, sent) = window(context_view);
        hears(&mut rt, hello(session(json!({}))));
        pick(&mut rt, &actions(), "remote");
        pick(&mut rt, &actions(), "open-folder");
        pick(&mut rt, &actions(), "open-vscode");
        let sent = messages(&sent);
        assert!(sent.contains(&json!({ "t": "remoteControl", "sessionId": "a", "enabled": true })));
        assert!(sent.contains(&json!({ "t": "openIn", "sessionId": "a", "target": "folder" })));
        assert!(sent.contains(&json!({ "t": "openIn", "sessionId": "a", "target": "vscode" })));
    }

    #[test]
    fn a_provider_blocked_duplicate_keeps_its_explanation() {
        let (mut rt, _) = window(context_view);
        hears(&mut rt, hello(session(json!({ "provider": "codex" }))));
        rt.update(|app, _| {
            let menu = menu_items(app, "a", &actions());
            let duplicate = find_item(&menu.entries, "duplicate").expect("the duplicate row");
            assert!(duplicate.aria_disabled);
            assert_eq!(duplicate.description.as_deref(), Some(t().composer.composer.claude_only));
            assert!(duplicate.action.is_none());
        });
    }

    #[test]
    fn sections_and_leaving_keep_their_choices() {
        let (mut rt, sent) = window(context_view);
        hears(&mut rt, hello(session(json!({}))));
        pick(&mut rt, &actions(), "file-one");
        pick(&mut rt, &actions(), "pin");
        let sent = messages(&sent);
        assert!(sent.iter().any(|message| message["t"] == "preferences" && message["preferences"]["listSections"]["placed"]["a"] == "one"));
        assert!(sent.iter().any(|message| message["t"] == "preferences" && message["preferences"]["listSections"]["pinned"] == json!(["a"])));
        assert_eq!(serde_json::to_value(Leaving::Rest.message("a")).unwrap(), json!({ "t": "rest", "sessionId": "a" }));
        assert_eq!(serde_json::to_value(Leaving::Off.message("a")).unwrap(), json!({ "t": "forget", "sessionId": "a" }));
    }

    fn labels(rt: &mut Runtime<Snowkite>, rows: fn(&Snowkite, &str, &SessionActions) -> MenuItems) -> Vec<String> {
        let mut labels = vec![];
        rt.update(|app, _| {
            labels = rows(app, "a", &actions()).entries.into_iter().filter_map(|entry| if let Entry::Item(item) = entry { Some(item.label) } else { None }).collect();
        });
        labels
    }

    #[test]
    fn unread_is_offered_from_the_list_alone_and_only_for_what_was_read() {
        let (mut rt, sent) = window(context_view);
        let words = &t().session.detail;
        let read = json!({ "turns": 2, "lastSeq": 5, "seenSeq": 5 });
        let with = |more: Value| {
            let mut all = read.clone();
            all.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            hello(session(all))
        };
        hears(&mut rt, with(json!({})));
        assert_eq!(
            labels(&mut rt, list_menu_items),
            [words.mark_unread, words.pin, words.file_in, words.make_rule, words.rename, words.duplicate, t().focus.remote_on, words.open_in, words.rest, words.switch_off]
        );
        assert!(!labels(&mut rt, menu_items).iter().any(|label| label == words.mark_unread), "not from its own window");
        for more in [json!({ "state": "work" }), json!({ "unread": true }), json!({ "turns": 0 }), json!({ "state": "closed" }), json!({ "pausedUntil": 9e15 })] {
            hears(&mut rt, with(more.clone()));
            assert!(!labels(&mut rt, list_menu_items).iter().any(|label| label == words.mark_unread), "{more}");
        }
        hears(&mut rt, with(json!({ "resting": true })));
        assert_eq!(labels(&mut rt, list_menu_items)[..2], [words.wake, words.mark_unread]);
        messages(&sent);
        rt.update(|app, tx| find_action(&list_menu_items(app, "a", &actions()).entries, "unread").expect("the unread row")(app, tx));
        assert!(messages(&sent).contains(&json!({ "t": "unread", "sessionId": "a" })));
    }

    #[test]
    fn leaving_has_one_separator_before_rest_and_none_before_switch_off() {
        let (mut rt, _) = window(context_view);
        hears(&mut rt, hello(session(json!({}))));
        rt.update(|app, _| {
            let menu = menu_items(app, "a", &actions());
            let separators = menu.entries.iter().filter(|entry| matches!(entry, Entry::Separator)).count();
            assert_eq!(separators, 3);
        });
    }
}
