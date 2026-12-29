//! The chat bots (`src/command/Messengers.tsx`): the invitation to link one while there is none, then a tile for each
//! with its menu; linking one step by step, its settings and its removal each in a small window.
//!
//! A bot's keys are typed here and sent; the server never says them back.

use std::collections::BTreeSet;

use rune::{Color, Cx, El, Shadow, Span, TextEdit, TextStyle, Tx, col, el, rich, row, text};
use snowkite_core::protocol::{ClientMessage, LogLevel, Message, Messenger, MessengerInput, MessengerKind, MessengerProblem, Secret};
use snowkite_core::rules::js;
use snowkite_core::rules::messengers::{MESSENGER_KINDS, is_slack_app_token, is_token, messenger_name, slack_app_address};
use snowkite_core::words::t;

use super::link::{CODE, NARROW, choice, done, steps, waits};
use super::look::{Look, copyable, name_field};
use super::send;
use super::tiles::{Light, Tile, list, lit, removal};
use crate::icons::marks::{ChatApp, chat_app};
use crate::kit::qr::qr_code;
use crate::kit::{Button, Dialog, Field, Opt, Tone, icon_button, over, select, switch};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::settings::main::look::Row;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const MODELS: [(&str, &str); 3] = [("haiku", "Haiku"), ("sonnet", "Sonnet"), ("opus", "Opus")];
/// `MESSENGER_MODEL`, shared/messengers.ts.
const MODEL: &str = "haiku";
/// `MAX_MESSENGERS`, shared/messengers.ts: past it, the server says nothing.
const MAX_BOTS: usize = 10;
/// A field of its settings.
const FIELD: f32 = 176.0;

/// The window open over the bots.
enum Asked {
    /// the app of a new one
    App,
    /// none: a new one, until the server has it
    Link(Option<String>),
    Settings(String),
    Remove(String),
}

#[derive(Default)]
struct Linking {
    /// those there before
    known: BTreeSet<String>,
    kind: MessengerKind,
    token: TextEdit,
    /// the second key of a Slack app
    app_token: TextEdit,
    /// a new one was asked for: the next that comes is it
    sent: bool,
    /// the server was given a token, and has not answered
    checking: bool,
    wrong: Option<&'static str>,
    by_hand: bool,
    /// another phone was asked for, and the server still has the one of before
    forgetting: bool,
    /// where the keyboard was last placed for
    step: Step,
}

/// What is shown, for the keyboard to follow: it moves only when this changes.
#[derive(Clone, Copy, Default, PartialEq)]
enum Step {
    #[default]
    Token,
    /// whether its code is there
    Phone(bool),
    Done,
}

#[derive(Default)]
pub struct Open {
    asked: Option<Asked>,
    linking: Linking,
    name: TextEdit,
    /// its name as last saved: what the server says next may still be the one before
    saved: String,
    model_open: bool,
}

#[cfg(test)]
impl Open {
    pub fn typed(&self) -> &str {
        &self.linking.token.text
    }
}

fn bots(app: &Snowkite) -> &[Messenger] {
    &app.state.teams.automations().messengers
}

fn bot<'a>(app: &'a Snowkite, id: &str) -> Option<&'a Messenger> {
    bots(app).iter().find(|bot| bot.id == id)
}

/// The one being linked, once the server has it.
fn linked(app: &Snowkite) -> Option<&Messenger> {
    match &app.links.open.bots.asked {
        Some(Asked::Link(Some(id))) => bot(app, id),
        _ => None,
    }
}

/// The words of an app.
struct Service {
    needs: &'static str,
    create: &'static str,
    create_text: &'static str,
    open: &'static str,
    paste: &'static str,
    token: &'static str,
    token_placeholder: &'static str,
    token_hint: &'static str,
    link_chat: &'static str,
    relink: &'static str,
    confirm: &'static str,
    wrong_token: &'static str,
    not_token: &'static str,
}

fn service(kind: &MessengerKind) -> Service {
    macro_rules! service {
        ($words:expr) => {{
            let words = $words;
            Service {
                needs: words.needs,
                create: words.create,
                create_text: words.create_text,
                open: words.open,
                paste: words.paste,
                token: words.token,
                token_placeholder: words.token_placeholder,
                token_hint: words.token_hint,
                link_chat: words.link_chat,
                relink: words.relink,
                confirm: words.confirm,
                wrong_token: words.wrong_token,
                not_token: words.not_token,
            }
        }};
    }
    let services = &t().automata.connections.services;
    match kind {
        MessengerKind::Discord => service!(&services.discord),
        MessengerKind::Slack => service!(&services.slack),
        _ => service!(&services.telegram),
    }
}

/// Where a bot of this app is made.
fn made_at(kind: &MessengerKind) -> String {
    match kind {
        MessengerKind::Discord => "https://discord.com/developers/applications".to_owned(),
        MessengerKind::Slack => {
            let words = &t().automata.connections.slack_app;
            slack_app_address(words.description, words.command, words.hint)
        }
        _ => "https://t.me/BotFather".to_owned(),
    }
}

fn problem_words(kind: &MessengerKind, problem: &MessengerProblem) -> String {
    let words = &t().automata.connections;
    let app = messenger_name(kind);
    match problem {
        MessengerProblem::Token => service(kind).wrong_token.to_owned(),
        MessengerProblem::Elsewhere => (words.problems.elsewhere)(),
        MessengerProblem::Network => (words.problems.network)(app),
        MessengerProblem::Chat => (words.problems.chat)(app),
        MessengerProblem::Other(_) => words.problem.to_owned(),
    }
}

// ---- what the server says

/// The server said how the bots are.
pub fn changed(app: &mut Snowkite) {
    let gone = match &app.links.open.bots.asked {
        Some(Asked::Link(Some(id)) | Asked::Settings(id) | Asked::Remove(id)) => bot(app, id).is_none(),
        _ => false,
    };
    if gone {
        close(app);
        return;
    }
    if let Some(Asked::Settings(id)) = &app.links.open.bots.asked {
        app.links.open.bots.saved = bot(app, id).map(|bot| bot.name.clone()).unwrap_or_default();
    }
    let linking = &app.links.open.bots.linking;
    if matches!(app.links.open.bots.asked, Some(Asked::Link(None))) && linking.sent {
        let Some(id) = bots(app).iter().find(|bot| !linking.known.contains(&bot.id) && bot.kind == linking.kind).map(|bot| bot.id.clone()) else { return };
        app.links.open.bots.asked = Some(Asked::Link(Some(id)));
    }
    let Some(there) = linked(app).map(|bot| bot.linked) else { return };
    let linking = &mut app.links.open.bots.linking;
    linking.forgetting &= there;
    if std::mem::take(&mut linking.checking) || linking.sent {
        // it has the token: nothing of it is kept
        (linking.token, linking.app_token, linking.wrong, linking.sent) = Default::default();
    }
}

/// What it was asked may never have reached it: said, the token kept to be sent again.
pub fn server_gone(app: &mut Snowkite) {
    let linking = &mut app.links.open.bots.linking;
    if linking.forgetting {
        close(app);
    } else if std::mem::take(&mut linking.checking) {
        linking.wrong = Some(t().settings.no_server);
    }
}

/// It refused something: a token it was given may be that.
pub fn heard(app: &mut Snowkite, message: &Message) {
    if matches!(message, Message::Toast { kind: LogLevel::Error, .. }) {
        app.links.open.bots.linking.checking = false;
    }
}

fn step(app: &Snowkite) -> Step {
    let Some(bot) = linked(app) else { return Step::Token };
    match &bot.problem {
        Some(MessengerProblem::Token) => Step::Token,
        None if bot.linked && !app.links.open.bots.linking.forgetting => Step::Done,
        _ => Step::Phone(ready(bot)),
    }
}

/// Another step has the keyboard: what had it is gone.
pub fn follow(app: &mut Snowkite, tx: &mut Tx) {
    if matches!(app.links.open.bots.asked, Some(Asked::Link(_))) && step(app) != app.links.open.bots.linking.step {
        focus(app, tx);
    }
}

fn focus(app: &mut Snowkite, tx: &mut Tx) {
    let step = step(app);
    app.links.open.bots.linking.step = step;
    match step {
        Step::Token => tx.focus_when_shown("bot-token", false),
        Step::Phone(true) => tx.focus_when_shown("bot-here", false),
        Step::Phone(false) => {}
        Step::Done => tx.focus_when_shown("bot-finish", false),
    }
}

// ---- what is asked

fn close(app: &mut Snowkite) {
    app.links.open.bots = Open::default();
}

fn quit(app: &mut Snowkite, _: &mut Tx) {
    close(app);
}

/// Another one: its app first.
fn add(app: &mut Snowkite, tx: &mut Tx) {
    app.links.open.bots = Open { asked: Some(Asked::App), ..Open::default() };
    tx.focus_when_shown("bots-pick-telegram", false);
}

fn link_new(app: &mut Snowkite, kind: MessengerKind, tx: &mut Tx) {
    let known = bots(app).iter().map(|bot| bot.id.clone()).collect();
    app.links.open.bots = Open { asked: Some(Asked::Link(None)), linking: Linking { known, kind, ..Linking::default() }, ..Open::default() };
    focus(app, tx);
}

/// Links a phone to it, in place of the one it has; or gives it another token.
fn relink(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    let Some(bot) = bot(app, id) else { return };
    let (forgetting, kind) = (bot.linked, bot.kind.clone());
    if (forgetting || bot.problem == Some(MessengerProblem::Chat)) && !send(app, &ClientMessage::RelinkMessenger { id: id.to_owned() }, tx) {
        return;
    }
    app.links.open.bots = Open { asked: Some(Asked::Link(Some(id.to_owned()))), linking: Linking { forgetting, kind, ..Linking::default() }, ..Open::default() };
    focus(app, tx);
}

fn submit(app: &mut Snowkite, tx: &mut Tx) {
    let linking = &app.links.open.bots.linking;
    let kind = linking.kind.clone();
    let slack = kind == MessengerKind::Slack;
    let token = js::trim(&linking.token.text).to_owned();
    let app_token = js::trim(&linking.app_token.text).to_owned();
    if token.is_empty() || linking.checking {
        return;
    }
    if slack && app_token.is_empty() {
        tx.focus_when_shown("bot-app-token", false);
        return;
    }
    let words = &t().automata.connections.errors;
    let bot = linked(app);
    let wrong = if !is_token(&kind, &token) {
        Some(service(&kind).not_token)
    } else if slack && !is_slack_app_token(&app_token) {
        Some(words.app_token)
    } else if bot.is_none() && bots(app).len() >= MAX_BOTS {
        Some(words.too_many)
    } else {
        let (id, mut messenger) = match bot {
            Some(bot) => (Some(bot.id.clone()), input(bot)),
            // one without a name is called after its app
            None => (None, MessengerInput { kind: Some(kind.clone()), name: messenger_name(&kind).to_owned(), mark_relayed: Some(false), ..Default::default() }),
        };
        messenger.token = Some(Secret(token));
        messenger.app_token = slack.then_some(Secret(app_token));
        let (new, left) = (id.is_none(), send(app, &ClientMessage::SaveMessenger { id, messenger }, tx));
        let linking = &mut app.links.open.bots.linking;
        linking.sent |= new && left;
        linking.checking = left;
        (!left).then_some(t().settings.no_server)
    };
    app.links.open.bots.linking.wrong = wrong;
}

fn input(bot: &Messenger) -> MessengerInput {
    MessengerInput {
        kind: Some(bot.kind.clone()),
        name: bot.name.clone(),
        token: None,
        app_token: None,
        all_sessions: bot.all_sessions,
        mark_relayed: Some(bot.mark_relayed),
        model: bot.model.clone(),
    }
}

/// The one whose settings are open.
fn set_up(app: &Snowkite) -> Option<&Messenger> {
    match &app.links.open.bots.asked {
        Some(Asked::Settings(id)) => bot(app, id),
        _ => None,
    }
}

/// Changes one of its settings, the rest as the server has it.
fn save(app: &mut Snowkite, tx: &mut Tx, with: impl FnOnce(&mut MessengerInput)) -> bool {
    let Some(bot) = set_up(app) else { return false };
    let (id, mut messenger) = (bot.id.clone(), input(bot));
    messenger.name.clone_from(&app.links.open.bots.saved);
    with(&mut messenger);
    send(app, &ClientMessage::SaveMessenger { id: Some(id), messenger }, tx)
}

fn save_name(app: &mut Snowkite, tx: &mut Tx) {
    let name = js::trim(&app.links.open.bots.name.text).to_owned();
    if !name.is_empty() && name != app.links.open.bots.saved && save(app, tx, |input| input.name.clone_from(&name)) {
        app.links.open.bots.saved = name;
    }
}

// ---- the bots

pub fn panel(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let look = Look::new(app, "links-bots", cx);
    let words = &t().automata.connections;
    let bots = bots(app);
    let room = cx.layout_size("links-bots").map_or(0.0, |[width, _]| width) - 2.0 * look.side();
    let add = (!bots.is_empty() && bots.len() < MAX_BOTS).then(|| Button::new("bots-add", words.add).icon(icons::plus()).on_press(add).build(look.theme));
    let mine = match bots {
        [] => invitation(room, look),
        [one] if !look.phone => {
            let tile = tile(one, look.theme).laid(Some(room), look.theme);
            col().w_full().pt(12.0).px(look.side()).role("list").label(words.title).child(tile)
        }
        _ => list("bots-list", words.title, bots.iter().map(|bot| tile(bot, look.theme).build(look.theme)).collect(), room, look),
    };
    let body = col().key("links-bots").w_full().role("group").label(words.title).child(look.title(words.title, true, add).key("group-bots"));
    body.child(mine)
}

/// None yet: what one does, beside a phone that shows it.
fn invitation(room: f32, look: Look) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let title = text(words.invite_title).font(TextStyle::new(sizes::TEXT_LG, sizes::SEMIBOLD).lh(sizes::TEXT_LG * 1.3)).color(c.text).wrap();
    let intro = text(words.intro).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().max_w(384.0);
    let links = MESSENGER_KINDS.map(|kind| {
        let button = Button::new(format!("bots-link-{}", kind.as_str()), messenger_name(&kind)).icon(chat_app(ChatApp::of(&kind), sizes::ICON_SM));
        button.on_press(move |app: &mut Snowkite, tx: &mut Tx| link_new(app, kind.clone(), tx)).build(look.theme)
    });
    let said = col().padding(24.0).gap(8.0).items_start().justify_center().child(title).child(intro);
    let said = said.child(row().w_full().flex_wrap().pt(10.0).gap(8.0).children(links));
    let stage = col().items_center().justify_end().clip_rounded(0.0).child(chat(ChatApp::Telegram, false, look.theme));
    let line = || el().fill(c.tint_2);
    let card = if look.phone { col() } else { row().min_h(240.0).items_stretch() };
    let card = card.key("bots-invite").w_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.node).border(1.0, c.tint_3);
    let card = if look.phone {
        card.child(said.w_full()).child(line().w_full().h(1.0)).child(lit(stage.w_full().h(208.0), [room, 208.0], look.theme))
    } else {
        let half = |side: El| side.grow(1.0).flex_basis(0.0).min_w(0.0);
        card.child(half(col().justify_center().child(said))).child(line().w(1.0)).child(lit(half(stage), [room / 2.0, 240.0], look.theme))
    };
    row().w_full().pt(12.0).px(look.side()).child(card)
}

/// A phone where a bot asks for a permission; `small`: on a tile.
fn chat(brand: ChatApp, small: bool, theme: &Theme) -> El {
    let words = &t().automata.connections.preview;
    let c = &theme.colors;
    let ([width, height], corner, size) = if small { ([176.0, 128.0], 18.0, sizes::TEXT_2XS) } else { ([240.0, 208.0], 24.0, sizes::TEXT_XS) };
    let font = TextStyle::new(size, sizes::REGULAR).lh(size * 1.4);
    let strong = TextStyle { weight: sizes::MEDIUM, ..font };
    let within = [corner - 4.0, corner - 4.0, 0.0, 0.0];
    let bar = if small { row().px(12.0).py(6.0) } else { row().px(14.0).pt(12.0).pb(10.0) };
    let bar = bar.w_full().gap(8.0).items_center().corners(within).fill(c.head).child(chat_app(brand, 20.0).radius(10.0));
    let bar = bar.child(text("Snowkite").font(strong).color(c.text));
    let session = "api-refactor";
    let asks = rich(format!("{session} {}", words.asks), vec![Span::new(0, session.len()).weight(sizes::MEDIUM).color(c.text)]);
    let command = text("npm run build").font(TextStyle::new(11.0, sizes::REGULAR).mono().lh(15.4)).color(c.text);
    let bubble = |corners: [f32; 4]| col().max_w(width - 32.0).px(10.0).py(8.0).corners(corners);
    let asks = bubble([12.0, 12.0, 12.0, 4.0]).gap(2.0).fill(c.tint_3).child(asks.font(font).color(c.text_secondary).wrap()).child(command);
    let key = |said: &'static str| row().grow(1.0).flex_basis(0.0).py(5.0).center().radius(6.0).fill(c.tint_2).child(text(said).font(strong).color(c.text));
    let keys = row().w_full().gap(4.0).child(key(words.allow)).child(key(words.deny));
    let answer = (!small).then(|| {
        let said = text(words.answer).font(font).color(Color::WHITE).wrap();
        row().w_full().justify_end().child(bubble([12.0, 12.0, 4.0, 12.0]).fill(brand.color()).child(said))
    });
    let talk = col().w_full().px(12.0).pt(10.0).gap(6.0).items_start().child(asks).child(keys).children(answer);
    let screen = col().w_full().h_full().corners(within).clip_rounded(0.0).fill(c.work).child(bar).child(el().w_full().h(1.0).fill(c.tint_2)).child(talk);
    let ring = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_4, inset: false };
    let phone = col().size(width, height).px(4.0).pt(4.0).corners([corner, corner, 0.0, 0.0]).fill(c.floor).box_shadow(ring);
    phone.box_shadow(Shadow { y: 10.0, blur: 24.0, spread: 0.0, color: c.shade_2, ..ring }).child(screen).a11y_hidden()
}

fn tile(bot: &Messenger, theme: &Theme) -> Tile {
    let words = &t().automata.connections;
    let key = format!("bot-{}", bot.id);
    let works = bot.linked && bot.problem.is_none();
    let (state, asks) = match &bot.problem {
        Some(MessengerProblem::Token) => (words.problem, Some(words.replace_token)),
        Some(MessengerProblem::Chat) => (words.problem, Some(words.link_short)),
        Some(_) => (words.problem, None),
        None if bot.linked => (words.linked, None),
        None => (words.waiting, Some(words.link_short)),
    };
    let below = asks.map(|said| {
        let id = bot.id.clone();
        let link = move |app: &mut Snowkite, tx: &mut Tx| relink(app, &id, tx);
        Button::new(format!("{key}-link"), said).small().on_press(link).build(theme).description(bot.name.clone())
    });
    Tile {
        art: chat(ChatApp::of(&bot.kind), true, theme),
        name: bot.name.clone(),
        light: if works { Light::On } else { Light::Wait },
        state: state.to_owned(),
        meta: bot.username.as_ref().map(|username| format!("@{username}")).unwrap_or_default(),
        note: bot.problem.as_ref().map(|problem| problem_words(&bot.kind, problem)),
        more: Some(menu(&key, bot, works, theme)),
        below,
        key,
    }
}

/// Its button is keyed `<key>-more-trigger`.
fn menu(key: &str, bot: &Messenger, works: bool, theme: &Theme) -> El {
    let more = icon_button("", t().session.detail.more, icons::more()).build(theme).description(bot.name.clone());
    let (id, relinked) = (bot.id.clone(), service(&bot.kind).relink);
    menu_under(format!("{key}-more"), more, move |_| {
        let words = &t().automata.connections;
        let item = |key: &str, said: &str, icon: El, then: fn(&mut Snowkite, &str, &mut Tx)| {
            let id = id.clone();
            Item::new(said).key(key).icon(icon).on_select(move |app: &mut Snowkite, tx: &mut Tx| then(app, &id, tx))
        };
        let mut items = MenuItems::new(t().session.detail.more).item(item("bot-settings", words.settings, icons::settings(), |app, id, tx| {
            let Some(name) = bot_name(app, id) else { return };
            let mut open = Open { asked: Some(Asked::Settings(id.to_owned())), saved: name.clone(), ..Open::default() };
            open.name.replace_text(name);
            app.links.open.bots = open;
            tx.focus_when_shown("bot-name", false);
        }));
        if works {
            items = items.item(item("bot-test", words.test, icons::message(), test)).item(item("bot-relink", relinked, icons::phone(), relink));
        }
        items.item(
            item("bot-remove", words.confirm_remove, icons::remove(), |app, id, tx| {
                app.links.open.bots = Open { asked: Some(Asked::Remove(id.to_owned())), ..Open::default() };
                tx.focus_when_shown("device-ask-no", false);
            })
            .danger(true),
        )
    })
}

fn bot_name(app: &Snowkite, id: &str) -> Option<String> {
    bot(app, id).map(|bot| bot.name.clone())
}

fn test(app: &mut Snowkite, id: &str, tx: &mut Tx) {
    send(app, &ClientMessage::TestMessenger { id: id.to_owned() }, tx);
}

// ---- its windows

pub fn dialog(app: &Snowkite, cx: &Cx<Snowkite>) -> Option<El> {
    let look = Look { theme: &app.look.theme, phone: false, narrow: cx.window_width() <= NARROW };
    match app.links.open.bots.asked.as_ref()? {
        Asked::App => Some(apps(look, cx)),
        Asked::Link(_) => Some(linking(app, look, cx)),
        Asked::Settings(_) => settings(app, look, cx),
        Asked::Remove(id) => {
            let words = &t().automata.connections;
            let bot = bot(app, id)?;
            let title = (words.confirm_title)(&bot.name);
            Some(removal(&title, words.confirm_remove, &[format!("{} {}", words.confirm, service(&bot.kind).confirm)], remove, quit, look.theme, cx))
        }
    }
}

/// What could not leave is said, and it is still asked.
fn remove(app: &mut Snowkite, tx: &mut Tx) {
    let Some(Asked::Remove(id)) = &app.links.open.bots.asked else { return };
    let message = ClientMessage::DeleteMessenger { id: id.clone() };
    if send(app, &message, tx) {
        close(app);
    }
}

/// The apps a bot can be in.
fn apps(look: Look, cx: &Cx<Snowkite>) -> El {
    let one = |kind: MessengerKind| {
        let mark = chat_app(ChatApp::of(&kind), 36.0).radius(sizes::RADIUS_MD);
        let (key, name, needs) = (format!("bots-pick-{}", kind.as_str()), messenger_name(&kind), service(&kind).needs);
        choice(&key, mark, name, needs, false, look, move |app, tx| link_new(app, kind.clone(), tx))
    };
    let body = col().key("bots-pick").mx(-8.0).gap(2.0).children(MESSENGER_KINDS.map(one));
    Dialog::new("bots-app", t().automata.connections.add).on_close(quit).child(body).build(look.theme, cx.window_size())
}

/// Whether its chat can be linked: all there is to send, and to whom, is known.
fn ready(bot: &Messenger) -> bool {
    if bot.kind == MessengerKind::Telegram { address(bot).is_some() } else { bot.chat.is_some() && bot.link_code.is_some() }
}

/// What a phone opens to link itself: Telegram, on the bot, with its code.
fn address(bot: &Messenger) -> Option<String> {
    let (username, code) = (bot.username.as_ref()?, bot.link_code.as_ref()?);
    Some(format!("https://t.me/{username}?start={}", code.0))
}

/// A page opened in the user's browser. Refused by the system: what it says is also written in the window.
fn page(key: &str, said: &str, url: String) -> Button {
    Button::new(key, said).icon(icons::external_link()).on_press(move |_: &mut Snowkite, tx: &mut Tx| {
        let _ = tx.open_url(&url);
    })
}

/// Its keys, then its chat, then done: the window follows what the server says.
fn linking(app: &Snowkite, look: Look, cx: &Cx<Snowkite>) -> El {
    let words = &t().automata.connections;
    let open = &app.links.open.bots.linking;
    let bot = linked(app);
    let kind = &open.kind;
    let (brand, service) = (messenger_name(kind), service(kind));
    let dialog = Dialog::new("bot-linking", &(words.link)(brand)).on_close(quit);
    let step = step(app);
    if let (Step::Done, Some(bot)) = (step, bot) {
        let id = bot.id.clone();
        let test = Button::new("bot-test", words.test).icon(icons::message()).tone(Tone::Quiet).on_press(move |app: &mut Snowkite, tx: &mut Tx| test(app, &id, tx));
        let finish = Button::new("bot-finish", t().settings.devices.finish).tone(Tone::Primary).on_press(quit).build(look.theme);
        let actions = [row().grow(1.0).child(test.build(look.theme)), finish];
        return dialog.child(done(&(words.done_title)(brand), words.linked_text, look)).actions(actions).build(look.theme, cx.window_size());
    }

    let first = vec![look.small(service.create_text).mt(-6.0), page("bot-father", service.open, made_at(kind)).build(look.theme)];
    let field = Field::new("bot-token", service.token, &open.token).secret().placeholder(service.token_placeholder).disabled(open.checking).tall();
    let field = field.on_edit(|app: &mut Snowkite| &mut app.links.open.bots.linking.token).on_submit(submit);
    let mut second = vec![field.on_change(|app: &mut Snowkite, _: &mut Tx| app.links.open.bots.linking.wrong = None).build(look.theme)];
    if *kind == MessengerKind::Slack {
        let field = Field::new("bot-app-token", words.app_token, &open.app_token).secret().placeholder(words.app_token_placeholder).disabled(open.checking).tall();
        let field = field.on_edit(|app: &mut Snowkite| &mut app.links.open.bots.linking.app_token).on_submit(submit);
        second.push(field.on_change(|app: &mut Snowkite, _: &mut Tx| app.links.open.bots.linking.wrong = None).build(look.theme));
    }
    let refused = bot.is_some_and(|bot| bot.problem == Some(MessengerProblem::Token)) && open.token.text.is_empty();
    if open.checking {
        second.push(waits(&(words.checking)(brand), look));
    } else if let Some(problem) = open.wrong.or(refused.then_some(service.wrong_token)) {
        second.push(look.warning("bot-wrong", problem, true));
    } else {
        second.push(look.small(service.token_hint));
    }
    let third = bot.map(|bot| if bot.kind == MessengerKind::Telegram { phone(app, bot, look) } else { private_chat(app, bot, look) }).unwrap_or_default();

    let asks = step == Step::Token;
    // how a bot is made stays readable until its token is here
    let under_way = if asks { 1..=2 } else { 3..=3 };
    let body = steps(under_way, [(service.create, first), (service.paste, second), (service.link_chat, third)], look);
    let missing = js::trim(&open.token.text).is_empty() || (*kind == MessengerKind::Slack && js::trim(&open.app_token.text).is_empty());
    let next = Button::new("bot-next", words.next).tone(Tone::Primary).disabled(missing || open.checking).on_press(submit);
    dialog.child(body).actions(asks.then(|| next.build(look.theme))).build(look.theme, cx.window_size())
}

/// The code to send the bot in private, and where its chat opens.
fn private_chat(app: &Snowkite, bot: &Messenger, look: Look) -> Vec<El> {
    let words = &t().automata.connections;
    let mut inside = vec![];
    if let Some(problem) = &bot.problem {
        inside.push(look.warning("bot-problem", &problem_words(&bot.kind, problem), true));
    }
    let (Some(chat), Some(code)) = (&bot.chat, &bot.link_code) else {
        if bot.problem.is_none() {
            inside.push(waits(&(words.checking)(messenger_name(&bot.kind)), look));
        }
        return inside;
    };
    inside.push(look.small(if bot.kind == MessengerKind::Discord { words.discord_chat } else { words.slack_chat }));
    let install = bot.install.as_ref().map(|install| page("bot-install", words.add_to_server, install.clone()).icon(icons::plus()).small().build(look.theme));
    let open = page("bot-here", words.open_chat, chat.clone()).small().build(look.theme);
    inside.push(row().w_full().flex_wrap().gap(8.0).children(install).child(open));
    inside.push(copyable(app, "bot-copy", &code.0, false));
    inside.push(waits(words.waiting_code, look));
    inside
}

/// The code a phone scans, or the same sent by hand.
fn phone(app: &Snowkite, bot: &Messenger, look: Look) -> Vec<El> {
    let words = &t().automata.connections;
    let by_hand = app.links.open.bots.linking.by_hand;
    let mut inside = vec![];
    if let Some(problem) = &bot.problem {
        inside.push(look.warning("bot-problem", &problem_words(&bot.kind, problem), true));
    }
    let Some(address) = address(bot) else {
        if bot.problem.is_none() {
            inside.push(waits(&(words.checking)(messenger_name(&bot.kind)), look));
        }
        return inside;
    };
    let show = (!by_hand).then(|| {
        let show = |app: &mut Snowkite, tx: &mut Tx| {
            app.links.open.bots.linking.by_hand = true;
            tx.focus_when_shown("bot-copy", false);
        };
        Button::new("bot-by-hand", words.by_hand).small().tone(Tone::Quiet).on_press(show).build(look.theme).ml(-8.0)
    });
    let said = col().grow(1.0).min_w(0.0).gap(10.0).items_start().child(look.small(words.scan));
    let said = said.child(page("bot-here", words.open_here, address.clone()).small().build(look.theme)).children(show);
    let scan = if look.narrow { col().items_start() } else { row().items_center() };
    inside.push(scan.w_full().gap(20.0).children(qr_code(&address, words.qr_label, CODE, look.theme)).child(said));
    if let Some(code) = bot.link_code.as_ref().filter(|_| by_hand) {
        inside.push(look.small(&(words.by_hand_text)(bot.username.as_deref())));
        inside.push(copyable(app, "bot-copy", &format!("/start {}", code.0), false));
    }
    inside.push(waits(words.waiting_phone, look));
    inside
}

/// Its settings, each saved as it is changed.
fn settings(app: &Snowkite, look: Look, cx: &Cx<Snowkite>) -> Option<El> {
    let words = &t().automata.connections;
    let bot = set_up(app)?;
    let open = &app.links.open.bots;
    let mut layer = vec![];
    let sized = |field: El| row().w(FIELD).child(field);
    let name = name_field("bot-name", words.name, &open.name, |app: &mut Snowkite| &mut app.links.open.bots.name).on_blur(save_name).on_submit(save_name);
    let all = switch("bot-all", words.all_sessions, bot.all_sessions).on_change(|app: &mut Snowkite, on, tx| {
        save(app, tx, |input| input.all_sessions = on);
    });
    let relayed = switch("bot-relayed", words.mark_relayed, bot.mark_relayed).on_change(|app: &mut Snowkite, on, tx| {
        save(app, tx, |input| input.mark_relayed = Some(on));
    });
    let model = if bot.model.is_empty() { MODEL } else { &bot.model };
    let model = select("bot-model", words.model, MODELS.iter().map(|(id, name)| Opt::new(*id, *name)).collect(), Some(model), open.model_open)
        .list_width(FIELD)
        .on_open(|app: &mut Snowkite, open, _| app.links.open.bots.model_open = open)
        .on_choose(|app: &mut Snowkite, model, tx| {
            save(app, tx, |input| input.model = model.to_owned());
        });
    let rows = look.rows([
        Row::new("bot-name", words.name).beside().control(sized(name.build(look.theme))),
        Row::new("bot-all", words.all_sessions).hint(words.all_sessions_hint, look.theme).beside().control(all.build(look.theme)),
        Row::new("bot-relayed", words.mark_relayed).hint(words.mark_relayed_hint, look.theme).beside().control(relayed.build(look.theme)),
        Row::new("bot-model", words.model).hint(words.model_hint, look.theme).beside().control(sized(model.build(look.theme, &mut layer))),
    ]);
    // closed on a name still being typed: it is saved as when it is left
    let leave = |app: &mut Snowkite, tx: &mut Tx| {
        save_name(app, tx);
        close(app);
    };
    let dialog = Dialog::new("bot-setting", &bot.name).child(col().w_full().mt(-12.0).children(rows)).on_close(leave).build(look.theme, cx.window_size());
    Some(over(dialog, layer).absolute(0.0, 0.0).w_full().h_full())
}
