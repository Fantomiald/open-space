//! The pages a session published on claude.ai, and those of links pasted here: `src/command/PagesView.tsx`. A page is
//! live, signed in with one of the user's accounts (`live`), in the web view of `desktop::claude_pages`; Atrium's copy of
//! it (`copy`) shows while it loads, and where there is no web view.

use std::cell::RefCell;
use std::collections::BTreeMap;

use atrium_core::help::links::is_safe_url;
use atrium_core::protocol::AccountInfo;
use atrium_core::state::thread::feed::{PublishedPage, claude_page_links, published_pages};
use atrium_core::words::t;
use rune::{Align, Cursor, Cx, El, Key, Mods, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::Placement;
use serde_json::{Value, json};

use crate::kit::frames::line;
use crate::kit::{Button, Field, icon_button};
use crate::screens::accounts::claude;
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::theme::sizes;
use crate::{Atrium, MAIN, Panel, Place, icons};

mod copy;
mod live;
#[cfg(test)]
mod tests;
mod web;

use copy::Copy;
use live::{Live, PROBE, Seen, Who};
use web::At;

const MAX_LINKS: usize = 12;
const TITLES: &str = "pageTitles";
const ACCOUNTS: &str = "pageAccounts";

/// The window a panel is in, and its session.
type Seat = (String, String);

/// The panel of one session, while it is drawn.
#[derive(Default)]
struct View {
    /// the drawing of its window that had it last
    drawn: u64,
    link: TextEdit,
    pasting: bool,
    wrong: bool,
    live: Option<Live>,
    copy: Option<Copy>,
    /// the page cannot be shown: why
    broken: Option<String>,
}

#[derive(Default)]
pub struct Pages {
    views: RefCell<BTreeMap<Seat, View>>,
    drawn: RefCell<BTreeMap<String, u64>>,
    /// the pages of a session that opened in the browser, and why: coming back to the panel opens nothing again
    broken: RefCell<BTreeMap<(String, String), String>>,
}

impl Pages {
    fn view(&mut self, seat: &Seat) -> Option<&mut View> {
        self.views.get_mut().get_mut(seat)
    }

    fn copy(&mut self, seat: &Seat) -> Option<&mut Copy> {
        self.view(seat)?.copy.as_mut()
    }

    /// As when the panels are closed.
    #[cfg(test)]
    fn close_all(&mut self) {
        for (seat, view) in std::mem::take(self.views.get_mut()) {
            left(self, &seat.1, &view);
        }
    }
}

/// A page leaves the panel of a session: what kept it out of the app is remembered.
fn left(pages: &Pages, id: &str, view: &View) {
    if let (Some(live), Some(why)) = (&view.live, &view.broken) {
        pages.broken.borrow_mut().insert((id.to_owned(), live.url.clone()), why.clone());
    }
}

/// What is remembered under `key`, by the address of a page.
fn remembered<'a>(app: &'a Atrium, key: &str, url: &str) -> Option<&'a str> {
    app.state.desk.kept(key)?.get(url)?.as_str()
}

fn remember(app: &mut Atrium, key: &str, url: &str, value: &str, tx: &mut Tx) {
    if remembered(app, key, url) == Some(value) {
        return;
    }
    let mut all = app.state.desk.kept(key).and_then(Value::as_object).cloned().unwrap_or_default();
    all.insert(url.to_owned(), value.into());
    app.act(tx, |desk| desk.keep(key, Value::Object(all)));
}

fn links_key(id: &str) -> String {
    format!("claudeLinks:{id}")
}

/// The links pasted in the panel of a session.
fn links(app: &Atrium, id: &str) -> Vec<String> {
    let kept = app.state.desk.kept(&links_key(id)).and_then(Value::as_array);
    let urls = kept.into_iter().flatten().filter_map(|link| link["url"].as_str());
    // only an address this screen would have taken
    urls.filter(|url| claude_page_links(url).first() == Some(url)).map(str::to_owned).collect()
}

fn keep_links(app: &mut Atrium, id: &str, links: &[String], tx: &mut Tx) {
    let links = links.iter().map(|url| json!({ "url": url, "title": "", "copy": null })).collect();
    app.act(tx, |desk| desk.keep(&links_key(id), Value::Array(links)));
}

/// The pages the session published, then the links pasted here.
fn listed(app: &Atrium, id: &str) -> (Vec<PublishedPage>, usize) {
    let mut pages = published_pages(app.state.items(id), id);
    let own = pages.len();
    for url in links(app, id) {
        if !pages.iter().any(|page| page.url == url) {
            pages.push(PublishedPage { url, title: String::new(), copy: None });
        }
    }
    (pages, own)
}

/// The one shown: the last one asked for, else the first; and whether it is a pasted link.
fn shown(app: &Atrium, id: &str) -> Option<(PublishedPage, bool)> {
    let (mut pages, own) = listed(app, id);
    let asked = app.state.desk.ui().pages.get(id);
    let at = pages.iter().position(|page| Some(&page.url) == asked).unwrap_or(0);
    (at < pages.len()).then(|| (pages.swap_remove(at), at >= own))
}

/// A page's title: its own, else the one its page showed last, else the end of its address.
fn title_of(app: &Atrium, page: &PublishedPage) -> String {
    if !page.title.is_empty() {
        return page.title.clone();
    }
    match remembered(app, TITLES, &page.url).filter(|title| !title.is_empty()) {
        Some(title) => title.to_owned(),
        None => format!("claude.ai/…/{}", page.url.rsplit('/').next().unwrap_or_default().chars().take(8).collect::<String>()),
    }
}

/// The accounts a page can be opened with: never none.
fn accounts(app: &Atrium, id: &str) -> Vec<Who> {
    let text = |words: &Option<String>| words.clone().unwrap_or_default();
    let who = |account: &AccountInfo| Who {
        id: account.id.clone(),
        name: if account.name.is_empty() { t().common.accounts.main.to_owned() } else { account.name.clone() },
        email: account.pinned_email.clone().filter(|email| !email.is_empty()).unwrap_or_else(|| text(&account.claude.email)),
        org: text(&account.claude.org_id),
    };
    let known = app.state.accounts.accounts();
    if known.is_empty() {
        return vec![Who { id: preferred(app, id).unwrap_or_default(), name: t().common.accounts.main.to_owned(), email: String::new(), org: String::new() }];
    }
    known.iter().map(who).collect()
}

/// The account of the session.
fn preferred(app: &Atrium, id: &str) -> Option<String> {
    app.state.sessions().iter().find(|session| session.id == id)?.account.clone()
}

/// The account that opened the page last, else the session's, else the first.
fn first_account(app: &Atrium, id: &str, url: &str, all: &[Who]) -> String {
    let there = |one: &String| all.iter().any(|who| who.id == *one);
    let last = remembered(app, ACCOUNTS, url).map(str::to_owned);
    last.filter(there).or_else(|| preferred(app, id).filter(there)).unwrap_or_else(|| all[0].id.clone())
}

fn panel_of(id: &str) -> String {
    format!("pages-{id}")
}

/// A link of the conversation of a session, as `Detail.tsx` takes it: a page it published, of which Atrium kept a copy,
/// opens beside the conversation; any other, and any with the shortcut key held, opens in the browser.
pub fn open_link(app: &mut Atrium, id: &str, url: &str, tx: &mut Tx) {
    if !is_safe_url(url) {
        return;
    }
    let page = claude_page_links(url).first().copied().filter(|_| !tx.mods().cmd && !tx.mods().ctrl);
    match page.filter(|page| published_pages(app.state.items(id), id).iter().any(|known| known.url == *page && known.copy.is_some())) {
        Some(page) => app.act(tx, |desk| desk.show_page(id, page)),
        // refused by the system: the link stays where it is
        None => drop(tx.open_url(url)),
    }
}

impl Place for Pages {
    /// Draws nothing: it is called once at the end of each drawing of a window.
    fn overlay(app: &Atrium, cx: &mut Cx<Atrium>) -> Option<El> {
        *app.pages.drawn.borrow_mut().entry(cx.window_key().unwrap_or(MAIN).to_owned()).or_default() += 1;
        None
    }

    fn poll(app: &mut Atrium, now: f64, tx: &mut Tx) -> bool {
        let window = tx.window_key().unwrap_or(MAIN).to_owned();
        let drawn = app.pages.drawn.get_mut().get(&window).copied().unwrap_or(0);
        let mut views = std::mem::take(app.pages.views.get_mut());
        let out = &app.state.desk.ui().out;
        // the second test is for a window that was closed: it is not drawn again
        views.retain(|(at, id), view| {
            let stays = if *at == window { view.drawn + 1 >= drawn } else { at == MAIN || out.contains(at) };
            if !stays {
                left(&app.pages, id, view);
            }
            stays
        });
        let mut changed = false;
        for (seat, view) in views.iter_mut().filter(|(seat, _)| seat.0 == window) {
            changed |= follow(app, seat, view, now, tx);
        }
        app.pages.views.get_mut().append(&mut views);
        changed
    }
}

/// Asks the pages of a panel what they show, and does what they answer.
fn follow(app: &mut Atrium, seat: &Seat, view: &mut View, now: f64, tx: &mut Tx) -> bool {
    let id = &seat.1;
    let Some((page, _)) = shown(app, id) else { return view.copy.take().is_some() };
    let all = accounts(app, id);
    let panel = panel_of(id);
    let mut changed = false;
    if let Some(live) = view.live.as_mut().filter(|live| live.url == page.url && view.broken.is_none()) {
        let before = (live.current.clone(), live.mine(), live.trying(&all).len(), live.title.clone());
        let asked: Vec<Who> = all.iter().filter(|who| who.id == live.current).chain(live.trying(&all)).cloned().collect();
        for who in &asked {
            let store = who.store();
            let at = At { panel: &panel, store: &store, url: &page.url };
            if let Some(said) = live.answer(&who.id, now)
                && live.hear(who, &said)
            {
                web::go_back(app, at, tx);
            }
            if live.due(&who.id, now) {
                let answer = web::ask(app, at, PROBE, tx);
                live.asked(&who.id, now, answer);
            }
        }
        live.settle(&all);
        if live.mine() == Seen::Shown {
            remember(app, ACCOUNTS, &page.url, &live.current, tx);
            if page.title.is_empty() && !live.title.is_empty() {
                remember(app, TITLES, &page.url, &live.title, tx);
            }
        }
        changed = before != (live.current.clone(), live.mine(), live.trying(&all).len(), live.title.clone());
        tx.wake_after(live::PACE);
    }
    let covered = view.broken.is_some() || view.live.as_ref().is_none_or(|live| live.mine() == Seen::Loading);
    match page.copy.as_ref().filter(|_| covered) {
        None => changed |= view.copy.take().is_some(),
        Some(path) => {
            if !view.copy.as_ref().is_some_and(|copy| copy.of(path)) {
                view.copy = Some(Copy::new(app, path));
                changed = true;
            }
            if let Some(copy) = &mut view.copy {
                changed |= copy.poll(app, seat, tx);
            }
        }
    }
    changed
}

fn paste(app: &mut Atrium, seat: &Seat, tx: &mut Tx) {
    let id = &seat.1;
    let Some(view) = app.pages.view(seat) else { return };
    let Some(url) = claude_page_links(view.link.text.trim()).first().map(|url| (*url).to_owned()) else {
        view.wrong = true;
        return;
    };
    if !listed(app, id).0.iter().any(|page| page.url == url) {
        let mut all = links(app, id);
        all.insert(0, url.clone());
        all.truncate(MAX_LINKS);
        keep_links(app, id, &all, tx);
    }
    app.act(tx, |desk| desk.show_page(id, &url));
    leave_field(app, seat, tx);
}

fn leave_field(app: &mut Atrium, seat: &Seat, tx: &mut Tx) {
    if let Some(view) = app.pages.view(seat) {
        (view.pasting, view.wrong, view.link) = (false, false, TextEdit::default());
    }
    tx.focus_when_shown(format!("pages-{}-paste", seat.1), false);
}

/// Shows the page again from the start: in the app first when it had opened in the browser.
fn reload(app: &mut Atrium, seat: &Seat, tx: &mut Tx) {
    let id = &seat.1;
    let Some((page, _)) = shown(app, id) else { return };
    app.pages.broken.get_mut().remove(&(id.clone(), page.url.clone()));
    let panel = panel_of(id);
    for who in accounts(app, id) {
        web::again(app, At { panel: &panel, store: &who.store(), url: &page.url }, tx);
    }
    if let Some(view) = app.pages.view(seat) {
        (view.live, view.copy, view.broken) = (None, None, None);
    }
}

fn sign_out(app: &mut Atrium, seat: &Seat, tx: &mut Tx) {
    let all = accounts(app, &seat.1);
    let Some(live) = app.pages.view(seat).and_then(|view| view.live.as_mut()) else { return };
    let Some(who) = all.iter().find(|who| who.id == live.current) else { return };
    live.forget(&who.id);
    web::sign_out(app, &who.store(), tx);
}

impl Panel for Pages {
    /// The pages of this session.
    fn of(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
        let (theme, words) = (&app.look.theme, &t().session.pages);
        let seat: Seat = (cx.window_key().unwrap_or(MAIN).to_owned(), id.to_owned());
        let page = shown(app, id);
        let all = accounts(app, id);
        let mut views = app.pages.views.borrow_mut();
        let view = views.entry(seat.clone()).or_default();
        view.drawn = app.pages.drawn.borrow().get(&seat.0).copied().unwrap_or(0);
        let body = match &page {
            None => note(app, words.empty).grow(1.0).min_h(0.0).fill(theme.colors.glass_tint),
            Some((page, _)) => {
                if view.live.as_ref().is_none_or(|live| live.url != page.url) {
                    left(&app.pages, id, view);
                    view.live = Some(Live::new(&page.url, &first_account(app, id, &page.url, &all)));
                    view.broken = app.pages.broken.borrow().get(&(id.to_owned(), page.url.clone())).cloned();
                }
                screen(app, &seat, view, page, &all, cx)
            }
        };
        let wrong = view.wrong.then(|| {
            let said = text(words.wrong_link).font(sizes::SMALL).color(theme.colors.error).wrap().role("alert");
            row().w_full().px(12.0).py(4.0).child(said)
        });
        col()
            .key(panel_of(id))
            .role("region")
            .label(words.label)
            .w_full()
            .h_full()
            .grow(1.0)
            .min_h(0.0)
            .child(row().w_full().h(40.0).pl(12.0).pr(8.0).gap(4.0).items_center().children(head(app, &seat, view, page.as_ref(), &all, cx)))
            .child(line(theme))
            .children(wrong)
            .child(body)
    }
}

fn head(app: &Atrium, seat: &Seat, view: &View, page: Option<&(PublishedPage, bool)>, all: &[Who], cx: &mut Cx<Atrium>) -> Vec<El> {
    let (theme, words) = (&app.look.theme, &t().session.pages);
    let id = &seat.1;
    let Some((page, pasted)) = page.filter(|_| !view.pasting) else {
        let mut inside = vec![field(app, seat, view, page.is_some())];
        if let Some((page, _)) = page {
            inside.extend(account_picker(app, seat, view, all, cx));
            inside.push(reload_button(app, seat));
            inside.push(there(app, id, &page.url));
        }
        return inside;
    };
    let title = title_of(app, page);
    let name = text(title.clone()).key("title").font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(theme.colors.text).truncate().min_w(0.0).shrink();
    let several = listed(app, id).0.len() > 1;
    let pages = picker(app, format!("{}: {title}", words.pick), page.url.clone(), vec![name], several).grow(1.0);
    let pages = if several {
        let id = id.clone();
        menu_under(format!("pages-{id}-page"), pages, move |app| page_menu(app, &id))
    } else {
        pages
    };
    let mut inside = vec![pages];
    inside.extend(account_picker(app, seat, view, all, cx));
    let at = seat.clone();
    let add = icon_button(format!("pages-{id}-paste"), words.paste, icons::plus()).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        if let Some(view) = app.pages.view(&at) {
            view.pasting = true;
        }
        tx.focus_when_shown(format!("pages-{}-link", at.1), true);
    });
    inside.push(add.build(theme));
    if *pasted {
        let (at, url) = (seat.clone(), page.url.clone());
        let forget = icon_button(format!("pages-{id}-forget"), words.forget, icons::close()).on_press(move |app: &mut Atrium, tx: &mut Tx| {
            let left: Vec<String> = links(app, &at.1).into_iter().filter(|link| *link != url).collect();
            keep_links(app, &at.1, &left, tx);
        });
        inside.push(forget.build(theme));
    }
    inside.push(reload_button(app, seat));
    inside.push(there(app, id, &page.url));
    inside
}

fn reload_button(app: &Atrium, seat: &Seat) -> El {
    let at = seat.clone();
    let button = icon_button(format!("pages-{}-reload", seat.1), t().session.pages.reload, icons::refresh());
    button.on_press(move |app: &mut Atrium, tx: &mut Tx| reload(app, &at, tx)).build(&app.look.theme)
}

/// The page on claude.ai, in the browser.
fn there(app: &Atrium, id: &str, url: &str) -> El {
    let url = url.to_owned();
    let button = icon_button(format!("pages-{id}-there"), t().session.pages.on_claude, icons::external_link()).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        if let Err(why) = tx.open_url(&url) {
            app.warn(&why.to_string(), tx);
        }
    });
    button.build(&app.look.theme).role("link")
}

fn field(app: &Atrium, seat: &Seat, view: &View, back: bool) -> El {
    let words = &t().session.pages;
    let (kept, typed, sent, left) = (seat.clone(), seat.clone(), seat.clone(), seat.clone());
    let field = Field::new(format!("pages-{}-link", seat.1), words.paste, &view.link)
        .placeholder(words.paste_placeholder)
        .on_edit(move |app: &mut Atrium| &mut app.pages.views.get_mut().entry(kept.clone()).or_default().link)
        .on_change(move |app: &mut Atrium, _: &mut Tx| {
            if let Some(view) = app.pages.view(&typed) {
                view.wrong = false;
            }
        })
        .on_submit(move |app: &mut Atrium, tx| paste(app, &sent, tx))
        .on_key(move |app: &mut Atrium, event, tx| {
            let leaves = back && event.key == Key::Escape && event.mods == Mods::NONE;
            if leaves {
                leave_field(app, &left, tx);
            }
            leaves
        });
    row().grow(1.0).min_w(96.0).child(field.build(&app.look.theme))
}

/// A choice shown as its text with a chevron; alone, its text only.
fn picker(app: &Atrium, name: String, help: String, inside: Vec<El>, several: bool) -> El {
    let c = &app.look.theme.colors;
    let body = row().h(sizes::BADGE).px(8.0).gap(8.0).min_w(0.0).shrink().items_center().radius(sizes::RADIUS_SM).help(help).children(inside);
    if !several {
        return body;
    }
    let body = body.child(row().ml(-4.0).child(icons::sized(icons::chevron_down(), sizes::ICON_SM).color(c.text_muted)));
    body.role("button").label(name).focusable(true).focus_ring(2.0, 0.0, c.accent).hover_fill(c.glass_tint).cursor(Cursor::Pointer)
}

fn page_menu(app: &Atrium, id: &str) -> MenuItems {
    let current = shown(app, id).map(|(page, _)| page.url);
    listed(app, id).0.into_iter().enumerate().fold(MenuItems::new(t().session.pages.pick).max_width(420.0).placement(Placement::BottomStart), |menu, (at, page)| {
        let (id, url) = (id.to_owned(), page.url.clone());
        let pick = move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.show_page(&id, &url));
        menu.item(Item::new(title_of(app, &page)).key(format!("page-{at}")).radio(Some(&page.url) == current.as_ref()).on_select(pick))
    })
}

fn account_picker(app: &Atrium, seat: &Seat, view: &View, all: &[Who], cx: &mut Cx<Atrium>) -> Option<El> {
    let c = &app.look.theme.colors;
    let live = view.live.as_ref().filter(|_| all.len() > 1 && view.broken.is_none())?;
    let who = all.iter().find(|who| who.id == live.current)?;
    let heading = t().session.pages.account;
    // the mark is 24 points across: 18 here
    let badge = el().size(18.0, 18.0).center().child(claude::badge(app, &who.id, cx).scale(0.75));
    let name = text(who.name.clone()).key("account").font(TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM)).color(c.text_muted).truncate().min_w(0.0).shrink();
    let button = picker(app, format!("{heading}: {}", who.name), heading.to_owned(), vec![badge, name], true).max_w(176.0);
    let at = seat.clone();
    Some(menu_under(format!("pages-{}-account", seat.1), button, move |app| account_menu(app, &at)))
}

fn account_menu(app: &Atrium, seat: &Seat) -> MenuItems {
    let views = app.pages.views.borrow();
    let current = views.get(seat).and_then(|view| view.live.as_ref()).map(|live| live.current.clone());
    accounts(app, &seat.1).into_iter().fold(MenuItems::new(t().session.pages.account), |menu, who| {
        let (at, id) = (seat.clone(), who.id.clone());
        let key = format!("page-account-{}", if who.id.is_empty() { "main" } else { &who.id });
        menu.item(Item::new(who.name).key(key).radio(Some(&who.id) == current.as_ref()).on_select(move |app, _| {
            if let Some(live) = app.pages.view(&at).and_then(|view| view.live.as_mut()) {
                live.choose(&id);
            }
        }))
    })
}

/// The page itself, what is said of its accounts, and those that try it out of sight.
fn screen(app: &Atrium, seat: &Seat, view: &mut View, page: &PublishedPage, all: &[Who], cx: &mut Cx<Atrium>) -> El {
    let (theme, words) = (&app.look.theme, &t().session.pages);
    let id = &seat.1;
    let panel = panel_of(id);
    let Some(live) = &view.live else { return el() };
    let Some(who) = all.iter().find(|who| who.id == live.current).or(all.first()) else { return el() };
    let mut layers = vec![];
    let copied = view.copy.as_ref().filter(|copy| !copy.failed);
    let mine = live.mine();
    // one already in the browser is not asked for again: it would open there again
    let known = app.pages.broken.borrow().get(&(id.clone(), page.url.clone())).cloned();
    if view.broken.is_none() || known.is_none() {
        let store = who.store();
        let at = At { panel: &panel, store: &store, url: &page.url };
        match web::page(app, at, cx) {
            Some(shown) => {
                let aside = (mine == Seen::Loading && copied.is_some()) || mine == Seen::OtherAccount;
                layers.push(place(&store, shown, aside));
                for one in live.trying(all) {
                    let store = one.store();
                    let at = At { panel: &panel, store: &store, url: &page.url };
                    // one that failed is not drawn: it would open in the browser, and nobody asked for it
                    if web::problem(app, at, cx).is_none() {
                        layers.extend(web::page(app, at, cx).map(|shown| place(&store, shown, true)));
                    }
                }
            }
            None => view.broken = Some(web::problem(app, at, cx).unwrap_or_default()),
        }
    }
    let mut said = None;
    let mut caption = None;
    if let Some(why) = &view.broken {
        let why = if why.is_empty() { words.no_copy } else { why };
        if copied.is_some() {
            said = Some(notice(app, why, None));
            caption = Some(col().w_full().child(line(theme)).child(text(words.copy_only).font(sizes::SMALL).color(theme.colors.text_muted).wrap().w_full().px(12.0).py(4.0)));
        } else {
            layers = vec![note(app, why)];
        }
    } else if mine == Seen::OtherAccount && (live.chosen || live.all_blocked(all)) {
        let at = seat.clone();
        let button = Button::new(format!("pages-{id}-sign-out"), words.sign_out).small().on_press(move |app: &mut Atrium, tx: &mut Tx| sign_out(app, &at, tx));
        said = Some(notice(app, &(words.other_account)(&who.name, &who.email), Some(button.build(theme))));
    } else if live.all_blocked(all) {
        said = Some(notice(app, &if live.any_denied(all) { words.denied.to_owned() } else { (words.signed_out)(&who.name) }, None));
    }
    if let Some(copy) = copied.filter(|_| view.broken.is_some() || mine == Seen::Loading) {
        layers.insert(0, copy.view(format!("pages-{id}-copy"), &title_of(app, page), seat));
    }
    let stage = el().key("stage").w_full().grow(1.0).min_h(0.0).clip_corners([0.0; 4]).children(layers);
    col().w_full().grow(1.0).min_h(0.0).fill(theme.colors.glass_tint).children(said).child(stage).children(caption)
}

/// The page over the whole screen, or a single point of it: there, working, and seen by nobody.
fn place(store: &str, page: El, aside: bool) -> El {
    let place = col().key(format!("page-{store}")).absolute(0.0, 0.0);
    if aside { place.size(1.0, 1.0).clip_corners([0.0; 4]).inert().a11y_hidden().child(page) } else { place.w_full().h_full().child(page) }
}

/// Said above the page and not over it, where a web view would hide it.
fn notice(app: &Atrium, words: &str, action: Option<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = text(words.to_owned()).font(sizes::SMALL).color(c.text).wrap().w_full().role("status");
    let body = col().w_full().px(12.0).py(8.0).gap(8.0).items_start().radius(sizes::RADIUS_SM).fill(c.tint_2).border(1.0, c.border).child(words).children(action);
    row().key("notice").w_full().padding(8.0).child(theme.raised.iter().fold(body, |body, shadow| body.box_shadow(*shadow)))
}

fn note(app: &Atrium, words: &str) -> El {
    let c = &app.look.theme.colors;
    let words = text(words.to_owned()).font(sizes::BODY).color(c.text_muted).wrap().align(Align::Center).role("status");
    col().key("note").w_full().h_full().items_center().justify_center().child(col().max_w(448.0).padding(16.0).child(words))
}
