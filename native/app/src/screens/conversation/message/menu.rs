//! The menu of a message, by a right click, its `…` or the keyboard, and the buttons that open it.

use rune::{Cx, El, LiveRegion, Tx, col, row};
use rune_kit::Placement;
use snowkite_core::protocol::{ClientMessage, ModelChoice, SessionState};
use snowkite_core::rules::machines::machine_of;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::NewSessionDraft;
use snowkite_core::state::list::labels::is_running;
use snowkite_core::state::rewind::OwnMessage;
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;
use snowkite_core::state::thread::points::{answer_of, model_name, point_of, retry_models};
use snowkite_core::words::t;

use super::{Message, Origin, Source, rewind, that_goes_back, to_field};
use crate::kit::icon_button;
use crate::screens::menus::{Item, MenuItems, context_menu, menu_under};
use crate::screens::shared::marks::{can_now, session_pin};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The key of what goes back, in a menu: the conversation and the message follow it.
pub(super) const GO_BACK: &str = "message-back-";
/// How many sessions a message can be sent to from its menu.
const DESTINATIONS: usize = 8;
/// How long "Copied" stays, in seconds.
const COPIED: f64 = 1.5;

/// The other conversations where these words can be quoted, the latest that moved first, and a new one.
pub(super) fn destinations(app: &Snowkite, text: &str, origin: &Origin) -> Vec<Item> {
    let to = |target: Option<&str>| {
        let (target, text, from) = (target.map(str::to_owned), text.to_owned(), origin.name.clone());
        move |app: &mut Snowkite, tx: &mut Tx| send_to(app, target.as_deref(), &text, &from, tx)
    };
    let mut others: Vec<_> = app
        .state
        .sessions()
        .iter()
        .filter(|session| session.id != origin.field && session.team.is_none() && session.trigger.is_none() && session.state != SessionState::Closed)
        .collect();
    others.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
    others.truncate(DESTINATIONS);
    let mut items: Vec<Item> = others
        .into_iter()
        .map(|session| {
            let key = format!("message-to-{}", session.id);
            let pin = session_pin(&format!("{key}-pin"), session, app.state.store.seen(), session.resting, None, false, &app.look.theme);
            Item::new(display_name(&session.name, session.title.as_deref())).key(key).icon(pin.a11y_hidden()).on_select(to(Some(&session.id)))
        })
        .collect();
    if can_now(&app.state.store, "create", None) {
        items.push(Item::new(t().session.message.new_session).key("message-to-new").icon(icons::plus()).apart(true).on_select(to(None)));
    }
    items
}

/// Quoted in the field of another session, shown with the keyboard there; `target`: none for a new one.
fn send_to(app: &mut Snowkite, target: Option<&str>, text: &str, from: &str, tx: &mut Tx) {
    super::bubble::done(app, tx);
    let field = target.unwrap_or(LAUNCHER_DRAFT);
    let ((), effects) = app.state.edit(|state, effects| state.thread.quotes.quote(field, text, Some(from), effects));
    app.apply(effects, tx);
    match target {
        Some(target) => {
            app.show(target, tx);
            to_field(target, tx);
        }
        None => app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default()))),
    }
}

fn items(app: &Snowkite, origin: &Origin, message: &Message) -> MenuItems {
    let words = &t().session.message;
    let text = message.text.clone();
    let mut menu = MenuItems::new(words.more).item(Item::new(words.copy).key("message-copy").icon(icons::copy()).on_select(move |_: &mut Snowkite, tx| tx.copy(text.clone())));
    let to = destinations(app, &message.text, origin);
    if !to.is_empty() {
        menu = menu.item(Item::new(words.send_to).key("message-send").icon(icons::forward()).submenu(to));
    }
    let Some(session) = origin.session.as_deref().and_then(|id| that_goes_back(app, id)) else { return menu };
    let id = session.id.clone();
    let all = app.state.items(&id);
    let point = point_of(all, message.id);
    let own = all.iter().find(|item| item.id == message.id).and_then(OwnMessage::of);
    let may = |kind| can_now(&app.state.store, kind, machine_of(&id));
    let mut apart = true;
    if may("fork") {
        let (of, own) = (id.clone(), own.clone());
        menu = menu.item(Item::new(words.fork).key("message-fork").icon(icons::fork()).apart(std::mem::take(&mut apart)).on_select(move |app: &mut Snowkite, tx| {
            let (_, effects) = app.state.fork_before(&of, point.fork, own.clone());
            app.apply(effects, tx);
        }));
    }
    if let Some(before) = point.rewind.filter(|_| may("previewRewind")) {
        let name = if message.mine { words.rewind.before } else { words.rewind.after };
        let item = Item::new(name).key(format!("{GO_BACK}{}-{}", origin.field, message.id)).icon(icons::undo()).apart(apart).disabled(is_running(session));
        menu = menu.item(item.on_select(move |app: &mut Snowkite, tx| rewind::open(app, &id, before, own.clone(), tx)));
    }
    menu
}

/// Whether the entry `item` (none: what follows them all) leaves with the "go back" that has the choice in a menu.
pub fn leaving(app: &Snowkite, session: &str, item: Option<u64>) -> bool {
    let lit = app.messages.lit.as_deref().and_then(|lit| lit.strip_prefix(session)?.strip_prefix('-')?.parse::<u64>().ok());
    let cut = lit.and_then(|lit| Some((lit, point_of(app.state.items(session), lit).rewind?)));
    // the message itself is what one points at
    cut.is_some_and(|(lit, before)| item.is_none_or(|item| item >= before && item != lit))
}

/// The words of a message as drawn, with the menu a right click opens on them. Where a passage is selected, the menu is
/// the system's: it copies it.
pub fn layer(app: &Snowkite, source: Source, message: Option<&Message>, thread: El, _: &mut Cx<Snowkite>) -> El {
    // the same key for what is still being written, so that it stays the same element once it is said
    let key = "message-words";
    let body = match message.filter(|message| !message.text.is_empty() && app.messages.picked.is_none()) {
        Some(message) => {
            let (origin, message) = (Origin::from(source), message.clone());
            context_menu(key, thread, move |app: &Snowkite| items(app, &origin, &message))
        }
        None => thread.key(key),
    };
    col().w_full().min_w(0.0).child(body)
}

fn copy_button(app: &Snowkite, key: String, text: Option<String>) -> El {
    let words = &t().session.message;
    let done = app.messages.copied.0 == key && app.messages.copied.1.is_copied();
    let (name, icon) = if done { (words.copied, icons::check()) } else { (words.copy, icons::copy()) };
    let button = icon_button(key.clone(), name, icon).small().disabled(text.is_none());
    let copy = move |_: &mut Snowkite, tx: &mut Tx| {
        let key = key.clone();
        tx.copy_then(text.clone().unwrap_or_default(), move |app: &mut Snowkite, copied, tx: &mut Tx| {
            if copied.is_ok() {
                app.messages.copied.0.clone_from(&key);
                app.messages.copied.1.trigger_tx(COPIED, tx);
                tx.announce(t().session.message.copied, LiveRegion::Polite);
            }
        });
    };
    button.on_press(copy).build(&app.look.theme)
}

/// A menu from the left edge of its button, as wide as one at the pointer.
pub(super) fn hung(menu: MenuItems) -> MenuItems {
    menu.placement(Placement::BottomStart).min_width(212.0)
}

fn more_button(app: &Snowkite, key: String, origin: Origin, message: Option<Message>) -> El {
    let button = icon_button(format!("{key}-trigger"), t().session.message.more, icons::more()).small().disabled(message.is_none());
    menu_under(key, button.build(&app.look.theme), move |app: &Snowkite| hung(message.as_ref().map_or_else(|| MenuItems::new(""), |message| items(app, &origin, message))))
}

/// The buttons of a message, seen while it is pointed at. `copies`: with the one that copies it, which a message of a
/// session has elsewhere.
pub fn buttons(app: &Snowkite, source: Source, message: &Message, copies: bool, _: &mut Cx<Snowkite>) -> El {
    let key = format!("message-{}-{}", source.field, message.id);
    let message = Some(message.clone()).filter(|message| !message.text.is_empty());
    let copy = copies.then(|| copy_button(app, format!("{key}-copy"), message.as_ref().map(|message| message.text.clone())));
    row().gap(2.0).items_center().children(copy).child(more_button(app, key, source.into(), message))
}

/// The buttons at the end of the turn `turn`: copy its answer, ask it again (`last`), its menu.
pub fn turn_buttons(app: &Snowkite, source: Source, turn: u64, last: bool, _: &mut Cx<Snowkite>) -> El {
    let key = format!("message-{}-{turn}", source.field);
    let answer = source.session.and_then(|id| Message::of_item(answer_of(app.state.items(id), turn)?, source.name)).filter(|message| !message.text.is_empty());
    let copy = copy_button(app, format!("{key}-copy"), answer.as_ref().map(|message| message.text.clone()));
    let again = source.session.filter(|id| last && asks_again(app, id)).map(|id| retry_button(app, format!("{key}-retry"), id.to_owned()));
    row().gap(2.0).items_center().child(copy).children(again).child(more_button(app, key, source.into(), answer))
}

fn asks_again(app: &Snowkite, id: &str) -> bool {
    that_goes_back(app, id).is_some_and(|session| !is_running(session)) && can_now(&app.state.store, "retry", machine_of(id))
}

fn retry_button(app: &Snowkite, key: String, id: String) -> El {
    let button = icon_button(format!("{key}-trigger"), t().session.message.retry, icons::refresh()).small();
    menu_under(key, button.build(&app.look.theme), move |app: &Snowkite| {
        let words = &t().session.message;
        let Some(session) = that_goes_back(app, &id).filter(|_| asks_again(app, &id)) else { return MenuItems::new("") };
        let retry = |model: Option<&str>| {
            let message = ClientMessage::Retry { session_id: id.clone(), model: model.map(str::to_owned) };
            move |app: &mut Snowkite, tx: &mut Tx| {
                app.act(tx, |desk| desk.send(&message));
            }
        };
        let home = app.state.store.home(None);
        let chosen = session.provider.as_ref().map_or(Some(&session.model), |provider| session.provider_models.as_ref()?.get(provider));
        let current = chosen.map(String::as_str).filter(|model| !model.is_empty()).unwrap_or("default");
        let offered: Vec<ModelChoice> = session.provider.as_ref().map_or_else(
            || home.models.clone(),
            |provider| {
                let models = home.worker_details.get(provider).map(|details| details.models.as_slice()).unwrap_or_default();
                models.iter().map(|model| ModelChoice { value: model.id.clone(), label: model.name.clone(), ..ModelChoice::default() }).collect()
            },
        );
        let models = &offered;
        let same = Item::new(words.retry).key("retry-same").icon(icons::refresh()).on_select(retry(None));
        let same = match models.iter().find(|model| model.value == current) {
            Some(model) => same.badge(model_name(model)),
            None => same,
        };
        let others = retry_models(models, current).into_iter().enumerate().map(|(at, model)| {
            let item = Item::new((words.retry_with)(model_name(model))).key(format!("retry-{}", model.value)).apart(at == 0);
            // under the words of the first one
            let item = item.icon(row().size(sizes::ICON_SM, sizes::ICON_SM)).on_select(retry(Some(&model.value)));
            match &model.description {
                Some(description) => item.help(description.clone()),
                None => item,
            }
        });
        hung(others.fold(MenuItems::new(words.more).item(same), MenuItems::item))
    })
}
