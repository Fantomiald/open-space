//! The panel of a tool (`src/command/ToolPanel.tsx`): what it is, its sign-in, who has it, what to ask with it.

use rune::{Cursor, El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{AccountInfo, ClientMessage, LoginStep, Preferences, ToolKind, ToolProblem, ToolServer, ToolStatus};
use snowkite_core::rules::js;
use snowkite_core::rules::tools::{CatalogTool, agent_runner, hidden_on, hide_server};
use snowkite_core::state::desk::NewSessionDraft;
use snowkite_core::state::tools::{GithubProblem, ShownTool, in_language, is_github};

use super::connections::{again, connections, copies, note, trouble};
use super::read::{Page, Runner, account_badge, account_name, preferences};
use super::view::{among, stated, tool_state, waiting};
use super::{close_panel, install, keep, logo, sign_in, tell, turn_github, words};
use crate::desktop::files::open_link;
use crate::icons::tools::Tile;
use crate::kit::shown::copyable;
use crate::kit::{Button, Tone, frames, icon_button, ring, switch};
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const GITHUB_CLI: &str = "https://cli.github.com";
const GITHUB_INSTALL: &str = if cfg!(windows) { "winget install --id GitHub.cli" } else { "brew install gh" };
const GITHUB_SIGN_IN: &str = "gh auth login";

/// A button as wide as the panel.
pub fn full(button: Button, theme: &Theme) -> El {
    button.build(theme).w_full()
}

/// What there is to do first.
pub fn starts(held: impl IntoIterator<Item = El>) -> El {
    col().key("panel-start").w_full().gap(10.0).children(held)
}

pub fn section(key: &str, title: &str, held: impl IntoIterator<Item = El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let title = text(title.to_owned()).font(sizes::STRONG).color(c.text).role("heading");
    col().key(key.to_owned()).w_full().gap(16.0).child(frames::line(theme)).child(col().w_full().gap(10.0).child(title).children(held))
}

/// The panel of the tool that is open; none when there is none, or before its server is heard of.
pub fn panel(page: &Page, layer: &mut Vec<El>) -> Option<El> {
    let opened = page.app.tools_page.opened.as_deref()?;
    let theme = page.theme;
    let Some(shown) = page.shown(opened) else {
        if !page.waits_for(opened) {
            return None;
        }
        let name = opened.strip_prefix("server:").unwrap_or(opened);
        return Some(framed(name, head(among(None), None, None, theme), [row().child(waiting(words().tools.states.installing, theme))]));
    };
    let name = shown.name().to_owned();
    let is_forge = is_github(shown.tool);
    let is_in = shown.server.is_some() || shown.connected.is_some() || (is_forge && page.github.problem != Some(GithubProblem::Off));
    let remove = is_in.then(|| remove(page, is_forge, shown.server_name()));
    let head = head(among(shown.tool), shown.tool.map(|tool| (tool.site, (words().panel.site)(&name))), remove, theme);
    Some(framed(&name, head, body(page, &shown, &name, is_in, layer)))
}

fn framed(name: &str, head: El, body: impl IntoIterator<Item = El>) -> El {
    let body = col().key("tool-panel-body").w_full().grow(1.0).min_h(0.0).px(16.0).py(20.0).gap(16.0).scroll(ScrollSpec::default()).children(body);
    col().key("tool-panel").w_full().h_full().min_h(0.0).role("complementary").label(name.to_owned()).child(head).child(body)
}

fn head(crumb: &str, site: Option<(&'static str, String)>, remove: Option<El>, theme: &Theme) -> El {
    let c = &theme.colors;
    let crumb = text(crumb.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).min_w(0.0);
    let site = site.map(|(address, name)| icon_button("panel-site", name, icons::external_link()).on_press(goes(address)).build(theme).role("link"));
    let close = icon_button("panel-close", words().close, icons::close()).on_press(|app: &mut Snowkite, _: &mut Tx| close_panel(app)).build(theme);
    let line = row().w_full().h(48.0).pl(16.0).pr(10.0).gap(2.0).items_center().fill(c.head);
    col().w_full().shrink_by(0.0).child(line.child(crumb).children(remove).children(site).child(close)).child(frames::line(theme))
}

fn goes(address: &'static str) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    move |_, tx| {
        open_link(address, tx);
    }
}

/// Uninstalls at the second press; looking elsewhere is a no.
fn remove(page: &Page, github: bool, name: &str) -> El {
    let c = &page.theme.colors;
    let said = &words().panel;
    let label = if github { said.github.turn_off } else { said.remove };
    if page.working(name) {
        let mark = icons::sized(icons::starting(), sizes::ICON_SM).color(c.text_muted);
        return el().size(sizes::HEIGHT, sizes::HEIGHT).center().role("status").label(label).child(mark);
    }
    if !page.app.tools_page.sure {
        let ask = |app: &mut Snowkite, _: &mut Tx| app.tools_page.sure = true;
        let body = row().key("panel-remove").size(sizes::HEIGHT, sizes::HEIGHT).center().radius(sizes::RADIUS_MD).hover_fill(c.tint_2).cursor(Cursor::Pointer).hover_group();
        let body = body.help(label).child(icons::sized(icons::remove(), sizes::ICON_SM).color(c.text_secondary).group_color(c.error));
        return headless::Button::new(ring(body, page.theme)).label(label).on_press(ask).build();
    }
    let name = name.to_owned();
    let sure = move |app: &mut Snowkite, tx: &mut Tx| {
        app.tools_page.sure = false;
        if github {
            turn_github(app, false, tx);
        } else {
            tell(app, &ClientMessage::RemoveServer { name: name.clone() }, tx);
        }
    };
    let elsewhere = |app: &mut Snowkite, on: bool, _: &mut Tx| app.tools_page.sure &= on;
    let button = Button::new("panel-remove", if github { said.github.turn_off_sure } else { said.remove_sure }).tone(Tone::Danger).on_press(sure);
    button.build(page.theme).on_focus_change(elsewhere).on_hover_change(elsewhere)
}

fn body(page: &Page, one: &ShownTool, name: &str, is_in: bool, layer: &mut Vec<El>) -> Vec<El> {
    let theme = page.theme;
    let c = &theme.colors;
    let said = &words().panel;
    let is_forge = is_github(one.tool);
    let line = match (&page.github.account, one.tool) {
        (Some(account), _) if is_forge => stated(&(said.github.r#as)(account), Some(c.reply), theme),
        (_, Some(tool)) if !is_in => stated(in_language(&tool.line), None, theme),
        _ => row().child(tool_state(page.summary(one), theme)),
    };
    let title = text(name.to_owned()).font(sizes::HEADING.lh(sizes::TEXT_LG * 1.25)).color(c.text).truncate().w_full().role("heading");
    let (logo, unreadable) = if page.known(one).is_some() { (page.logo(one, Tile::Large), None) } else { logo::own_logo(page, one) };
    let who = row().w_full().gap(12.0).items_center().child(logo).child(col().grow(1.0).min_w(0.0).gap(4.0).child(title).child(line));
    let mut all = vec![col().key("panel-who").w_full().gap(12.0).child(who).children(unreadable)];
    if let Some(tool) = one.tool {
        all.push(text(in_language(&tool.about)).key("panel-about").font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_secondary).wrap().w_full());
    }
    if let Some(tool) = one.tool.filter(|_| !is_in) {
        all.push(offer(page, tool, name));
    }
    if is_forge && is_in {
        all.extend(github(page));
    }
    if let Some(tool) = one.connected {
        all.extend(connections(page, tool, name, layer));
    }
    if let Some(server) = one.server {
        if let Some(tool) = one.tool.filter(|tool| !tool.claude_only) {
            let everyone = Button::new("panel-everyone", said.everyone).tone(Tone::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| install(app, tool, tx));
            all.push(starts([full(everyone, theme), note(None, &(said.claude_has_it)(name), theme)]).key("panel-for-all"));
        }
        all.extend(server_of_claude(page, server, name));
    }
    if let Some(tool) = one.tool {
        all.push(asks(page, one, tool));
    }
    if one.server.is_some() {
        match one.tool {
            None => all.push(note(None, said.claude_only, theme)),
            Some(tool) if tool.claude_only => all.push(note(None, &(said.only_claude)(name), theme)),
            Some(_) => {}
        }
    }
    all
}

/// A tool of the catalogue that is not there yet.
fn offer(page: &Page, tool: &'static CatalogTool, name: &str) -> El {
    let said = &words().panel;
    let is_forge = is_github(Some(tool));
    let adding = page.working(tool.id);
    let label = match (adding, is_forge) {
        (true, _) => words().tools.states.installing,
        (_, true) => said.github.turn_on,
        _ => words().tools.connect,
    };
    let button = Button::new("panel-connect", label).tone(Tone::Primary).busy(adding).disabled(!page.claude && tool.claude_only);
    let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| install(app, tool, tx));
    let safe = if is_forge { said.github.note.to_owned() } else { (said.private)(name) };
    let only = tool.claude_only.then(|| note(None, &if page.claude { (said.only_claude)(name) } else { (said.no_claude)(name) }, page.theme).key("only"));
    starts([full(button, page.theme), note(Some(icons::guard()), &safe, page.theme)].into_iter().chain(only))
}

/// What is left to do before GitHub answers.
fn github(page: &Page) -> Option<El> {
    let c = &page.theme.colors;
    let said = &words().panel.github;
    let missing = match page.github.problem {
        None => return Some(note(Some(icons::guard()), said.note, page.theme)),
        Some(GithubProblem::Missing) => true,
        Some(GithubProblem::SignedOut) => false,
        Some(_) => return None,
    };
    let command = if missing { GITHUB_INSTALL } else { GITHUB_SIGN_IN };
    let step = text(if missing { said.install } else { said.sign_in }).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(c.text_muted).wrap().w_full();
    let other = missing.then(|| {
        let body = row().key("panel-other").gap(4.0).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer);
        let body =
            body.child(text(said.other_install).font(sizes::SMALL).color(c.accent).a11y_hidden()).child(icons::sized(icons::external_link(), sizes::ICON_XS).color(c.accent));
        row().child(headless::Button::new(ring(body, page.theme)).label(said.other_install).on_press(goes(GITHUB_CLI)).build().role("link"))
    });
    let look = |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &ClientMessage::Forges, tx);
    };
    let look = Button::new("panel-retry", words().panel.retry).tone(Tone::Primary).icon(icons::refresh()).on_press(look);
    let command = copyable(command, false, copies("panel-command", command, page), page.theme);
    Some(starts([step, command].into_iter().chain(other).chain([full(look, page.theme)])))
}

fn problem(problem: &ToolProblem) -> &'static str {
    let said = &words().panel.problems;
    // a word this window does not know yet: what it was did not go through
    said.get(problem.as_str()).unwrap_or(said.refused)
}

/// A server Claude Code holds, on each of its accounts.
fn server_of_claude(page: &Page, server: &ToolServer, name: &str) -> Option<El> {
    let theme = page.theme;
    let said = &words().panel;
    let fixed = match server.kind {
        ToolKind::Local => Some(said.local),
        _ => server.keyed.then_some(said.keyed),
    };
    if page.accounts.len() < 2 {
        let account = page.accounts.first().map(|one| one.id.as_str()).unwrap_or_default();
        let signed_out = server.accounts.get(account).is_some_and(|one| one.status == Some(ToolStatus::SignedOut));
        let private = (signed_out && fixed.is_none()).then(|| (said.private)(name));
        let safe = fixed.map(str::to_owned).or(private).map(|safe| note(Some(icons::guard()), &safe, theme));
        let held: Vec<El> = server_sign_in(page, server, account, None).into_iter().chain(safe).collect();
        return (!held.is_empty()).then(|| starts(held));
    }
    let rows = page.accounts.iter().enumerate().map(|(at, account)| account_row(page, server, account, name, at));
    let list = col().key("list").w_full().gap(2.0).role("list").label(said.accounts).children(rows);
    let problems = page.accounts.iter().filter_map(|account| {
        let why = server.accounts.get(&account.id)?.problem.as_ref()?;
        Some(trouble(&format!("{}: {}", account_name(account), problem(why)), theme).key(format!("trouble-{}", account.id)))
    });
    Some(section("panel-accounts", said.accounts, [list].into_iter().chain(problems).chain([note(None, fixed.unwrap_or(said.later), theme)]), theme))
}

fn account_row(page: &Page, server: &ToolServer, account: &AccountInfo, name: &str, at: usize) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let who = account_name(account);
    let hidden = page.preferences.hidden_servers.as_ref();
    let off = hidden_on(hidden, &account.id).contains(&server.name);
    let badge = account_badge(account, 28.0, 14.0, theme);
    let badge = if off { badge.opacity(0.45) } else { badge };
    let shown = text(who.to_owned()).font(sizes::BODY).color(c.text).truncate().w_full();
    let both = col().grow(1.0).min_w(0.0).gap(2.0).child(shown).child(account_state(server, &account.id, off, theme));
    let (id, held) = (account.id.clone(), server.name.clone());
    let sees = switch(format!("account-{at}"), (words().panel.sees)(who, name), !off).on_change(move |app: &mut Snowkite, on, tx| {
        let hidden = hide_server(preferences(app).hidden_servers.as_ref(), &id, &held, !on);
        keep(app, Preferences { hidden_servers: Some(hidden), ..Preferences::default() }, tx);
    });
    let sign = if off { vec![] } else { server_sign_in(page, server, &account.id, Some((at, who))) };
    row().w_full().min_h(44.0).gap(10.0).items_center().role("listitem").child(badge).child(both).children(sign).child(sees.build(theme))
}

fn account_state(server: &ToolServer, account: &str, off: bool, theme: &Theme) -> El {
    let said = &words().tools.states;
    let c = &theme.colors;
    if off {
        return stated(said.off, None, theme);
    }
    if server.kind == ToolKind::Local {
        return stated(said.local, None, theme);
    }
    let Some(on) = server.accounts.get(account) else { return waiting(said.checking, theme) };
    match (&on.busy, &on.status) {
        (Some(LoginStep::Login), _) => waiting(said.busy, theme),
        (Some(_), _) | (_, Some(ToolStatus::Checking)) => waiting(said.checking, theme),
        (_, Some(ToolStatus::Connected)) => stated(said.on, Some(c.reply), theme),
        (_, Some(ToolStatus::SignedOut)) => stated(said.signed_out, Some(c.permission), theme),
        (_, Some(_)) => stated(said.failed, Some(c.error), theme),
        (_, None) => stated(said.local, None, theme),
    }
}

/// What an account can do with a server. `row`: its place and its name in the list of the accounts; without, the panel is
/// about this one alone.
fn server_sign_in(page: &Page, server: &ToolServer, account: &str, row: Option<(usize, &str)>) -> Vec<El> {
    let theme = page.theme;
    let said = &words().panel;
    let Some(on) = server.accounts.get(account).filter(|on| server.kind != ToolKind::Local && on.status != Some(ToolStatus::Checking) && on.busy != Some(LoginStep::Logout)) else {
        return vec![];
    };
    let key = |end: &str| row.map_or_else(|| format!("panel-{end}"), |(at, _)| format!("account-{at}-{end}"));
    let (name, id) = (server.name.clone(), account.to_owned());
    if on.busy == Some(LoginStep::Login) {
        let cancel = Button::new(key("cancel"), said.cancel).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            tell(app, &ClientMessage::ServerLoginCancel { name: name.clone(), account: id.clone() }, tx);
        });
        if row.is_some() {
            return vec![cancel.build(theme)];
        }
        return vec![full(Button::new(key("connect"), said.waiting).tone(Tone::Primary).busy(true), theme), full(cancel.tone(Tone::Quiet), theme)];
    }
    // in the list, it is said under it
    let why = on.problem.as_ref().filter(|_| row.is_none()).map(|why| trouble(problem(why), theme));
    if on.status == Some(ToolStatus::SignedOut) && !server.keyed {
        let act = move |app: &mut Snowkite, tx: &mut Tx| sign_in(app, &name, &id, tx);
        let button = Button::new(key("connect"), words().tools.connect).on_press(act);
        return match row {
            Some((_, who)) => vec![button.build(theme).label((said.sign_in_to)(who))],
            None => [full(button.tone(Tone::Primary), theme)].into_iter().chain(why).collect(),
        };
    }
    if on.status == Some(ToolStatus::Connected) {
        if server.keyed || on.problem == Some(ToolProblem::NoSignIn) {
            return why.into_iter().collect();
        }
        let act = move |app: &mut Snowkite, tx: &mut Tx| {
            tell(app, &ClientMessage::ServerLogout { name: name.clone(), account: id.clone() }, tx);
        };
        return vec![match row {
            Some((_, who)) => icon_button(key("logout"), (said.sign_out_of)(who), icons::logout()).on_press(act).build(theme),
            None => el().child(Button::new(key("logout"), said.sign_out).icon(icons::logout()).on_press(act).build(theme)),
        }];
    }
    let ask = |app: &mut Snowkite, tx: &mut Tx| {
        tell(app, &ClientMessage::Tools { again: true, list: false }, tx);
    };
    vec![match row {
        Some(_) => icon_button(key("retry"), said.retry, icons::refresh()).on_press(ask).build(theme),
        None => full(again("panel-retry"), theme),
    }]
}

/// One that ends on a space waits for more words.
fn shown_ask(ask: &str) -> String {
    if ask.ends_with(js::is_space) { format!("{}…", ask.trim_end_matches(|c: char| c == ':' || js::is_space(c))) } else { ask.to_owned() }
}

/// What to ask with it: each opens a new session once someone has it.
fn asks(page: &Page, one: &ShownTool, tool: &CatalogTool) -> El {
    let theme = page.theme;
    let c = &theme.colors;
    let said = &words().panel;
    let ready = page.live(one);
    let able: Vec<&Runner> = page.runners.iter().filter(|runner| page.serves(one, &runner.id)).collect();
    let chosen = page.preferences.default_account.as_deref().unwrap_or_default();
    let account = page.accounts.iter().find(|account| account.id == chosen).map_or("", |account| &account.id);
    let agent = page.preferences.default_provider.as_deref().filter(|agent| !agent.is_empty() && *agent != "claude");
    let usual = agent.map_or_else(|| account.to_owned(), agent_runner);
    let elsewhere = ready && !able.is_empty() && !able.iter().any(|runner| runner.id == usual);
    let names = able.iter().map(|runner| runner.name.as_str()).collect::<Vec<_>>().join(", ");
    let elsewhere = elsewhere.then(|| note(None, &(said.pick_runner)(&names), theme));
    let title = if ready { said.launch } else { said.asks };
    let asks = if snowkite_core::words::language() == "fr" { tool.asks.fr } else { tool.asks.en };
    let lines = asks.iter().enumerate().map(|(at, &ask)| {
        let shown = shown_ask(ask);
        let words = text(shown.clone()).font(sizes::BODY.lh(sizes::TEXT_SM * 1.4)).color(c.text_secondary).wrap().grow(1.0).min_w(0.0);
        let line = row().w_full().padding(8.0).gap(10.0).items_center().radius(sizes::RADIUS_MD);
        if !ready {
            let dot = el().size(4.0, 4.0).mx(5.0).radius(2.0).shrink_by(0.0).fill(c.text_faint);
            return row().w_full().role("listitem").child(line.child(dot).child(words));
        }
        let icon = |icon: El| icons::sized(icon, sizes::ICON_SM).color(c.text_muted);
        let line = line.key(format!("ask-{at}")).hover_fill(c.tint_2).hover_group().cursor(Cursor::Pointer);
        let line = line.child(icon(icons::play())).child(words.group_color(c.text).a11y_hidden()).child(icon(icons::send()).group_opacity(0.0, 1.0));
        row().w_full().role("listitem").child(headless::Button::new(ring(line, theme)).label(shown).on_press(starts_session(ask)).build())
    });
    let list = row().key("list").mx(-8.0).child(col().w_full().gap(1.0).role("list").label(title).children(lines));
    section("panel-asks", title, elsewhere.into_iter().chain([list]), theme)
}

fn starts_session(ask: &'static str) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
    move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft { command: Some(ask.to_owned()), ..NewSessionDraft::default() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_to_finish_ends_on_three_dots() {
        assert_eq!(shown_ask("Create a ticket: "), "Create a ticket…");
        assert_eq!(shown_ask("What broke?"), "What broke?");
    }
}
