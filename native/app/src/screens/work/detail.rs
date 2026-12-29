//! The pull request or the issue picked: what it says, its facts, and the session it starts.

use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{Session, Ticket, WorkItem, WorkKind, WorkList};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::NewSessionDraft;
use snowkite_core::state::workspace::work::sessions_on;
use snowkite_core::words::t;

use super::list_of;
use super::view::{ago, card, forge_name, tile};
use crate::kit::{Button, Tone, digits, icon_button};
use crate::screens::git::panel::parts::line_counts;
use crate::screens::shared::marks::session_pin;
use crate::screens::shared::media::Prose;
use crate::theme::sizes;
use crate::{Snowkite, icons};

pub(super) const BODY: &str = "work-body";

/// Asks for a session on it: its text is written already, nothing leaves without the user.
pub(super) fn draft_of(item: &WorkItem, list: &WorkList) -> NewSessionDraft {
    let ask = &t().work.ask;
    let ask = match list {
        WorkList::Mine => ask.mine,
        WorkList::Issues => ask.issues,
        _ => ask.review,
    };
    let ticket = (item.kind == WorkKind::Issue).then(|| Ticket { key: format!("#{}", item.number), title: item.title.clone(), url: item.url.clone() });
    NewSessionDraft { command: Some(ask(item.number as f64, &item.title, &item.url)), folder: item.folder.clone(), ticket, ..NewSessionDraft::default() }
}

pub(super) fn draw(app: &Snowkite, item: &WorkItem, narrow: bool) -> El {
    let linked = sessions_on(app.state.sessions(), &item.url);
    let body = col().w_full().px(14.0).pt(12.0).pb(16.0).gap(16.0).children(sessions(app, &linked)).child(said(app, item)).child(facts(app, item));
    let away = item.folder.is_none().then(|| note(app, t().work.not_here));
    card(&app.look.theme)
        .key("work-side")
        .h_full()
        .role("complementary")
        .label(item.title.clone())
        .child(head(app, item, linked.is_empty(), narrow))
        .child(col().key(BODY).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body.children(away)))
}

fn note(app: &Snowkite, words: &'static str) -> El {
    text(words).font(sizes::SMALL).color(app.look.theme.colors.text_faint).wrap().w_full()
}

fn head(app: &Snowkite, item: &WorkItem, alone: bool, narrow: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().work;
    let list = list_of(app);
    let mut title = row().w_full().gap(12.0).items_center();
    if narrow {
        title = title.child(icon_button("work-back", words.back, icons::back()).on_press(|app: &mut Snowkite, _: &mut Tx| app.work.chosen = None).build(theme));
    }
    let name = text(item.title.clone()).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).truncate().role("heading").help_when_truncated(item.title.clone());
    let place = text(format!("{} #{}", item.repo, item.number)).font(sizes::SMALL).color(c.text_muted).truncate();
    title = title.child(tile(item, 36.0, c)).child(col().grow(1.0).min_w(0.0).gap(2.0).child(name).child(place));

    let draft = draft_of(item, &list);
    let start = Button::new("work-start", words.start.get(list.as_str()).unwrap_or_default()).tone(if alone { Tone::Primary } else { Tone::Secondary });
    let start = start.on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_new_session(Some(draft.clone()))));
    let address = item.url.clone();
    let copy = icon_button("work-copy", words.copy, icons::copy()).tone(Tone::Secondary).on_press(move |_: &mut Snowkite, tx: &mut Tx| tx.copy(address.clone()));
    let address = item.url.clone();
    let see = icon_button("work-see", (words.see)(forge_name(&item.forge)), icons::external_link()).tone(Tone::Secondary);
    let see = see.on_press(move |_: &mut Snowkite, tx: &mut Tx| {
        if address.starts_with("https://") || address.starts_with("http://") {
            let _ = tx.open_url(&address);
        }
    });
    let actions = row().w_full().gap(8.0).items_center().child(start.build(theme)).child(el().grow(1.0)).child(copy.build(theme)).child(see.build(theme));
    col().w_full().px(14.0).pt(14.0).pb(12.0).gap(12.0).border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).child(title).child(actions)
}

/// The sessions at work on it: one press shows them.
fn sessions(app: &Snowkite, linked: &[&Session]) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().work;
    let line = |session: &&Session| {
        let id = session.id.clone();
        let name = display_name(&session.name, session.title.as_deref()).to_string();
        let pin = session_pin(&format!("work-pin-{id}"), session, app.state.store.seen(), session.resting, None, false, theme);
        let body = row().key(format!("work-session-{id}")).w_full().min_h(32.0).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
        let body = body.hover_fill(c.tint_1).focus_ring(2.0, -2.0, c.focus).child(pin).child(text(name.clone()).font(sizes::BODY).color(c.text).truncate().shrink().a11y_hidden());
        let show = move |app: &mut Snowkite, tx: &mut Tx| {
            app.act(tx, |desk| desk.open_addons(None));
            app.show(&id, tx);
        };
        headless::Button::new(body).label(name).on_press(show).build()
    };
    (!linked.is_empty()).then(|| {
        let title = text(words.sessions).font(sizes::LABEL).color(c.text_muted).role("heading");
        col().w_full().gap(6.0).role("region").label(words.sessions).child(title).children(linked.iter().map(line).collect::<Vec<_>>())
    })
}

fn said(app: &Snowkite, item: &WorkItem) -> El {
    if item.body.trim().is_empty() { note(app, t().work.no_text) } else { col().w_full().child(Prose::new(&format!("work-text-{}", item.url), &item.body).note().build(app)) }
}

fn facts(app: &Snowkite, item: &WorkItem) -> El {
    let c = &app.look.theme.colors;
    let words = &t().work;
    let names = &words.facts;
    let plain = |words: String, mono: bool| {
        let font = if mono { sizes::SMALL.mono() } else { sizes::SMALL };
        text(words.clone()).font(font).color(c.text).truncate().shrink().help_when_truncated(words)
    };
    let mut facts = vec![];
    if let Some(branch) = item.branch.as_ref().filter(|_| item.kind == WorkKind::Pull) {
        facts.push((names.branch, plain(item.base.as_ref().map_or_else(|| branch.clone(), |base| format!("{branch} → {base}")), true)));
    }
    facts.push((names.author, plain(item.author.clone(), false)));
    if item.files > 0 {
        let many = plain((words.files)(item.files as f64), false);
        facts.push((names.files, row().gap(6.0).items_center().child(many).child(line_counts(item.added, item.removed, false, c))));
    }
    let comments = (item.comments > 0).then(|| (words.comments)(item.comments as f64));
    let updated = [Some(ago(app, item)), comments].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    facts.push((names.updated, digits(plain(updated, false))));
    if !item.labels.is_empty() {
        facts.push((names.labels, plain(item.labels.iter().map(|label| label.name.as_str()).collect::<Vec<_>>().join(", "), false)));
    }
    let last = facts.len() - 1;
    let rows = facts.into_iter().enumerate().map(|(at, (name, value))| {
        let line = row().w_full().min_h(32.0).gap(16.0).items_center().child(text(name).font(sizes::SMALL).color(c.text_muted).nowrap());
        let line = line.child(row().grow(1.0).min_w(0.0).justify_end().child(value));
        if at == last { line } else { line.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_1) }
    });
    col().w_full().children(rows.collect::<Vec<_>>())
}
