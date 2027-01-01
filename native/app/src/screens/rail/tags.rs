//! The tags of a session or of a pipeline's run: shown in its head, edited in place, and the picker that adds them.

use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::protocol::{ClientMessage, Preferences, SavedTag, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::rules::tags::{MAX_SAVED_TAGS, MAX_TAG, MAX_TAGS, fold_tag, has_tag, is_saved_tag, parse_tags, without_tag};
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::store::drafts::run_draft;
use snowkite_core::words::t;

use super::{keep, whole};
use crate::kit::shown::kbd;
use crate::kit::{Popover, digits, dot, icon_button, ring};
use crate::theme::{Theme, sizes, tags};
use crate::{Snowkite, icons};

/// The width of the window of a session or of a run under which its head shows the first tag, then only how many there are.
const FEW: f32 = 832.0;
const COUNT: f32 = 544.0;
/// The same with something quick to know at the other end of the head: a pull request, a branch.
const COUNT_BESIDE: f32 = 640.0;

/// What is being done to tags. One thing at a time, whatever the number of sessions side by side: it has the keyboard.
#[derive(Default)]
pub(super) struct Editing {
    /// the session or run whose tag is written again, the tag, and what is typed
    field: Option<(String, String, TextEdit)>,
    /// the tag pointed at, or that has the keyboard: its cross shows
    lit: Option<String>,
    /// whose list of tags is open, in a head too narrow for them
    pile: Option<String>,
    /// whose picker is open, as last seen in `Shortcuts`: another one starts afresh
    picking: Option<String>,
    query: TextEdit,
    active: usize,
    /// what a field writes in during the frame that closes it
    spare: TextEdit,
}

impl Editing {
    pub(super) fn spare(&mut self) -> &mut TextEdit {
        &mut self.spare
    }
}

/// The tags of a session or of a run, and the one suggested.
struct Tagged<'a> {
    tags: &'a [String],
    suggested: Option<&'a str>,
    run: bool,
}

fn run_of<'a>(app: &'a Snowkite, id: &str) -> Option<&'a TeamRun> {
    app.state.teams.pipelines().runs.iter().find(|run| run.id == id)
}

fn tagged<'a>(app: &'a Snowkite, id: &str) -> Option<Tagged<'a>> {
    if let Some(session) = app.state.sessions().iter().find(|session| session.id == id) {
        let suggested = session.suggested_tag.as_deref().filter(|tag| !tag.is_empty());
        return Some(Tagged { tags: session.tags.as_deref().unwrap_or_default(), suggested, run: false });
    }
    run_of(app, id).map(|run| Tagged { tags: run.tags.as_deref().unwrap_or_default(), suggested: None, run: true })
}

/// Asks for these tags; false, said to the user, when the server is not there.
fn change(app: &mut Snowkite, id: &str, tags: Vec<String>, tx: &mut Tx) -> bool {
    let Some(run) = tagged(app, id).map(|tagged| tagged.run) else { return false };
    let id = id.to_owned();
    let message = if run { ClientMessage::TagTeamRun { run_id: id, tags } } else { ClientMessage::Tags { session_id: id, tags } };
    app.act(tx, |desk| desk.send(&message))
}

fn remove(app: &mut Snowkite, id: &str, tag: &str, tx: &mut Tx) {
    if let Some(left) = tagged(app, id).map(|tagged| without_tag(tagged.tags, tag)) {
        change(app, id, left, tx);
    }
}

fn edit(app: &mut Snowkite, id: &str, tag: &str, tx: &mut Tx) {
    app.rail.tags.pile = None;
    app.rail.tags.field = Some((id.to_owned(), tag.to_owned(), TextEdit::new(tag)));
    tx.focus_when_shown(format!("tags-{id}-field"), false);
}

/// What is typed takes the place of the tag it was: several, with commas, or none.
fn write(app: &mut Snowkite, tx: &mut Tx) {
    let Some((id, tag, typed)) = &app.rail.tags.field else { return };
    let (id, typed) = (id.clone(), typed.text.clone());
    let Some(tagged) = tagged(app, &id) else { return };
    let next: Vec<&str> = tagged.tags.iter().map(|each| if each == tag { typed.as_str() } else { each }).collect();
    let next = parse_tags(&next.join(","));
    if change(app, &id, next, tx) {
        app.rail.tags.field = None;
    }
}

// what the picker offers

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// on the session, and not among the user's own
    Session,
    Suggested,
    Saved,
    Create,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Suggested => "suggested",
            Self::Saved => "saved",
            Self::Create => "create",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Offer {
    kind: Kind,
    name: String,
}

fn typed(query: &str) -> String {
    js::head(js::trim(query), MAX_TAG)
}

fn offers(tags: &[String], suggested: Option<&str>, saved: &[SavedTag], query: &str) -> Vec<Offer> {
    let typed = typed(query);
    let matches = |name: &str| fold_tag(name).contains(&fold_tag(&typed));
    let new = |name: &str| !has_tag(tags, name) && !is_saved_tag(saved, name);
    let offer = |kind: Kind, name: &str| Offer { kind, name: name.to_owned() };
    let mut offers: Vec<Offer> = tags.iter().filter(|tag| !is_saved_tag(saved, tag) && matches(tag)).map(|tag| offer(Kind::Session, tag)).collect();
    offers.extend(suggested.filter(|tag| new(tag) && matches(tag)).map(|tag| offer(Kind::Suggested, tag)));
    offers.extend(saved.iter().filter(|tag| matches(&tag.name)).map(|tag| offer(Kind::Saved, &tag.name)));
    if !typed.is_empty() && new(&typed) && suggested.is_none_or(|tag| fold_tag(tag) != fold_tag(&typed)) {
        offers.push(offer(Kind::Create, &typed));
    }
    offers
}

/// The tags the user saved, whose chosen colours win.
pub fn saved(app: &Snowkite) -> &[SavedTag] {
    app.state.store.preferences().and_then(|preferences| preferences.saved_tags.as_deref()).unwrap_or_default()
}

/// Whose picker is open, and what it offers now.
fn picking(app: &Snowkite) -> Option<(String, Tagged<'_>, Vec<Offer>)> {
    let id = app.shortcuts.tag.clone()?;
    let tagged = tagged(app, &id)?;
    // opened by the key in this very frame: what was typed the last time is not for it
    let query = if app.rail.tags.picking.as_ref() == Some(&id) { app.rail.tags.query.text.as_str() } else { "" };
    let offers = offers(tagged.tags, tagged.suggested, saved(app), query);
    Some((id, tagged, offers))
}

fn pick(app: &mut Snowkite, offer: &Offer, tx: &mut Tx) {
    let Some((id, tagged, _)) = picking(app) else { return };
    let next = if has_tag(tagged.tags, &offer.name) {
        without_tag(tagged.tags, &offer.name)
    } else if tagged.tags.len() < MAX_TAGS {
        parse_tags(&[tagged.tags, std::slice::from_ref(&offer.name)].concat().join(","))
    } else {
        return;
    };
    // not sent: what was typed stays
    if change(app, &id, next, tx) && matches!(offer.kind, Kind::Create | Kind::Suggested) {
        app.rail.tags.query.clear();
        app.rail.tags.active = 0;
    }
}

/// Keeps a tag of the session among the user's own.
fn keep_tag(app: &mut Snowkite, name: &str, tx: &mut Tx) {
    let saved = saved(app);
    if saved.len() < MAX_SAVED_TAGS && !is_saved_tag(saved, name) {
        let all = saved.iter().cloned().chain([SavedTag { name: name.to_owned(), hint: String::new(), hue: None }]).collect();
        keep(app, Preferences { saved_tags: Some(all), ..Preferences::default() }, tx);
    }
    tx.focus("tag-pick-search", false);
}

fn typed_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let query = &app.rail.tags.query;
    if query.preedit().is_some() {
        return false;
    }
    let empty = query.text.is_empty();
    let Some((_, _, offers)) = picking(app) else { return false };
    let count = offers.len();
    let at = app.rail.tags.active.min(count.saturating_sub(1));
    match &event.key {
        Key::Down => app.rail.tags.active = (at + 1) % count.max(1),
        Key::Up => app.rail.tags.active = (at + count.saturating_sub(1)) % count.max(1),
        Key::Enter => {
            if let Some(offer) = offers.get(at) {
                pick(app, offer, tx);
            }
        }
        Key::Text(digit) if empty && !event.mods.cmd && !event.mods.ctrl && !event.mods.alt && matches!(digit.as_bytes(), [b'1'..=b'9']) => {
            let at = usize::from(digit.as_bytes()[0] - b'1');
            if let Some(name) = saved(app).get(at).map(|tag| tag.name.clone()) {
                pick(app, &Offer { kind: Kind::Saved, name }, tx);
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn poll(app: &mut Snowkite) -> bool {
    let known = |id: &Option<String>| id.as_ref().is_none_or(|id| tagged(app, id).is_some());
    let (picker, pile) = (known(&app.shortcuts.tag), known(&app.rail.tags.pile));
    if !picker {
        app.shortcuts.tag = None;
    }
    if !pile {
        app.rail.tags.pile = None;
    }
    let other = app.rail.tags.picking != app.shortcuts.tag;
    if other {
        app.rail.tags.picking = app.shortcuts.tag.clone();
        app.rail.tags.query.clear();
        app.rail.tags.active = 0;
    }
    other || !picker || !pile
}

// what is drawn

fn small(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * sizes::LEADING)
}

/// A tiny round button in a tag.
fn tiny(key: String, name: &str, icon: El, ink: Color, size: f32, press: impl Fn(&mut Snowkite, &mut Tx) + 'static, theme: &Theme) -> El {
    let body = row().key(key).size(size, size).center().radius(sizes::RADIUS_XS).hover_fill(theme.colors.tint_3).cursor(Cursor::Pointer);
    let body = body.child(icons::sized(icon, sizes::ICON_XS).color(ink)).help(name);
    headless::Button::new(ring(body, theme)).label(name).on_press(press).build()
}

/// A tag of the head: its name opens the field in its place, its cross, there once it is pointed at, takes it off.
fn chip(app: &Snowkite, id: &str, at: usize, tag: &str, hue: Option<usize>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let key = format!("tags-{id}-{at}");
    let lit = app.rail.tags.lit.as_ref() == Some(&key);
    let of = || (id.to_owned(), tag.to_owned());
    let (edits, removes) = (of(), of());
    let (ink, edge) = theme.tag_ink(hue);
    let name = text(tag.to_owned()).font(small(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink).truncate().shrink().min_w(0.0);
    let name = row().key(key.clone()).items_center().min_w(0.0).shrink().cursor(Cursor::Pointer).child(name).help(words.change_tag);
    let name = headless::Button::new(ring(name, theme)).label(tag.to_owned()).description(words.change_tag);
    let name = name.on_press(move |app: &mut Snowkite, tx: &mut Tx| edit(app, &edits.0, &edits.1, tx)).build();
    let label = (words.remove_tag)(tag);
    let cross = tiny(format!("{key}-remove"), &label, icons::close(), c.text_secondary, 14.0, move |app, tx| remove(app, &removes.0, &removes.1, tx), theme);
    // without its cross until then, which the keyboard still reaches
    let cross = row().items_center().justify_end().clip_x().w(if lit { 18.0 } else { 0.0 }).opacity(if lit { 0.75 } else { 0.0 }).child(cross);
    let light = move |app: &mut Snowkite, on: bool, _: &mut Tx| {
        if on {
            app.rail.tags.lit = Some(key.clone());
        } else if app.rail.tags.lit.as_ref() == Some(&key) {
            app.rail.tags.lit = None;
        }
    };
    let chip = row().key(format!("tags-{id}-{at}-chip")).h(sizes::HEIGHT_TAG).px(6.0).items_center().radius(sizes::RADIUS_SM).border(1.0, edge).min_w(0.0);
    chip.child(name).child(cross).on_hover_change(light.clone()).on_focus_within_change(light)
}

fn field(app: &Snowkite, id: &str, tag: &str, typed: &TextEdit) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let input = TextField::input(typed, small(sizes::TEXT_XS, sizes::REGULAR))
        .key(format!("tags-{id}-field"))
        .label(words.tag)
        .placeholder(words.tag_placeholder, c.text_muted)
        .on_edit(|app: &mut Snowkite| match &mut app.rail.tags {
            Editing { field: Some((.., typed)), .. } => typed,
            Editing { spare, .. } => spare,
        })
        .on_submit(write)
        .on_blur(|app: &mut Snowkite, _| app.rail.tags.field = None)
        .on_key(|app: &mut Snowkite, event, _| {
            let left = event.key == Key::Escape;
            if left {
                app.rail.tags.field = None;
            }
            left
        })
        .build()
        .max_len(MAX_TAG)
        .color(c.text)
        .no_focus_ring();
    // as wide as `size` makes it on the page, in letters
    let width = (js::len(tag) as f32 + 2.0).max(6.0) * 7.0 + 18.0;
    let ground = row().h(22.0).w(width.max(112.0)).px(8.0).items_center().radius(sizes::RADIUS_SM).fill(c.text.alpha(0.04)).border(1.0, c.text.alpha(0.28));
    ground.child(input.w_full())
}

/// The tag the automatic tagging proposes, to take or to refuse.
fn suggestion(app: &Snowkite, id: &str, tag: &str) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let (keeps, drops, name) = (id.to_owned(), id.to_owned(), tag.to_owned());
    let take = move |app: &mut Snowkite, tx: &mut Tx| {
        change(app, &keeps, vec![name.clone()], tx);
    };
    let drop = move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::DismissSuggestedTag { session_id: drops.clone() }));
    };
    let chip = row().h(sizes::HEIGHT_TAG).pl(6.0).pr(4.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).border(1.0, c.tint_4).help(words.suggested_title);
    chip.child(icons::sized(icons::sparkles(), sizes::ICON_XS).color(c.compact))
        .child(text(tag.to_owned()).font(small(sizes::TEXT_2XS, sizes::REGULAR)).color(c.text_muted))
        .child(tiny(format!("tags-{id}-suggested-keep"), &(words.keep_suggested)(tag), icons::check(), c.reply, 14.0, take, theme))
        .child(tiny(format!("tags-{id}-suggested-drop"), &(words.drop_suggested)(tag), icons::close(), c.text_muted, 14.0, drop, theme))
}

/// How many tags there are, in a head too narrow for them: a click lists them.
fn pile(app: &Snowkite, id: &str, tags: &[String], hues: &[Option<usize>], first: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let open = app.rail.tags.pile.as_deref() == Some(id);
    let mut dots = row();
    for (at, hue) in hues.iter().enumerate().skip(usize::from(first)) {
        let dot = dot(theme.tag_dot(*hue)).box_shadow(rune::Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.5, color: c.head, inset: false });
        dots = dots.child(if at > usize::from(first) { dot.ml(-2.0) } else { dot });
    }
    let said = if first { format!("+{}", tags.len() - 1) } else { tags.len().to_string() };
    let count = digits(text(said).font(small(sizes::TEXT_2XS, sizes::MEDIUM))).color(if open { c.text } else { c.text_secondary }).group_color(c.text);
    let mut body = row().key(format!("tags-{id}-pile")).h(sizes::HEIGHT_TAG).px(6.0).gap(5.0).items_center().radius(sizes::RADIUS_XS).border(1.0, c.tint_2);
    body = body.hover_group().hover_fill(c.tint_1).cursor(Cursor::Pointer).child(dots).children((tags.len() > 1).then_some(count)).help(tags.join(", "));
    if open {
        body = body.fill(c.tint_1);
    }
    let toggles = id.to_owned();
    let button = headless::Button::new(ring(body, theme)).label(t().session.detail.tag_list).description(tags.join(", "));
    let button = button.on_press(move |app: &mut Snowkite, _: &mut Tx| app.rail.tags.pile = (!open).then(|| toggles.clone())).build();
    row().key(format!("tag-pile-{id}-trigger")).child(button.expanded(open))
}

/// The tags in the head of a session, or of a pipeline's run, by its id: each edited in place or taken off, the one
/// suggested, and what adds another. Its picker is [`tag_editor`].
pub fn session_tags(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let Some(Tagged { tags, suggested, .. }) = tagged(app, id) else { return el() };
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let hues: Vec<_> = tags.iter().map(|tag| tags::hue(tag, saved(app))).collect();
    // the window of a session, or of a run
    let window = [id, &run_draft(id)].into_iter().find_map(|id| cx.layout_size(&format!("s-{id}")));
    let width = window.map_or(f32::INFINITY, |[width, _]| width);
    let edited = app.rail.tags.field.as_ref().filter(|(of, tag, _)| of == id && tags.contains(tag));
    // in a narrow head the first tag alone, in a very narrow one none: how many there are says the rest
    let beside = app
        .state
        .sessions()
        .iter()
        .find(|session| session.id == id)
        .is_none_or(|session| session.worktree.is_some() || session.pull_requests.as_ref().is_some_and(|all| !all.is_empty()));
    let count = if beside { COUNT_BESIDE } else { COUNT };
    let whole = if width <= count {
        0
    } else if width <= FEW {
        1
    } else {
        tags.len()
    };
    let mut line = row().key(format!("tags-{id}")).gap(4.0).items_center().min_w(0.0);
    for (at, tag) in tags.iter().enumerate() {
        match edited {
            Some((_, edited, typed)) if edited == tag => line = line.child(field(app, id, tag, typed)),
            _ if at < whole => line = line.child(chip(app, id, at, tag, hues[at])),
            _ => {}
        }
    }
    if tags.len() > whole && edited.is_none() {
        line = line.child(pile(app, id, tags, &hues, whole == 1));
    }
    if let Some(tag) = suggested.filter(|_| tags.is_empty()) {
        line = line.child(suggestion(app, id, tag));
    }
    // always there, for the picker to hold on to
    let mut anchor = row().key(format!("tag-pick-{id}-trigger"));
    if tags.len() < MAX_TAGS {
        let open = app.shortcuts.tag.as_deref() == Some(id);
        let ink = |el: El| el.color(c.text_muted).group_color(c.text_secondary);
        let mut add = row().key(format!("tags-{id}-add")).h(sizes::BADGE).px(8.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).opacity(0.8);
        add = add.hover_group().hover_fill(c.text.alpha(0.06)).cursor(Cursor::Pointer).child(ink(icons::sized(icons::plus(), sizes::ICON_XS)));
        if width > count {
            add = add.child(ink(text(words.tag_short).font(small(sizes::TEXT_XS, sizes::MEDIUM))));
        }
        let of = id.to_owned();
        let add = headless::Button::new(ring(add, theme).help(format!("{} (T)", words.add_tag))).label(words.add_tag);
        let add = add.on_press(move |app: &mut Snowkite, _: &mut Tx| app.shortcuts.tag = (!open).then(|| of.clone())).build();
        anchor = anchor.child(add.expanded(open).has_popup(rune::HasPopup::Dialog));
        // once there are tags, it waits for the pointer or the keyboard on the head
        if !open && !tags.is_empty() {
            anchor = anchor.group_opacity(0.0, 1.0);
        }
    }
    line.child(anchor)
}

/// The list of the tags of a head too narrow for them.
pub(super) fn pile_overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let id = app.rail.tags.pile.as_deref()?;
    let Tagged { tags, .. } = tagged(app, id)?;
    let key = format!("tag-pile-{id}");
    if tags.is_empty() || cx.layout_size(&format!("{key}-trigger")).is_none() {
        return None;
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let hues: Vec<_> = tags.iter().map(|tag| tags::hue(tag, saved(app))).collect();
    let line = |at: usize, tag: &String| {
        let of = || (id.to_owned(), tag.clone());
        let (edits, removes) = (of(), of());
        let name = text(tag.clone()).font(sizes::SMALL).color(c.text).truncate().grow(1.0).min_w(0.0);
        let body =
            row().key(format!("tag-pile-{at}")).h(sizes::HEIGHT).grow(1.0).min_w(0.0).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).hover_group().hover_fill(c.tint_2);
        let pencil = icons::sized(icons::pencil(), sizes::ICON_SM).color(c.text_muted).group_opacity(0.0, 1.0);
        let body = body.cursor(Cursor::Pointer).child(row().px(3.0).child(dot(theme.tag_dot(hues[at])))).child(name).child(pencil).help(words.change_tag);
        let change = headless::Button::new(ring(body, theme)).label(tag.clone()).description(words.change_tag);
        let change = change.on_press(move |app: &mut Snowkite, tx: &mut Tx| edit(app, &edits.0, &edits.1, tx)).build().role("menuitem");
        let drop = icon_button(format!("tag-pile-{at}-remove"), (words.remove_tag)(tag), icons::close()).small();
        let drop = drop.on_press(move |app: &mut Snowkite, tx: &mut Tx| remove(app, &removes.0, &removes.1, tx)).build(theme);
        row().w_full().gap(2.0).items_center().child(change).child(drop)
    };
    let list = col().w(192.0).children(tags.iter().enumerate().map(|(at, tag)| line(at, tag)));
    let mut layer = vec![];
    Popover::new(&key, words.tag_list, el(), true).on_close(|app: &mut Snowkite, _| app.rail.tags.pile = None).content(|| list).build(theme, &mut layer);
    Some(whole(layer))
}

/// One line of the picker.
struct Line<'a> {
    offer: &'a Offer,
    index: usize,
    active: bool,
    ticked: bool,
    /// the digit that ticks it
    digit: Option<usize>,
    /// no room left among the user's own tags
    full: bool,
}

impl Line<'_> {
    fn build(self, saved: &[SavedTag], theme: &Theme) -> El {
        let c = &theme.colors;
        let words = &t().session.detail;
        let Self { offer, index, active, ticked, digit, full } = self;
        let point = move |app: &mut Snowkite, _| app.rail.tags.active = index;
        let create = offer.kind == Kind::Create;
        let key = if create { "tag-pick-create".to_owned() } else { format!("tag-pick-{}-{}", offer.kind.as_str(), offer.name) };
        let mut body = row().key(key).h(sizes::HEIGHT).w_full().min_w(0.0).shrink().px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer);
        let said = if create { (words.create_tag)(&offer.name) } else { offer.name.clone() };
        if create {
            body = body.child(icons::sized(icons::plus(), sizes::ICON_SM).color(c.text_muted));
        } else {
            body = body.child(crate::kit::tick(ticked, false, theme)).child(dot(theme.tag_dot(tags::hue(&offer.name, saved))));
        }
        let name = text(said.clone()).font(sizes::SMALL).color(if create { c.text_secondary } else { c.text }).truncate().grow(1.0).min_w(0.0);
        body = body.child(name).children(digit.map(|digit| kbd(&digit.to_string(), false, theme)));
        if offer.kind == Kind::Suggested && active {
            body = body.child(kbd("↵", false, theme));
        }
        let picked = offer.clone();
        let mut line = body.on_pointer_move(point).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &picked, tx)).label(said);
        line = if create { line.role("menuitem") } else { line.role("menuitemcheckbox").checked(ticked) };
        line = ring(line, theme);
        if offer.kind != Kind::Session {
            return if active { line.fill(c.tint_2) } else { line };
        }
        let name = offer.name.clone();
        let star = icons::sized(icons::star(), sizes::ICON_SM).color(if full { c.text_faint } else { c.text_muted });
        let star = row().key(format!("tag-pick-keep-{}", offer.name)).size(24.0, 24.0).center().radius(sizes::RADIUS_SM).child(star).help(if full {
            words.tags_full
        } else {
            words.keep_in_tags
        });
        let star = if full { star } else { star.hover_fill(c.tint_3).cursor(Cursor::Pointer) };
        let star = headless::Button::new(ring(star, theme)).label(words.keep_in_tags).aria_disabled(full);
        let star = star
            .on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                if !full {
                    keep_tag(app, &name, tx)
                }
            })
            .build()
            .on_pointer_move(point);
        let whole = row().w_full().pr(2.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).child(line).child(star.opacity(if active { 1.0 } else { 0.0 }));
        if active { whole.fill(c.tint_2) } else { whole }
    }
}

/// The picker that adds and removes the tags of a session, under its head's button: `Shortcuts` says whose is open.
/// Nothing where that head is not drawn.
pub fn tag_editor(app: &Snowkite, id: &str, cx: &mut Cx<Snowkite>) -> El {
    let key = format!("tag-pick-{id}");
    let Some((_, tagged, offers)) = picking(app).filter(|(of, ..)| of == id && cx.layout_size(&format!("{key}-trigger")).is_some()) else { return el() };
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let saved = saved(app);
    let query = &app.rail.tags.query;
    let bare = typed(&query.text).is_empty();
    let active = app.rail.tags.active.min(offers.len().saturating_sub(1));
    let edge = || el().w_full().h(1.0).fill(c.tint_2);

    let input = TextField::input(query, small(sizes::TEXT_SM, sizes::REGULAR))
        .key("tag-pick-search")
        .label(words.tag_search)
        .placeholder(words.tag_search, c.text_faint)
        .on_edit(|app: &mut Snowkite| &mut app.rail.tags.query)
        .on_change(|app: &mut Snowkite, _| app.rail.tags.active = 0)
        .on_key(typed_key)
        .build()
        .max_len(MAX_TAG)
        .color(c.text)
        .no_focus_ring()
        .autofocus();
    let head = row().w_full().h(36.0).px(12.0).gap(8.0).items_center();
    let head = head.child(icons::sized(icons::tag(), sizes::ICON_SM).color(c.text_muted)).child(input.grow(1.0).min_w(0.0)).child(kbd("esc", false, theme));

    let said = |words: String, color: Color| text(words).font(small(sizes::TEXT_2XS, sizes::REGULAR)).color(color);
    let title = |what: El| row().w_full().px(8.0).pt(8.0).pb(4.0).items_center().justify_between().child(what);
    let mut list = col().key("tag-pick-list").w_full().min_h(0.0).max_h(288.0).padding(4.0).scroll(ScrollSpec::default()).role("menu").label(words.add_tag);
    let mut before = None;
    for (index, offer) in offers.iter().enumerate() {
        if before != Some(offer.kind) {
            before = Some(offer.kind);
            list = list.children(match offer.kind {
                Kind::Session => Some(title(said(words.other_tags.to_owned(), c.text_faint))),
                Kind::Suggested => Some(title(
                    row().gap(4.0).items_center().child(icons::sized(icons::sparkles(), sizes::ICON_XS).color(c.compact)).child(said(words.tag_suggested.to_owned(), c.compact)),
                )),
                Kind::Saved => Some(title(said(words.your_tags.to_owned(), c.text_faint)).child(said(saved.len().to_string(), c.text_faint))),
                Kind::Create => None,
            });
        }
        let digit = saved.iter().position(|tag| offer.kind == Kind::Saved && tag.name == offer.name).map(|at| at + 1).filter(|digit| bare && *digit <= 9);
        list =
            list.child(Line { offer, index, active: index == active, ticked: has_tag(tagged.tags, &offer.name), digit, full: saved.len() >= MAX_SAVED_TAGS }.build(saved, theme));
    }

    let manage = row().key("tag-pick-manage").h(sizes::HEIGHT).px(8.0).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).cursor(Cursor::Pointer);
    let manage = headless::Button::new(ring(manage.child(text(words.manage_tags).font(sizes::SMALL).color(c.text_muted)), theme)).label(words.manage_tags);
    let manage = manage.on_press(|app: &mut Snowkite, tx: &mut Tx| {
        app.shortcuts.tag = None;
        app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Tags), Some("savedTags")));
    });
    let foot = row().w_full().pl(12.0).pr(4.0).py(4.0).gap(8.0).items_center().justify_between().child(said(words.tag_picker_hint.to_owned(), c.text_faint)).child(manage.build());

    let body = col().w(278.0).child(head).child(edge()).child(list).child(edge()).child(foot);
    let mut layer = vec![];
    let picker = Popover::new(&key, words.add_tag, el(), true).from_left().padding(5.0).on_close(|app: &mut Snowkite, _| app.shortcuts.tag = None);
    picker.content(|| body).build(theme, &mut layer);
    whole(layer)
}
