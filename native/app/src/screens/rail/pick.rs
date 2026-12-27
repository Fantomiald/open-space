//! The choice of a shortcut to add to the rail, found by its name.

use rune::{Cx, El, Key, KeyEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::{Locale, capitalized, folder_name};
use snowkite_core::protocol::{Preferences, RailShortcut, ShortcutKind, Team, TimeFormat, TriggerInput, TriggerKind};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::list::labels::locale;
use snowkite_core::state::list::status::not_hidden;
use snowkite_core::state::teams::triggers::{Schedule, day_groups, monthly_of, schedule_of};
use snowkite_core::state::thread::commands::typed_name;
use snowkite_core::state::thread::snippets::{first_line, usable_snippets};
use snowkite_core::words::t;

use super::keep;
use super::shortcuts::{icon_of, placed, prompts};
use crate::kit::Dialog;
use crate::kit::shown::kbd;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const SHOWN: usize = 8;

pub(super) struct Pick {
    kind: ShortcutKind,
    window: Option<String>,
    query: TextEdit,
    active: usize,
}

struct Choice {
    shortcut: RailShortcut,
    name: String,
    detail: String,
}

/// When an automation starts, in words: `scheduleLabel` of the page.
fn schedule_label(trigger: &TriggerInput, half_days: bool) -> String {
    let words = &t().automata.triggers;
    if trigger.kind == TriggerKind::Webhook {
        return words.webhook.to_owned();
    }
    let time = |hour: u8, minute: u8| match (half_days, hour) {
        (false, _) => format!("{hour:02}:{minute:02}"),
        (true, ..12) => format!("{:02}:{minute:02} AM", (hour + 11) % 12 + 1),
        (true, _) => format!("{:02}:{minute:02} PM", (hour + 11) % 12 + 1),
    };
    let every = &words.fields.frequencies;
    match schedule_of(&trigger.cron) {
        Schedule::Custom => match monthly_of(&trigger.cron) {
            Some(monthly) => format!("{}, {}", (words.monthly)(f64::from(monthly.day)), time(monthly.hour, monthly.minute)),
            None => (words.cron)(&trigger.cron),
        },
        Schedule::Hours { every: 1, .. } => every.hours1.to_owned(),
        Schedule::Hours { every: 3, .. } => every.hours3.to_owned(),
        Schedule::Hours { .. } => every.hours6.to_owned(),
        Schedule::Days { days, hour, minute } if days.len() == 7 => format!("{}, {}", every.daily, time(hour, minute)),
        Schedule::Days { days, hour, minute } => {
            let name = |day: u8| t().automata.board.days[usize::from(day)];
            let groups = day_groups(&days).into_iter().map(|group| match group[..] {
                [first, .., last] => format!("{}-{}", name(first), name(last)),
                _ => group.iter().map(|day| name(*day)).collect(),
            });
            format!("{}, {}", capitalized(&groups.collect::<Vec<_>>().join(", ")), time(hour, minute))
        }
    }
}

fn choices(app: &Snowkite, kind: &ShortcutKind) -> Vec<Choice> {
    let choice = |id: &str, name: String, detail: String| Choice { shortcut: RailShortcut { kind: kind.clone(), id: id.to_owned() }, name, detail };
    match kind {
        ShortcutKind::Pipeline => {
            let agents = |team: &Team| (t().teams.list.agents)(team.input.members.iter().filter(|member| member.script.is_none()).count() as f64);
            let detail = |team: &Team| if team.input.note.is_empty() { agents(team) } else { team.input.note.clone() };
            app.state.teams.pipelines().teams.iter().map(|team| choice(&team.id, team.input.name.clone(), detail(team))).collect()
        }
        ShortcutKind::Trigger => {
            let half_days = match app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()) {
                Some(TimeFormat::H12) => true,
                Some(TimeFormat::H24) => false,
                _ => locale() == Locale::En,
            };
            app.state.teams.automations().triggers.iter().map(|trigger| choice(&trigger.id, trigger.input.name.clone(), schedule_label(&trigger.input, half_days))).collect()
        }
        ShortcutKind::Command => app
            .state
            .store
            .commands_in(None, None)
            .iter()
            .map(|command| choice(typed_name(command), format!("/{}", typed_name(command)), command.description.clone().unwrap_or_default()))
            .collect(),
        ShortcutKind::Snippet => usable_snippets(prompts(app)).into_iter().map(|snippet| choice(&snippet.id, snippet.name.clone(), first_line(snippet))).collect(),
        _ => {
            let mut sessions: Vec<_> = app.state.sessions().iter().filter(|session| not_hidden(session)).collect();
            sessions.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
            sessions
                .into_iter()
                .map(|session| choice(&session.id, display_name(&session.name, session.title.as_deref()).to_owned(), folder_name(&session.cwd).to_owned()))
                .collect()
        }
    }
}

/// What the words typed find among what is not in the rail yet, and how many.
fn found(app: &Snowkite, pick: &Pick) -> (Vec<Choice>, usize) {
    let wanted = js::trim(&pick.query.text).to_lowercase();
    let mut found = choices(app, &pick.kind);
    found.retain(|choice| !placed(app).contains(&choice.shortcut) && (wanted.is_empty() || format!("{} {}", choice.name, choice.detail).to_lowercase().contains(&wanted)));
    let all = found.len();
    found.truncate(SHOWN);
    (found, all)
}

pub(super) fn kind_name(kind: &ShortcutKind) -> &'static str {
    let words = &t().mods.shortcuts.kinds;
    match kind {
        ShortcutKind::Pipeline => words.pipeline,
        ShortcutKind::Trigger => words.trigger,
        ShortcutKind::Command => words.command,
        ShortcutKind::Snippet => words.snippet,
        _ => words.session,
    }
}

pub(super) fn open(app: &mut Snowkite, kind: &ShortcutKind, tx: &mut Tx) {
    app.rail.pick = Some(Pick { kind: kind.clone(), window: tx.window_key().map(str::to_owned), query: TextEdit::default(), active: 0 });
}

fn choose(app: &mut Snowkite, at: usize, tx: &mut Tx) {
    let Some(pick) = &app.rail.pick else { return };
    let Some(choice) = found(app, pick).0.into_iter().nth(at) else { return };
    let all = placed(app).iter().cloned().chain([choice.shortcut]).collect();
    // not sent: what was typed stays, to choose again
    if keep(app, Preferences { rail_shortcuts: Some(all), ..Preferences::default() }, tx) {
        app.rail.pick = None;
    }
}

fn typed_key(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(pick) = &app.rail.pick else { return false };
    if pick.query.preedit().is_some() {
        return false;
    }
    let last = found(app, pick).0.len().saturating_sub(1);
    let at = pick.active.min(last);
    let next = match event.key {
        Key::Down => (at + 1).min(last),
        Key::Up => at.saturating_sub(1),
        Key::Enter => {
            choose(app, at, tx);
            return true;
        }
        _ => return false,
    };
    if let Some(pick) = &mut app.rail.pick {
        pick.active = next;
    }
    true
}

fn line(index: usize, active: bool, kind: &ShortcutKind, choice: &Choice, theme: &Theme) -> El {
    let c = &theme.colors;
    let icon = icons::sized(icon_of(kind, &choice.name), sizes::ICON_MD).color(if active { c.accent } else { c.text_muted });
    let tile = row().size(36.0, 36.0).center().radius(sizes::RADIUS_MD).fill(c.glass_tint).child(icon);
    let name = text(choice.name.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)).color(c.text).truncate();
    let detail = (!choice.detail.is_empty()).then(|| text(choice.detail.clone()).font(sizes::SMALL).color(c.text_muted).truncate());
    let words = col().grow(1.0).min_w(0.0).gap(2.0).child(name).children(detail);
    let label = if choice.detail.is_empty() { choice.name.clone() } else { format!("{}, {}", choice.name, choice.detail) };
    let mut line = row().key(format!("rail-pick-{index}")).w_full().px(12.0).py(8.0).gap(12.0).items_center().radius(sizes::RADIUS_MD);
    if active {
        line = line.fill(c.tint_2);
    }
    line.child(tile.a11y_hidden())
        .child(words.a11y_hidden())
        .on_pointer_move(move |app: &mut Snowkite, _| {
            if let Some(pick) = &mut app.rail.pick {
                pick.active = index;
            }
        })
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| choose(app, index, tx))
        .role("option")
        .label(label)
        .a11y_selected(active)
        .focusable(false)
}

pub(super) fn overlay(app: &Snowkite, cx: &mut Cx<Snowkite>) -> Option<El> {
    let pick = app.rail.pick.as_ref().filter(|pick| pick.window.as_deref() == cx.window_key())?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().mods.shortcuts;
    let (title, none) = match pick.kind {
        ShortcutKind::Pipeline => (words.pick.pipeline, words.none.pipeline),
        ShortcutKind::Trigger => (words.pick.trigger, words.none.trigger),
        ShortcutKind::Command => (words.pick.command, words.none.command),
        ShortcutKind::Snippet => (words.pick.snippet, words.none.snippet),
        _ => (words.pick.session, words.none.session),
    };
    let (shown, all) = found(app, pick);
    let active = pick.active.min(shown.len().saturating_sub(1));
    let mut field = TextField::input(&pick.query, sizes::BODY)
        .key("rail-pick-search")
        .label(title)
        .placeholder(title, c.text_muted)
        .on_edit(|app: &mut Snowkite| match &mut app.rail.pick {
            Some(pick) => &mut pick.query,
            None => app.rail.tags.spare(),
        })
        .on_change(|app: &mut Snowkite, _| {
            if let Some(pick) = &mut app.rail.pick {
                pick.active = 0;
            }
        })
        .on_key(typed_key)
        .build()
        .color(c.text)
        .no_focus_ring()
        .autofocus()
        .role("combobox")
        .controls("rail-choices");
    if !shown.is_empty() {
        field = field.active_descendant(format!("rail-pick-{active}"));
    }
    let edge = || el().w_full().h(1.0).fill(c.tint_2);
    let head = row()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .items_center()
        .child(icons::sized(icons::search(), sizes::ICON_MD).color(c.text_muted))
        .child(row().grow(1.0).min_w(0.0).h(34.0).px(13.0).items_center().child(field.w_full()));
    let mut list = col().key("rail-choices").w_full().min_h(0.0).shrink().padding(8.0).scroll(ScrollSpec::default()).role("listbox").label(title);
    if shown.is_empty() {
        let typed = js::trim(&pick.query.text);
        let said = if typed.is_empty() { none.to_owned() } else { (t().search.no_result)(typed) };
        list = list.child(row().w_full().px(16.0).py(40.0).justify_center().child(text(said).font(sizes::BODY).color(c.text)));
    }
    list = list.children(shown.iter().enumerate().map(|(index, choice)| line(index, index == active, &pick.kind, choice, theme)));
    let hint = |words: String| text(words).font(sizes::SMALL).color(c.text_muted);
    let mut foot = row().w_full().px(16.0).py(8.0).gap(16.0).items_center();
    foot = foot.child(row().gap(4.0).items_center().child(kbd("↵", false, theme)).child(hint(words.add_key.to_owned())));
    foot = foot.child(row().gap(4.0).items_center().child(kbd("esc", false, theme)).child(hint(t().search.keys.close.to_owned())));
    if all > shown.len() {
        foot = foot.child(hint((words.more)((all - shown.len()) as f64)));
    }
    let body = col().w_full().min_h(0.0).max_h(544.0).child(head).child(edge()).child(list).child(edge()).child(foot);
    let dialog = Dialog::new("rail-pick", title).bare(sizes::PALETTE_WIDTH, None).child(body).on_close(|app: &mut Snowkite, _| app.rail.pick = None);
    Some(dialog.build(theme, cx.window_size()))
}
