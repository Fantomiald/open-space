//! How the ways to connect a mod are drawn: an account of the Tools page, the `gh` command, or the keys it asks for.

use rune::{Align, Cursor, Cx, El, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Mod, ModService, ToolConnection, ToolStatus};
use snowkite_core::rules::mods::{forge_of_tool, tool_of_mod};
use snowkite_core::words::t;

use super::{DIALOG, Pick, add, allow_command, cancel, close, connections, field_key, give, given, key_in, label, name_of, pick, place_of, sign_in, submit};
use crate::desktop::files::open_link;
use crate::icons::tools::{Tile, mod_logo, tool_logo, tool_mark};
use crate::kit::shown::{copy_button, waiting};
use crate::kit::{Button, Dialog, Field, Tone, icon_button, ring};
use crate::screens::tools::{note, problem, stated};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// How wide what is in the place of a page is.
const NARROW: f32 = 340.0;

/// One place where a mod is connected.
struct At<'a> {
    app: &'a Snowkite,
    of: &'a Mod,
    service: &'a ModService,
    place: String,
}

impl At<'_> {
    fn pick(&self) -> Option<&Pick> {
        self.app.mod_connect.picks.get(&self.place).filter(|pick| pick.of == self.of.id)
    }

    fn key(&self, end: &str) -> String {
        format!("{}-{end}", self.place)
    }

    /// What a press does, with the place and the mod.
    fn does(&self, act: impl Fn(&mut Snowkite, &str, &str, &mut Tx) + 'static) -> impl Fn(&mut Snowkite, &mut Tx) + 'static {
        let (place, id) = (self.place.clone(), self.of.id.clone());
        move |app, tx| act(app, &place, &id, tx)
    }

    fn in_dialog(&self) -> bool {
        self.place == DIALOG
    }
}

/// What the mod may do once connected.
fn may(service: &ModService, name: &str) -> String {
    let may = &t().mods.connect.may;
    match service {
        ModService::Jira => (may.jira)(name),
        ModService::Linear => (may.linear)(name),
        ModService::Sentry => (may.sentry)(name),
        ModService::Github => (may.github)(name),
        ModService::Gitlab => (may.gitlab)(name),
        ModService::Other(_) => String::new(),
    }
}

pub(super) fn dialog(app: &Snowkite, of: &Mod, service: &ModService, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let at = At { app, of, service, place: DIALOG.to_owned() };
    let logo = mod_logo(of.catalog.as_ref().map(|origin| origin.id.as_str()), of.icon.as_str(), of.logo.as_deref(), Tile::Normal, theme);
    let said = text(may(service, &of.name)).font(sizes::BODY).color(theme.colors.text_muted).wrap().grow(1.0).min_w(0.0);
    let head = row().w_full().gap(sizes::SPACE_3).items_center().child(logo).child(said);
    let ways = match tool_of_mod(service) {
        Some(tool) => ways_to(&at, tool),
        None => vec![keys(&at, false)],
    };
    let dialog = Dialog::new("mod-connect", &(t().mods.connect.title)(name_of(service))).child(head);
    ways.into_iter().fold(dialog, Dialog::child).on_close(close).build(theme, cx.window_size())
}

/// In the place of the page of a mod not connected yet: its page would have nothing to show.
pub fn choice(app: &Snowkite, of: &Mod, tool: &'static str) -> El {
    let (theme, words) = (&app.look.theme, &t().mods.connect);
    let c = &theme.colors;
    let Some(service) = &of.connection else { return el() };
    let at = At { app, of, service, place: place_of(&of.id) };
    let several = connections(app, tool).len() > 1;
    let name = name_of(service);
    let logo = tool_logo(Some(forge_of_tool(tool).unwrap_or(tool)), false, Tile::Large, theme);
    let title = if several { (words.which)(name) } else { (words.title)(name) };
    let title = text(title).font(sizes::HEADING).color(c.text).wrap().align(Align::Center).role("heading").w_full();
    let said = if several { words.already.to_owned() } else { may(service, &of.name) };
    let said = text(said).font(sizes::BODY.lh(sizes::TEXT_SM * 1.5)).color(c.text_muted).wrap().align(Align::Center).w_full();
    let ways = ways_to(&at, tool);
    let card = col().w_full().max_w(NARROW).gap(sizes::SPACE_2).items_center();
    let card = card.child(el().pb(4.0).child(logo)).child(title).child(el().w_full().pb(sizes::SPACE_2).child(said)).children(ways);
    let ground = col().key(place_of(&of.id)).w_full().grow(1.0).min_h(0.0).px(16.0).py(24.0).items_center().scroll(ScrollSpec::default());
    // in the middle while there is room, whole from its top when there is not
    ground.child(el().grow(1.0)).child(card).child(el().grow(1.0))
}

fn ways_to(at: &At, tool: &'static str) -> Vec<El> {
    forge_of_tool(tool).map_or_else(|| picker(at, tool), |forge| command(at, tool, forge))
}

fn command(at: &At, tool: &'static str, forge: &'static str) -> Vec<El> {
    let (theme, words) = (&at.app.look.theme, &t().mods.connect);
    let through = (words.command)(tool);
    let allow =
        Button::new(at.key("allow"), words.allow).tone(Tone::Primary).on_press(at.does(move |app, place, id, tx| allow_command(app, place, id, (tool, forge), tx))).build(theme);
    if at.in_dialog() {
        let said = note(Some(icons::guard()), &through, theme).shrink();
        return vec![row().w_full().gap(sizes::SPACE_3).items_center().child(said).child(allow.shrink_by(0.0).autofocus())];
    }
    let said = text(through).font(sizes::SMALL.lh(sizes::TEXT_XS * 1.5)).color(theme.colors.text_muted).wrap().align(Align::Center).w_full();
    vec![el().pt(sizes::SPACE_2).pb(6.0).child(allow), said]
}

fn picker(at: &At, tool: &str) -> Vec<El> {
    if at.pick().is_some_and(|pick| pick.keyed) {
        return vec![keys(at, true)];
    }
    let (theme, words, name) = (&at.app.look.theme, &t().mods.connect, name_of(at.service));
    let c = &theme.colors;
    let all = connections(at.app, tool);
    let mut ways = vec![];
    if !all.is_empty() {
        let rows = (0..all.len()).map(|each| account(at, tool, all, each));
        let list = col().key("accounts").role("list").label(words.accounts).children(rows);
        // in the dialog, what the rows hold is in line with the words over them
        ways.push(if at.in_dialog() { row().w_full().child(list.gap(2.0).grow(1.0).min_w(0.0).mx(-sizes::SPACE_2)) } else { list.w_full().gap(8.0) });
    }
    if let Some(tick) = words.tick.get(at.service.as_str()) {
        let said = note(Some(icons::guard()), tick, theme);
        ways.push(if at.in_dialog() { said } else { said.px(12.0).py(10.0).radius(sizes::RADIUS_MD).fill(c.tint_1) });
    }
    let typed = Button::new(at.key("key"), words.with_key).tone(Tone::Quiet).icon(icons::key());
    let typed = typed.on_press(at.does(|app, place, id, tx| key_in(app, place, id, true, tx))).build(theme);
    let wanted = tool.to_owned();
    let more =
        if all.is_empty() { Button::new(at.key("add"), (words.sign_in)(name)).tone(Tone::Primary) } else { Button::new(at.key("add"), (words.another)(name)).icon(icons::plus()) };
    let more = more.disabled(all.iter().any(|each| each.waiting.is_some()));
    let mut more = more.on_press(at.does(move |app, place, id, tx| add(app, place, id, &wanted, tx))).build(theme);
    if all.is_empty() && at.in_dialog() {
        more = more.autofocus();
    }
    let foot = row().key("ways").w_full().gap(sizes::SPACE_2).items_center();
    let foot = if at.in_dialog() { foot.justify_between() } else { foot.flex_wrap().justify_center().pt(sizes::SPACE_2) };
    ways.push(foot.child(typed).child(more));
    ways
}

/// One account of the tool: picked, signed in to, or waited for.
fn account(at: &At, tool: &str, all: &[ToolConnection], which: usize) -> El {
    let (theme, words, states) = (&at.app.look.theme, &t().mods.connect, &t().addons.tools.states);
    let c = &theme.colors;
    let each = &all[which];
    let (busy, used) = (each.waiting.is_some(), at.of.uses.as_ref() == Some(&each.id));
    let signed_out = each.status == ToolStatus::SignedOut;
    let name = label(all, which).unwrap_or_else(|| name_of(at.service).to_owned());
    let key = |what: &str| at.key(&format!("{what}-{}", each.id));
    let on = |act: fn(&mut Snowkite, &str, &str, &str, &mut Tx)| {
        let connection = each.id.clone();
        at.does(move |app, place, id, tx| act(app, place, id, &connection, tx))
    };

    let state = match each.status {
        _ if busy => Some((waiting(states.busy, theme), states.busy)),
        ToolStatus::SignedOut => Some((stated(states.signed_out, Some(c.permission), theme), states.signed_out)),
        ToolStatus::Failed => Some((stated(states.failed, Some(c.error), theme), states.failed)),
        _ => None,
    };
    let (shown, said) = state.unzip();
    let logo = el().size(28.0, 28.0).center().shrink_by(0.0).radius(14.0).border(1.0, c.tint_3).child(tool_mark(tool, sizes::ICON_SM, false, c.text)).a11y_hidden();
    let mut body = row().key(key("account")).grow(1.0).min_w(0.0).min_h(44.0).px(sizes::SPACE_2).gap(10.0).items_center().radius(sizes::RADIUS_MD).child(logo);
    body = body.child(text(name.clone()).font(sizes::BODY).color(c.text).truncate().grow(1.0).min_w(0.0).a11y_hidden());
    body = body.children(shown.map(El::a11y_hidden)).children((used && said.is_none()).then(|| icons::sized(icons::check(), sizes::ICON_SM).color(c.text)));
    body = if busy { body.opacity(0.4) } else { body.cursor(Cursor::Pointer) };
    let mut choose = headless::Button::new(ring(body, theme)).label(name.clone()).pressed(used).disabled(busy).on_press(on(if signed_out { sign_in } else { give }));
    if let Some(said) = said {
        choose = choose.description(said);
    }

    let mut line = row().w_full().gap(4.0).items_center().child(choose.build());
    let end = if busy {
        Some(Button::new(key("cancel"), t().mods.cancel).on_press(on(cancel)))
    } else {
        (!signed_out).then(|| icon_button(key("again"), (words.sign_in_again)(&name), icons::refresh()).on_press(on(sign_in)))
    };
    line = line.children(end.map(|end| el().pr(sizes::SPACE_2).shrink_by(0.0).child(end.build(theme))));

    let under = |what: El| el().w_full().px(sizes::SPACE_2).pb(sizes::SPACE_2).child(what);
    let one = col().key(key("row")).w_full().radius(sizes::RADIUS_MD).role("listitem").child(line);
    let one = one.children(link(at, each, all.len() > 1).map(under)).children(problem(each, name_of(at.service), theme).map(under));
    let one = if used { one.fill(c.tint_2) } else { one.hover_fill(c.tint_1) };
    if at.in_dialog() { one } else { one.border(1.0, c.tint_3) }
}

/// The address of a sign-in, to open by hand: copied, never written.
fn link(at: &At, each: &ToolConnection, elsewhere: bool) -> Option<El> {
    let address = each.waiting.as_ref()?.link.as_ref()?;
    let (theme, words) = (&at.app.look.theme, &t().addons.panel);
    let key = at.key(&format!("link-{}", each.id));
    let copied = at.app.mod_connect.copied.get(&key).cloned().unwrap_or_default();
    let kept = key.clone();
    let copy = copy_button(&key, address, &copied, move |app: &mut Snowkite| app.mod_connect.copied.entry(kept.clone()).or_default());
    let said = note(None, if elsewhere { words.other_browser } else { words.not_opened }, theme).shrink();
    Some(row().w_full().gap(12.0).items_center().child(said).child(copy.build(theme).shrink_by(0.0)))
}

/// The values its mod.json asks for. `back`: there are accounts to go back to.
fn keys(at: &At, back: bool) -> El {
    let (theme, words, of) = (&at.app.look.theme, &t().mods.connect, at.of);
    let c = &theme.colors;
    let empty = TextEdit::default();
    let mut form = col().key("keys").w_full().gap(16.0).role("form").label((words.title)(name_of(at.service)));
    for need in &of.env {
        let name = if need.label.is_empty() { &need.name } else { &need.label };
        let head = text(name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).truncate().shrink().min_w(0.0).a11y_hidden();
        let mut head = row().w_full().gap(12.0).items_center().child(head).child(el().grow(1.0));
        if let Some(url) = need.url.clone() {
            let made = row().key(at.key(&format!("make-{}", need.name))).gap(4.0).items_center().shrink_by(0.0).radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).hover_group();
            let made = made.child(text(words.make).font(sizes::SMALL).color(c.text_muted).group_color(c.text).a11y_hidden());
            let made = made.child(icons::sized(icons::external_link(), sizes::ICON_XS).color(c.text_muted).group_color(c.text));
            // the mod's own words: a web address is opened, and nothing else
            let open = move |_: &mut Snowkite, tx: &mut Tx| {
                open_link(&url, tx);
            };
            head = head.child(headless::Button::new(ring(made, theme)).label(format!("{} ({name})", words.make)).on_press(open).build().role("link"));
        }
        let typed = at.pick().and_then(|pick| pick.values.get(&need.name)).unwrap_or(&empty);
        let kept = if of.env_set.contains(&need.name) { words.kept } else { need.example.as_deref().unwrap_or_default() };
        let field = Field::new(field_key(&at.place, &need.name), name.clone(), typed).placeholder(kept);
        let field = if need.plain { field } else { field.secret() };
        let (place, id, own, plain) = (at.place.clone(), of.id.clone(), need.name.clone(), need.plain);
        let field = field.on_edit(move |app: &mut Snowkite| {
            let blank = || if plain { TextEdit::default() } else { TextEdit::default().secure() };
            pick(app, &place, &id).values.entry(own.clone()).or_insert_with(blank)
        });
        form = form.child(col().w_full().gap(6.0).child(head).child(field.on_submit(at.does(submit)).build(theme)));
    }
    let away = Button::new(at.key("back"), if back { words.back } else { t().mods.cancel }).tone(if back { Tone::Quiet } else { Tone::Secondary });
    let away = if back { away.on_press(at.does(|app, place, id, tx| key_in(app, place, id, false, tx))) } else { away.on_press(close) };
    let go = Button::new(at.key("submit"), words.connect).tone(Tone::Primary).disabled(given(of, at.pick()).is_none()).on_press(at.does(submit));
    let foot = row().w_full().gap(sizes::SPACE_2).justify_end().child(away.build(theme)).child(go.build(theme));
    form.child(note(None, words.kept_here, theme)).child(foot)
}
