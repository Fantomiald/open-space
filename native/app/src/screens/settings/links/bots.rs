//! What Atrium is reached through (`src/command/ConnectionsPage.tsx`): the user's Telegram bots, the forges it may read
//! pull requests from, and the access other programs get.
//!
//! A bot's token is typed here and sent; the server never says it back.

use std::collections::HashMap;

use atrium_core::protocol::{ClientMessage, Forge, ForgeStatus, Messenger, MessengerInput, MessengerProblem, Secret};
use atrium_core::rules::js;
use atrium_core::state::teams::triggers::{claude_mcp_command, external_mcp_config};
use atrium_core::words::t;
use rune::{Cx, El, TextEdit, TextStyle, Tx, col, el, row, text};

use super::look::{BODY, Look, copyable, name_field, slot};
use super::send;
use crate::icons::marks::{ChatApp, chat_app};
use crate::kit::{Button, Field, Opt, Tone, icon_button, over, select, switch};
use crate::screens::settings::main;
use crate::screens::settings::main::look::{CONTROL, Row, heavier};
use crate::theme::sizes;
use crate::{Atrium, icons};

const FORGES: [Forge; 2] = [Forge::Github, Forge::Gitea];
const MODELS: [(&str, &str); 3] = [("haiku", "Haiku"), ("sonnet", "Sonnet"), ("opus", "Opus")];
/// `MESSENGER_MODEL`, shared/messengers.ts.
const MODEL: &str = "haiku";
const FATHER: &str = "https://t.me/BotFather";

/// What is typed and open in the card of a bot.
#[derive(Default)]
struct Card {
    name: TextEdit,
    token: TextEdit,
    wrong: bool,
    confirming: bool,
    by_hand: bool,
    model_open: bool,
}

#[derive(Default)]
pub struct Open {
    adding: bool,
    /// none: open for the first bot, folded after
    guide: Option<bool>,
    token: TextEdit,
    name: TextEdit,
    problem: Option<&'static str>,
    cards: HashMap<String, Card>,
}

#[cfg(test)]
impl Open {
    pub fn typed(&self) -> &str {
        &self.token.text
    }
}

fn bots(app: &Atrium) -> &[Messenger] {
    &app.state.teams.automations().messengers
}

fn card<'a>(app: &'a mut Atrium, id: &str) -> &'a mut Card {
    let name = bots(app).iter().find(|bot| bot.id == id).map(|bot| bot.name.clone()).unwrap_or_default();
    app.links.open.bots.cards.entry(id.to_owned()).or_insert_with(|| {
        let mut card = Card::default();
        card.name.replace_text(name);
        card
    })
}

/// `TELEGRAM_TOKEN`, shared/messengers.ts: the bot's number, a colon, its secret.
fn is_token(token: &str) -> bool {
    let known = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    token.split_once(':').is_some_and(|(number, secret)| {
        (5..=16).contains(&number.len()) && number.bytes().all(|byte| byte.is_ascii_digit()) && (30..=80).contains(&secret.len()) && secret.bytes().all(known)
    })
}

/// The bots changed: the one just added is there, so nothing is left of what was typed for it.
pub fn changed(app: &mut Atrium) {
    let there: Vec<String> = bots(app).iter().map(|bot| bot.id.clone()).collect();
    let open = &mut app.links.open.bots;
    open.cards.retain(|id, _| there.contains(id));
    if !there.is_empty() && !open.adding {
        (open.token, open.name, open.problem, open.guide) = Default::default();
    }
}

fn add(app: &mut Atrium, tx: &mut Tx) {
    let open = &app.links.open.bots;
    let token = js::trim(&open.token.text).to_owned();
    if token.is_empty() {
        return;
    }
    if !is_token(&token) {
        app.links.open.bots.problem = Some(t().automata.connections.errors.token);
        return;
    }
    let name = js::trim(&open.name.text);
    // one without a name is called after its app
    let name = if name.is_empty() { "Telegram" } else { name }.to_owned();
    let messenger = MessengerInput { name, token: Some(Secret(token)), mark_relayed: Some(false), ..Default::default() };
    if !send(app, &ClientMessage::SaveMessenger { id: None, messenger }, tx) {
        app.links.open.bots.problem = Some(t().settings.no_server);
    } else if bots(app).is_empty() {
        app.links.open.bots.adding = false;
    } else {
        app.links.open.bots = Open { cards: std::mem::take(&mut app.links.open.bots.cards), ..Open::default() };
    }
}

/// Changes one thing of a bot, the rest as the server has it.
fn save(app: &mut Atrium, id: &str, tx: &mut Tx, with: impl FnOnce(&mut MessengerInput)) -> bool {
    let Some(bot) = bots(app).iter().find(|bot| bot.id == id) else { return false };
    let mut messenger = MessengerInput { name: bot.name.clone(), token: None, all_sessions: bot.all_sessions, mark_relayed: Some(bot.mark_relayed), model: bot.model.clone() };
    with(&mut messenger);
    send(app, &ClientMessage::SaveMessenger { id: Some(id.to_owned()), messenger }, tx)
}

pub fn panel(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let look = Look::new(app, "links-bots", cx);
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let open = &app.links.open.bots;
    let bots = bots(app);
    let first = bots.is_empty();
    let mut layer = vec![];
    let more = (!first && !open.adding).then(|| {
        let start = |app: &mut Atrium, tx: &mut Tx| {
            app.links.open.bots.adding = true;
            tx.focus_when_shown("bot-token", false);
        };
        Button::new("bots-add", words.add).small().icon(icons::plus()).on_press(start).build(look.theme)
    });
    let title = look.title(if first { "Telegram" } else { words.title }, false, more);
    let mine = col().w_full().role("group").label(words.title).child(title).child(slot(first.then(|| look.note(words.intro))));
    let mine = mine.child(slot((first || open.adding).then(|| look.card([adding(app, first, look)]))));
    let mine = mine.children(bots.iter().map(|bot| look.card([one(app, bot, look, &mut layer)]).key(format!("bot-{}-card", bot.id))));

    let soon = [(ChatApp::Slack, "Slack"), (ChatApp::Discord, "Discord")].map(|(brand, name)| {
        let pill = row().h(30.0).pl(4.0).pr(12.0).gap(8.0).items_center().radius(15.0).border(1.0, c.border);
        pill.child(chat_app(brand, 20.0)).child(text(name).font(sizes::BODY).color(c.text_muted))
    });
    let soon = row().w_full().flex_wrap().gap(8.0).py(12.0).px(look.side()).children(soon);
    let coming = (words.soon)(&["Slack".to_owned(), "Discord".to_owned()]);
    let soon = col().w_full().role("group").label(coming.clone()).child(look.title(&coming, false, None)).child(soon);
    over(col().key("links-bots").w_full().child(mine).child(soon).child(forges(app, look)).child(access(app, look)), layer)
}

/// How to make a bot with @BotFather, and where to paste its token.
fn adding(app: &Atrium, first: bool, look: Look) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let open = &app.links.open.bots;
    let guided = open.guide.unwrap_or(first);
    let step = |number: &str, said: El| {
        let number = text(format!("{number}.")).font(sizes::SMALL.lh(18.0)).color(c.text_secondary);
        row().w_full().pl(2.0).gap(3.0).child(number).child(said.color(c.text_secondary).shrink().min_w(0.0))
    };
    let steps = || {
        let father = look.linked(&format!("{} ", words.steps.create_text), words.open_father, "", FATHER.to_owned());
        col().w_full().gap(8.0).child(step("1", father)).child(step("2", look.small(words.steps.token))).child(step("3", look.small(words.steps.phone)))
    };
    let head = row().gap(12.0).items_center().child(chat_app(ChatApp::Telegram, 20.0));
    let head = head.child(text(words.add).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text));
    let toggle = move |app: &mut Atrium, _: &mut Tx| app.links.open.bots.guide = Some(!guided);
    let guide = look.fold("bot-guide", words.steps.create, guided, toggle, steps);
    let token = Field::new("bot-token", words.token, &open.token)
        .secret()
        .placeholder(words.token_placeholder)
        .on_edit(|app: &mut Atrium| &mut app.links.open.bots.token)
        .on_change(|app: &mut Atrium, _: &mut Tx| app.links.open.bots.problem = None)
        .on_submit(add);
    let name = name_field("bot-name", words.name, &open.name, |app: &mut Atrium| &mut app.links.open.bots.name).placeholder(words.name).on_submit(add);
    let rows = [
        Row::new("bot-token", words.token).hint(words.token_hint, look.theme).wide().control(token.build(look.theme)),
        Row::new("bot-name", words.name).control(sized(look, name.build(look.theme))),
    ];
    let quit = |app: &mut Atrium, _: &mut Tx| {
        app.links.open.bots = Open { cards: std::mem::take(&mut app.links.open.bots.cards), ..Open::default() };
    };
    let cancel = (!first).then(|| Button::new("bot-cancel", t().common.accounts.cancel).on_press(quit).build(look.theme));
    let go = Button::new("bot-save", words.next).tone(Tone::Primary).disabled(js::trim(&open.token.text).is_empty()).on_press(add).build(look.theme);
    let problem = open.problem.map(|said| row().w_full().px(16.0).pb(12.0).child(look.error("bot-problem", said)));
    col()
        .key("bot-adding")
        .w_full()
        .role("group")
        .label(words.add)
        .child(col().w_full().px(16.0).pt(16.0).pb(12.0).gap(8.0).items_start().child(head).child(guide))
        .children(look.rows(rows))
        .children(problem)
        .child(row().w_full().px(16.0).py(12.0).gap(8.0).justify_end().children(cancel).child(go))
}

/// A field of a row: as wide as the page's, or as the phone.
fn sized(look: Look, field: El) -> El {
    let body = row().child(field);
    if look.phone { body.w_full() } else { body.w(CONTROL) }
}

/// What is left to do with a bot, or that it works, in its box.
fn step(look: Look, edge: rune::Color) -> El {
    let c = &look.theme.colors;
    col().w_full().px(16.0).py(12.0).gap(8.0).items_start().radius(sizes::RADIUS_MD).border(1.0, edge).fill(c.canvas)
}

fn one(app: &Atrium, bot: &Messenger, look: Look, layer: &mut Vec<El>) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let own = app.links.open.bots.cards.get(&bot.id);
    let key = |end: &str| format!("bot-{}-{end}", bot.id);
    let (state, ink, ground) = match (&bot.problem, bot.linked) {
        (Some(_), _) => (words.problem, c.error, c.canvas),
        (None, true) => (words.linked, c.working, c.working_soft),
        (None, false) => (words.waiting, c.permission, c.permission_soft),
    };
    let pill = row().key(key("state")).px(8.0).py(2.0).radius(12.0).fill(ground).child(text(state).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(18.0)).color(ink));
    let ask = {
        let id = bot.id.clone();
        move |app: &mut Atrium, tx: &mut Tx| {
            card(app, &id).confirming = true;
            tx.focus_when_shown(format!("bot-{id}-no"), false);
        }
    };
    let bin = icon_button(key("remove"), words.confirm_remove, icons::remove()).tone(Tone::Danger).on_press(ask).build(look.theme).fill(rune::Color::TRANSPARENT);
    let name = text(bot.name.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * sizes::LEADING)).color(c.text).truncate();
    let at = bot.username.as_ref().map(|username| text(format!("@{username}")).font(sizes::SMALL.lh(18.0)).color(c.text_muted).truncate());
    let head = row().w_full().px(look.side()).pt(16.0).pb(8.0).gap(12.0).items_center().child(chat_app(ChatApp::Telegram, 20.0));
    let head = head.child(col().grow(1.0).min_w(0.0).child(name).children(at)).child(pill).child(bin);

    let linked = |id: &str, said: &str, message: fn(String) -> ClientMessage| {
        let of = bot.id.clone();
        Button::new(key(id), said).small().on_press(move |app: &mut Atrium, tx: &mut Tx| {
            send(app, &message(of.clone()), tx);
        })
    };
    let relink = || linked("relink", words.relink, |id| ClientMessage::RelinkMessenger { id }).build(look.theme);
    let boxed = |inside: El| row().w_full().px(16.0).pb(12.0).child(inside);
    let left = match &bot.problem {
        Some(MessengerProblem::Token) => Some(boxed(replacing(bot, own, look))),
        Some(MessengerProblem::Chat) => {
            let said = text(words.problems.chat).font(BODY).color(c.text_muted).wrap().role("alert");
            Some(boxed(step(look, c.error).child(said).child(row().w_full().justify_end().child(relink()))))
        }
        Some(problem) => {
            let said = words.problems.get(problem.as_str()).unwrap_or(words.problem);
            Some(boxed(look.error(&key("problem"), said)))
        }
        None if bot.linked => {
            let test = linked("test", words.test, |id| ClientMessage::TestMessenger { id }).icon(icons::message()).build(look.theme);
            let said = text(words.linked_text).font(BODY).color(c.text_muted).wrap();
            let buttons = row().gap(8.0).child(relink()).child(test);
            let line = if look.phone { col().items_start() } else { row().items_center() };
            let said = if look.phone { said.w_full() } else { said.grow(1.0).min_w(0.0) };
            Some(line.w_full().pl(32.0 + look.side()).pr(look.side()).pb(12.0).gap(8.0).child(said).child(buttons))
        }
        None => bot.link_code.as_ref().map(|code| boxed(linking(app, bot, code, own, look))),
    };
    let body = col().key(format!("bot-{}", bot.id)).w_full().role("group").label(bot.name.clone()).child(head).children(left).children(look.rows(rows(bot, own, look, layer)));
    body.children(own.filter(|own| own.confirming).map(|_| confirming(bot, look)))
}

/// Its settings.
fn rows(bot: &Messenger, own: Option<&Card>, look: Look, layer: &mut Vec<El>) -> [Row; 4] {
    let words = &t().automata.connections;
    let id = || bot.id.clone();
    let row_id = |end: &str| format!("bot-{}-{end}", bot.id);
    let mut fresh = TextEdit::default();
    fresh.replace_text(bot.name.clone());
    let (edited, saved, sent) = (id(), id(), id());
    let keep = move |app: &mut Atrium, id: &str, tx: &mut Tx| {
        let name = js::trim(&card(app, id).name.text).to_owned();
        if !name.is_empty() && bots(app).iter().any(|bot| bot.id == id && bot.name != name) {
            save(app, id, tx, |input| input.name = name);
        }
    };
    let name = name_field(&row_id("name"), words.name, own.map_or(&fresh, |own| &own.name), move |app: &mut Atrium| &mut card(app, &edited).name)
        .on_blur(move |app: &mut Atrium, tx: &mut Tx| keep(app, &saved, tx))
        .on_submit(move |app: &mut Atrium, tx: &mut Tx| keep(app, &sent, tx));
    let (all, relayed, chosen, opened) = (id(), id(), id(), id());
    let all = switch(row_id("all"), words.all_sessions, bot.all_sessions).on_change(move |app: &mut Atrium, on, tx| {
        save(app, &all, tx, |input| input.all_sessions = on);
    });
    let relayed = switch(row_id("relayed"), words.mark_relayed, bot.mark_relayed).on_change(move |app: &mut Atrium, on, tx| {
        save(app, &relayed, tx, |input| input.mark_relayed = Some(on));
    });
    let model = if bot.model.is_empty() { MODEL } else { &bot.model };
    let model = select(&row_id("model"), words.model, MODELS.iter().map(|(id, name)| Opt::new(*id, *name)).collect(), Some(model), own.is_some_and(|own| own.model_open))
        .on_open(move |app: &mut Atrium, open, _| card(app, &opened).model_open = open)
        .on_choose(move |app: &mut Atrium, model, tx| {
            save(app, &chosen, tx, |input| input.model = model.to_owned());
        });
    [
        Row::new(&row_id("name"), words.name).control(sized(look, name.build(look.theme))),
        Row::new(&row_id("all"), words.all_sessions).hint(words.all_sessions_hint, look.theme).beside().control(all.build(look.theme)),
        Row::new(&row_id("relayed"), words.mark_relayed).hint(words.mark_relayed_hint, look.theme).beside().control(relayed.build(look.theme)),
        Row::new(&row_id("model"), words.model).hint(words.model_hint, look.theme).control(sized(look, model.build(look.theme, layer))),
    ]
}

fn confirming(bot: &Messenger, look: Look) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let (kept, removed) = (bot.id.clone(), bot.id.clone());
    let no = Button::new(format!("bot-{kept}-no"), t().common.accounts.cancel).on_press(move |app: &mut Atrium, _: &mut Tx| card(app, &kept).confirming = false);
    let yes = Button::new(format!("bot-{removed}-yes"), words.confirm_remove).icon(icons::remove()).tone(Tone::Danger);
    let yes = yes.on_press(move |app: &mut Atrium, tx: &mut Tx| {
        send(app, &ClientMessage::DeleteMessenger { id: removed.clone() }, tx);
    });
    let title = (words.confirm_title)(&bot.name);
    let asked = step(look, c.error).gap(4.0).role("alertdialog").label(title.clone()).child(text(title).font(heavier(BODY, sizes::SEMIBOLD)).color(c.text).wrap());
    let asked = asked.child(text(words.confirm).font(BODY).color(c.text_muted).wrap());
    let asked = asked.child(row().w_full().pt(8.0).gap(8.0).justify_end().child(no.build(look.theme)).child(yes.build(look.theme)));
    row().w_full().px(16.0).pt(8.0).pb(12.0).child(asked)
}

/// The last step: one tap on Telegram's link to the bot sends it the code; the code by hand otherwise.
fn linking(app: &Atrium, bot: &Messenger, code: &str, own: Option<&Card>, look: Look) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let open = bot.username.as_ref().map(|username| {
        let url = format!("https://t.me/{username}?start={code}");
        let go = move |_: &mut Atrium, tx: &mut Tx| {
            // refused by the system: the code by hand is just below
            let _ = tx.open_url(&url);
        };
        Button::new(format!("bot-{}-open", bot.id), format!("{} @{username}", words.open_here)).icon(icons::external_link()).tone(Tone::Primary).on_press(go).build(look.theme)
    });
    let shown = own.is_some_and(|own| own.by_hand);
    let id = bot.id.clone();
    let toggle = move |app: &mut Atrium, _: &mut Tx| card(app, &id).by_hand = !shown;
    let by_hand = || {
        let said = look.small(&(words.by_hand_text)(bot.username.as_deref()));
        col().w_full().gap(8.0).child(said).child(copyable(app, &format!("bot-{}-copy", bot.id), &format!("/start {code}"), false))
    };
    step(look, c.permission)
        .child(text(words.link_phone).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).wrap())
        .child(text(words.waiting_phone).font(BODY).color(c.text_muted).wrap())
        .children(open)
        .child(look.fold(&format!("bot-{}-hand", bot.id), words.by_hand, shown, toggle, by_hand))
}

/// Telegram refuses the token: a new one, pasted in place.
fn replacing(bot: &Messenger, own: Option<&Card>, look: Look) -> El {
    let words = &t().automata.connections;
    let c = &look.theme.colors;
    let empty = TextEdit::default();
    let token = own.map_or(&empty, |own| &own.token);
    let wrong = own.is_some_and(|own| own.wrong);
    let (edited, typed, sent) = (bot.id.clone(), bot.id.clone(), bot.id.clone());
    let replace = move |app: &mut Atrium, tx: &mut Tx| {
        let token = js::trim(&card(app, &sent).token.text).to_owned();
        if token.is_empty() {
            return;
        }
        if !is_token(&token) {
            card(app, &sent).wrong = true;
        } else if save(app, &sent, tx, |input| input.token = Some(Secret(token))) {
            card(app, &sent).token = TextEdit::default();
        }
    };
    let field = Field::new(format!("bot-{}-token", bot.id), words.replace_token, token)
        .secret()
        .placeholder(words.token_placeholder)
        .on_edit(move |app: &mut Atrium| &mut card(app, &edited).token)
        .on_change(move |app: &mut Atrium, _: &mut Tx| card(app, &typed).wrong = false)
        .on_submit(replace.clone());
    let go = Button::new(format!("bot-{}-replace", bot.id), words.replace_token).tone(Tone::Primary).disabled(js::trim(&token.text).is_empty()).on_press(replace);
    let line = row().w_full().gap(8.0).child(row().grow(1.0).min_w(0.0).child(field.build(look.theme))).child(go.build(look.theme));
    let said = text(words.problems.token).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).wrap().role("alert");
    let body = step(look, c.error).child(said).child(line);
    body.children(wrong.then(|| look.error(&format!("bot-{}-wrong", bot.id), words.errors.token)))
}

/// The forges Atrium may call the command line of, to read and watch pull requests.
fn forges(app: &Atrium, look: Look) -> El {
    let words = &t().automata.forges;
    let on = main::draft(app).and_then(|all| all.forges.clone()).unwrap_or_default();
    let ask = |app: &mut Atrium, tx: &mut Tx| {
        send(app, &ClientMessage::Forges, tx);
    };
    let refresh = Button::new("forges-refresh", words.refresh).small().icon(icons::refresh()).on_press(ask).build(look.theme);
    let rows = FORGES.iter().map(|forge| {
        let id = forge.as_str();
        let name = words.names.get(id).unwrap_or(id);
        let enabled = on.get(id) == Some(&true);
        let set = move |app: &mut Atrium, to: bool, tx: &mut Tx| {
            main::change(app, tx, |all| {
                all.forges.get_or_insert_default().insert(id.to_owned(), to);
            });
        };
        let status = app.links.forges.as_ref().and_then(|all| all.iter().find(|status| status.forge == *forge));
        let row = Row::new(&format!("forge-{id}"), name).beside().control(switch(format!("forge-{id}"), (words.toggle)(name), enabled).on_change(set).build(look.theme));
        lines(id, enabled, status).iter().fold(row, |row, line| row.hint(line, look.theme))
    });
    let body = col().w_full().role("group").label(words.title).child(look.title(words.title, false, Some(refresh))).child(look.note(words.intro));
    body.child(look.card(look.rows(rows)))
}

/// Under a forge: its command and version, then, once on, who it is signed in as or what is left to do.
fn lines(id: &str, on: bool, status: Option<&ForgeStatus>) -> Vec<String> {
    let words = &t().automata.forges;
    let said = |words: Option<&'static str>| words.unwrap_or_default().to_owned();
    let Some(status) = status else { return vec![words.checking.to_owned()] };
    let Some(version) = &status.version else { return vec![words.not_installed.to_owned(), said(words.install.get(id))] };
    let mut lines = vec![(words.installed)(&status.cli, version)];
    match &status.error {
        _ if !on => {}
        Some(error) => lines.push((words.error)(error)),
        None if status.accounts.is_empty() => lines.push(said(words.not_signed_in.get(id))),
        None => lines.extend(status.accounts.iter().map(|account| (words.account)(&account.user, &account.host))),
    }
    lines
}

/// Whether other programs reach Atrium's MCP server, at which address, and how to add it to them.
fn access(app: &Atrium, look: Look) -> El {
    let words = &t().automata.access;
    let title = t().automata.tabs.access;
    let url = app.state.teams.automations().external_mcp.as_ref();
    let set = |app: &mut Atrium, enabled: bool, tx: &mut Tx| {
        send(app, &ClientMessage::ExternalMcp { enabled }, tx);
    };
    let renew = url.map(|_| {
        let button = Button::new("access-renew", words.regenerate).small().icon(icons::key()).help(words.regenerate_hint);
        button.on_press(move |app: &mut Atrium, tx: &mut Tx| set(app, true, tx)).build(look.theme)
    });
    let enabled = switch("access-enabled", words.enable, url.is_some()).on_change(set).build(look.theme);
    let mut rows =
        vec![Row::new("access-enabled", if url.is_some() { t().automata.triggers.fields.enabled } else { words.title }).hint(words.secret, look.theme).beside().control(enabled)];
    if let Some(url) = url {
        let config = external_mcp_config(url);
        let values = [("url", words.url, url.to_string(), false), ("config", "JSON", config, true), ("command", "Claude Code", claude_mcp_command(url), false)];
        rows.extend(values.map(|(id, title, value, block)| Row::new(&format!("access-{id}"), title).wide().control(copyable(app, &format!("access-{id}-copy"), &value, block))));
    }
    let body = col().w_full().role("group").label(title).child(look.title(title, false, renew)).child(look.note(words.intro));
    body.child(look.card(look.rows(rows))).child(el().h(8.0))
}
