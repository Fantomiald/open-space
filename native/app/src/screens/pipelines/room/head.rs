//! The head of a room: where the run stands, its name, its tags, who needs the user or is at work, what is quick to
//! know of its sessions, its menu and its cross; and the bar of one agent's own window.

use std::rc::Rc;

use atrium_core::help::format::short_count;
use atrium_core::help::platform;
use atrium_core::protocol::{ClientMessage, MemberStep, PullRequestLink, Session, SessionState, TeamRun};
use atrium_core::rules::js;
use atrium_core::rules::shortcuts::{KeyNames, combo_keys, resolve_shortcuts};
use atrium_core::state::desk::PanelView;
use atrium_core::state::layout::out::OutTarget;
use atrium_core::state::list::labels::locale;
use atrium_core::state::teams::runs::{RunReason, RunState, failed_member, run_progress, run_sessions, run_state, script_runs};
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, HasPopup, Key, KeyEvent, Shadow, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;

use super::people::{Person, Standing, names, standing, standing_words};
use super::thread::face;
use super::{Asked, Opened, Shown, allowed, find_run, name_of, open_person};
use crate::icons::fibre::fibre;
use crate::icons::marks::{MarkSize, kind_icon};
use crate::kit::over::Popover;
use crate::kit::{Dialog, Field, Tone, digits, icon_button};
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::screens::rail;
use crate::screens::shared::marks::pull_request_pill;
use crate::screens::window::{out, tabs};
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// The most letters of a name.
const NAME_MAX: usize = 60;
const NAME: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(21.0);
/// What is not the window with the keyboard is dimmed.
const BEHIND: f32 = 0.6;
/// In a head narrower than each, in turn: the crew has a line of its own; with several groups only the pull requests are
/// said beside it; the first group alone has names; none has.
const TWO_LINES: f32 = 832.0;
const CROWDED: f32 = 704.0;
const TIGHT: f32 = 480.0;
const TIGHTEST: f32 = 400.0;
/// The marks shown of a group.
const MARKS: usize = 3;
const CODE: TextStyle = TextStyle::new(11.5, sizes::MEDIUM).mono();

pub(super) fn head(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let behind = shown.several && !shown.active;
    let two = shown.width <= TWO_LINES;
    // drawn without what they open: that is over the whole window
    let mut layer = vec![];
    let crew = crew_row(app, shown, cx, &mut layer);
    let in_tabs = in_tabs(app, shown);
    let mut first = row().key("first").w_full().h(sizes::HEIGHT).gap(8.0).items_center().children((!in_tabs).then(|| title(app, shown)));
    first = first.child(row().key("tags").grow(1.0).min_w(0.0).child(rail::session_tags(app, &shown.run.id, cx)));
    let mut rows = col().w_full().px(14.0).gap(3.0);
    if in_tabs {
        let named = shown.view.rename.as_ref().map(|edit| row().grow(1.0).child(row().w(320.0).max_w_full().child(name_field(&shown.run.id, edit).build(theme))));
        let bar = row().w_full().h(tabs::HEIGHT).gap(8.0).items_center().child(named.unwrap_or_else(|| tabs::bar(app, shown.from, false, cx))).child(controls(app, shown));
        let said = if two { col().gap(3.0).child(first).child(crew.w_full().justify_between()) } else { col().child(first.child(crew)) };
        let said = said.w_full().pl(4.0).pr(6.0);
        let heading = el().absolute(0.0, 0.0).size(1.0, 1.0).role("heading").label(name_of(shown.run));
        rows = col().w_full().pl(8.0).pr(4.0).gap(4.0).child(heading).child(bar).child(if behind { said.opacity(BEHIND) } else { said });
    } else if two {
        rows = rows.child(first.child(controls(app, shown))).child(crew.w_full().justify_between());
    } else {
        rows = rows.child(first.child(crew).child(controls(app, shown)));
    }
    // the tabs are as clear in every window
    if behind && !in_tabs {
        rows = rows.opacity(BEHIND);
    }
    let mut head = col()
        .key(format!("room-head-{}", shown.run.id))
        .w_full()
        .pt(if in_tabs { 8.0 } else { 10.0 })
        .pb(10.0)
        .fill(if shown.several && shown.active { c.head_active } else { c.head })
        .child(rows);
    if shown.detached {
        // alone in its window, its head is the title bar
        head = head.window_drag();
    } else if shown.several {
        let zoomed = shown.from.to_owned();
        head = head.on_double_press(move |app: &mut Atrium, tx: &mut Tx| zoom(app, &zoomed, tx));
    }
    col().key("head").w_full().child(head).child(el().w_full().h(1.0).fill(c.tint_2))
}

/// The bar of the tabs is in the place of its title.
fn in_tabs(app: &Atrium, shown: &Shown) -> bool {
    app.state.desk.tabbed() && !shown.detached
}

fn tone_and_words(app: &Atrium, shown: &Shown) -> (Color, String) {
    let c = &app.look.theme.colors;
    let words = &t().teams;
    let (run, people) = (shown.run, &shown.view.people);
    let (sessions, seen) = (app.state.sessions(), app.state.store.seen());
    if run.ended == Some(true) {
        return (c.text_muted, words.salon.ended.to_owned());
    }
    if run.halted != Some(true)
        && let Some(waiting) = people.iter().find(|person| person.asks_go)
    {
        return (c.permission, (words.list.waits_for_you)(&waiting.name));
    }
    let progress = run_progress(run, sessions, seen);
    let who = names(people, &progress.members);
    let list = &words.list.progress;
    let status = run_state(Some(run), sessions, seen);
    let asks = match progress.reason {
        RunReason::Permission => (list.permission)(&who),
        RunReason::Question => (list.question)(&who),
        RunReason::Go => (list.go)(&who),
        RunReason::Blocked => (list.blocked)(&who),
        RunReason::Interrupted => (list.interrupted)(&who),
        RunReason::Answer => (list.answer)(&who),
        RunReason::Ko => (list.ko)(&who),
        RunReason::Waiting => (list.waiting)(&who),
        _ => String::new(),
    };
    match status {
        RunState::Asking => (c.permission, asks),
        RunState::Waiting => (c.text_muted, asks),
        RunState::Halted => (c.error, words.states.halted.to_owned()),
        RunState::Failed => {
            let failed = failed_member(run).map(|member| names(people, std::slice::from_ref(&member.member_id)));
            (c.error, failed.map_or_else(|| words.states.failed.to_owned(), |failed| (words.run.waits_failed)(&failed)))
        }
        RunState::Working => {
            let agents = run_sessions(run, sessions).iter().filter(|own| matches!(own.state, SessionState::Work | SessionState::Starting)).count();
            (c.working, (words.salon.working)((agents + run.members.iter().filter(|member| script_runs(member)).count()) as f64))
        }
        RunState::Resting if !run.members.is_empty() && run.members.iter().all(|member| matches!(member.step, MemberStep::Done | MemberStep::Failed)) => {
            (c.reply, words.salon.finished.to_owned())
        }
        RunState::Resting => (c.text_muted, words.states.resting.to_owned()),
    }
}

/// Where the run stands, a dot, then its name, which a double click writes over.
fn title(app: &Atrium, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &shown.run.id;
    if let Some(edit) = &shown.view.rename {
        return row().key("title").w(196.0).child(name_field(id, edit).build(theme));
    }
    let (tone, said) = tone_and_words(app, shown);
    let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: tone.alpha(0.18), inset: false };
    let mut dot = el().size(6.0, 6.0).radius(3.0).fill(tone);
    if tone == c.working {
        dot = dot.box_shadow(halo);
    }
    let dot = el().key(format!("room-state-{id}")).role("img").label(said.clone()).help(said).size(14.0, 14.0).center().child(dot);
    let renamed = id.clone();
    let name = name_of(shown.run);
    let words = text(name.clone()).font(NAME).color(c.text).truncate().shrink().min_w(0.0);
    let name = row().key(format!("room-name-{id}")).role("heading").label(name).shrink().min_w(0.0).child(words).help(t().session.detail.rename_hint);
    row()
        .key("title")
        .shrink()
        .min_w(68.0)
        .max_w_frac(0.45)
        .gap(8.0)
        .items_center()
        .child(dot)
        .child(name.on_double_press(move |app: &mut Atrium, tx: &mut Tx| write_name(app, &renamed, tx)))
}

fn name_field(id: &str, edit: &TextEdit) -> Field {
    let [edited, sent, left, keys] = [(); 4].map(|()| id.to_owned());
    Field::new(format!("rename-{id}"), t().session.detail.new_name, edit)
        .on_edit(move |app: &mut Atrium| app.room.edit(&edited, |view| view.rename.as_mut()))
        .on_submit(move |app: &mut Atrium, tx: &mut Tx| send_name(app, &sent, tx))
        .on_blur(move |app: &mut Atrium, _: &mut Tx| stop_writing(app, &left))
        .on_key(move |app: &mut Atrium, event: &KeyEvent, _: &mut Tx| {
            // during a composition, Escape is its own
            let composing = app.room.views.get(&keys).and_then(|view| view.rename.as_ref()).is_some_and(|edit| edit.preedit().is_some());
            let leaves = event.key == Key::Escape && !composing;
            if leaves {
                stop_writing(app, &keys);
            }
            leaves
        })
}

fn write_name(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(name) = find_run(app, id).map(name_of) else { return };
    if let Some(view) = app.room.views.get_mut(id) {
        let mut edit = TextEdit::new(js::head(&name, NAME_MAX));
        let end = edit.text.len();
        edit.set_selection(0, end);
        view.rename = Some(edit);
        tx.focus_when_shown(format!("rename-{id}"), false);
    }
}

fn stop_writing(app: &mut Atrium, id: &str) {
    if let Some(view) = app.room.views.get_mut(id) {
        view.rename = None;
    }
}

fn send_name(app: &mut Atrium, id: &str, tx: &mut Tx) {
    let Some(typed) = app.room.views.get(id).and_then(|view| view.rename.as_ref()).map(|edit| edit.text.clone()) else { return };
    let name = js::head(js::trim(&typed), NAME_MAX);
    let same = name.is_empty() || find_run(app, id).is_none_or(|run| name_of(run) == name);
    // not sent, and said: what was typed stays
    if same || app.act(tx, |desk| desk.send(&ClientMessage::RenameTeamRun { run_id: id.to_owned(), name })) {
        stop_writing(app, id);
    }
}

fn zoom(app: &mut Atrium, session: &str, tx: &mut Tx) {
    let zoomed = app.state.desk.ui().zoomed.as_deref() == Some(session);
    app.act(tx, |desk| desk.zoom((!zoomed).then_some(session)));
}

/// Those that need the user, failed or are at work, how many are done, what is quick to know, and the tabs of a narrow room.
fn crew_row(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> El {
    let id = &shown.run.id;
    let width = shown.width;
    let seen = app.state.store.seen();
    let crew: Vec<_> = shown.view.people.iter().map(|person| (person, person.own(app.state.sessions()))).map(|(person, own)| (person, own, standing(person, own, seen))).collect();
    let mut line = row().key(format!("crew-row-{id}")).h(sizes::HEIGHT).gap(6.0).items_center();
    let mut groups = 0;
    for state in [Standing::Asking, Standing::Failed, Standing::Working] {
        let own: Vec<_> = crew.iter().filter(|(.., each)| *each == state && shown.run.ended != Some(true)).map(|(person, own, _)| (*person, *own)).collect();
        if !own.is_empty() {
            line = line.child(group(app, id, state, &own, width > TIGHTEST && (groups == 0 || width > TIGHT)));
            groups += 1;
        }
    }
    line = line.child(count(app, shown, &crew, cx, layer));
    let quick = quick(app, shown, width <= TIGHT || (width <= CROWDED && groups > 1), cx, layer);
    let mut all = row().key("crew").gap(8.0).items_center().child(line).children(quick);
    if !shown.split {
        let on = shown.side == PanelView::Flow && shown.flow;
        let words = &t().session.feed;
        let session = shown.from.to_owned();
        let tabs = [("thread", words.conversation, icons::message()), ("flow", words.flow_tab, icons::pipeline())];
        let faces = tabs.into_iter().map(|(name, label, icon)| super::Tab { name, label: label.to_owned(), icon, count: 0, live: false }).collect();
        all = all.child(super::tabs(&format!("room-tabs-{id}"), words.tabs, faces, usize::from(on), false, &app.look.theme, move |app, at, tx| {
            app.act(tx, |desk| desk.set_panel(&session, if at == 0 { PanelView::Thread } else { PanelView::Flow }));
        }));
    }
    all
}

/// Some of the crew that stand alike: their marks, and the name of one alone or how many they are.
fn group(app: &Atrium, id: &str, state: Standing, own: &[(&Person, Option<&Session>)], named: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.salon;
    let (tone, said) = match state {
        Standing::Asking => (c.permission, words.asking),
        Standing::Failed => (c.error, words.failing),
        _ => (c.working, words.working),
    };
    let many = own.len() > 1;
    let name = |words: String| text(words).font(sizes::LABEL).color(tone).truncate().max_w(144.0);
    let marks = own.iter().take(MARKS).map(|(person, session)| {
        let label = [person.name.clone(), standing_words(person, *session, app.state.store.seen())].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
        // its icon in the colour of the group, with no tile
        let kind = atrium_core::state::teams::agents::mark_kind([person.name.as_str(), person.job.as_str()]);
        let icon = if person.script.is_some() { icons::terminal() } else { kind_icon(&format!("{kind:?}").to_lowercase()) };
        let mark = row().size(20.0, 20.0).center().child(icons::sized(icon, sizes::ICON_SM).color(tone));
        let mut body = row().key(format!("crew-{}", person.id)).gap(4.0).items_center().radius(if many { sizes::RADIUS_SM } else { sizes::RADIUS_MD }).child(mark);
        if !many {
            body = body.h(sizes::HEIGHT).pl(6.0).pr(if named { 10.0 } else { 6.0 }).children(named.then(|| name(person.name.clone())));
        }
        let reaches = session.is_some() || person.script.is_some();
        body = body.hover_fill(tone.alpha(0.1)).help(label.clone()).focus_ring(2.0, 2.0, c.focus);
        let body = if reaches { body.cursor(Cursor::Pointer) } else { body };
        headless::Button::new(body).label(label).aria_disabled(!reaches).on_press(open_person(id, &person.id)).build()
    });
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: tone.alpha(0.18), inset: true };
    let mut whole = row()
        .key(format!("crew-group-{state:?}-{id}"))
        .h(sizes::HEIGHT)
        .shrink()
        .min_w(0.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .fill(tone.alpha(0.1))
        .box_shadow(edge)
        .children(marks.collect::<Vec<_>>());
    if many {
        let count = (said)(own.len() as f64);
        let toggled = id.to_owned();
        let body = row().key(format!("crew-all-{state:?}-{id}")).h(20.0).pl(4.0).pr(6.0).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer);
        let body = body.hover_fill(tone.alpha(0.1)).focus_ring(2.0, 2.0, c.focus).child(name(if named { count.clone() } else { own.len().to_string() }));
        whole = whole.px(4.0).child(headless::Button::new(body).label(count).on_press(move |app: &mut Atrium, tx: &mut Tx| toggle(app, &toggled, Opened::Crew, tx)).build());
    }
    if state == Standing::Working {
        let light =
            [(0.0, tone.alpha(0.0)), (0.64, tone.alpha(0.0)), (0.76, tone.alpha(0.4)), (0.86, tone.mix(c.text, 0.3).alpha(0.7)), (0.94, tone.alpha(0.0)), (1.0, tone.alpha(0.0))];
        whole = whole.child(fibre(&light, 1.0, sizes::RADIUS_MD, 3.2));
    }
    whole
}

fn toggle(app: &mut Atrium, run: &str, what: Opened, tx: &Tx) {
    let open = app.room.open.as_ref().is_some_and(|open| open.run == run && open.what == what);
    app.room.open = (!open).then(|| super::Over { run: run.to_owned(), window: tx.window_key().map(str::to_owned), what });
}

fn opened(app: &Atrium, run: &str, what: &Opened) -> bool {
    app.room.open.as_ref().is_some_and(|open| open.run == run && open.what == *what)
}

/// "2/5", which lists everyone.
fn count(app: &Atrium, shown: &Shown, crew: &[(&Person, Option<&Session>, Standing)], _: &Cx<Atrium>, layer: &mut Vec<El>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let id = &shown.run.id;
    let all = shown.run.members.len();
    let done = shown.run.members.iter().filter(|member| member.step == MemberStep::Done).count();
    let open = opened(app, id, &Opened::Crew);
    let ink = if open { c.text } else { c.text_muted };
    let said = (words.pipes.progress)(done as f64, all as f64);
    let toggled = id.clone();
    let body = row()
        .key(format!("crew-{id}"))
        .h(sizes::HEIGHT)
        .pl(8.0)
        .pr(6.0)
        .gap(3.0)
        .items_center()
        .radius(sizes::RADIUS_MD)
        .hover_group()
        .hover_fill(c.tint_2)
        .cursor(Cursor::Pointer);
    let body = if open { body.fill(c.tint_2) } else { body };
    let body = body.focus_ring(2.0, 2.0, c.focus).help(said.clone());
    let body = body.child(digits(text(format!("{done}/{all}")).font(sizes::LABEL)).color(ink).group_color(c.text));
    let body = body.child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(ink).group_color(c.text));
    let button = headless::Button::new(body).label(words.salon.members).description(said).on_press(move |app: &mut Atrium, tx: &mut Tx| toggle(app, &toggled, Opened::Crew, tx));
    let button = button.build().expanded(open).has_popup(HasPopup::Menu);
    let list = || {
        let title = text(words.salon.private_sessions).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD).lh(16.5)).color(c.text_faint);
        let title = row().px(10.0).pt(6.0).pb(4.0).child(title);
        col().w(262.0).child(title).children(crew.iter().map(|(person, own, state)| member(app, id, person, *own, *state)))
    };
    Popover::new(&format!("crew-menu-{id}"), words.salon.members, button, open).on_close(|app: &mut Atrium, _| app.room.open = None).content(list).build(theme, layer)
}

/// Someone in the list of everyone.
fn member(app: &Atrium, id: &str, person: &Person, own: Option<&Session>, state: Standing) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let reaches = own.is_some() || person.script.is_some();
    let said = standing_words(person, own, app.state.store.seen());
    let ink = match state {
        Standing::Asking => c.permission,
        Standing::Failed => c.error,
        Standing::Working => c.working,
        _ => c.text_muted,
    };
    let job = text(person.job.clone()).font(TextStyle::new(10.0, sizes::REGULAR).lh(15.0)).color(c.text_muted).truncate().shrink().min_w(0.0);
    let name = row().grow(1.0).min_w(0.0).gap(6.0).items_baseline().child(text(person.name.clone()).font(sizes::LABEL).color(c.text)).child(job);
    let body = row().key(format!("member-{}", person.id)).w_full().h(sizes::HEIGHT).px(8.0).gap(8.0).items_center().radius(sizes::RADIUS_SM);
    let body = body.child(face(&format!("member-{}-mark", person.id), person, MarkSize::Sm, theme)).child(name).child(text(said.clone()).font(sizes::SMALL).color(ink));
    let body = if reaches { body.hover_fill(c.tint_2).cursor(Cursor::Pointer).focus_ring(2.0, -2.0, c.focus) } else { body.opacity(0.5) };
    let opens = open_person(id, &person.id);
    let press = move |app: &mut Atrium, tx: &mut Tx| {
        app.room.open = None;
        opens(app, tx);
    };
    let label = [person.name.as_str(), &person.job, &said].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ");
    headless::Button::new(body).label(label).disabled(!reaches).on_press(press).build().role("menuitem")
}

/// The branch of the run, the pull requests of its sessions and the lines changed. With other windows beside, all but the
/// first are behind how many they are. `few`: there is room for the pull requests alone.
fn quick(app: &Atrium, shown: &Shown, few: bool, cx: &mut Cx<Atrium>, layer: &mut Vec<El>) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &shown.run.id;
    let (files, added, removed) = shown.view.changes;
    let branch = shown.lead.worktree.as_ref().filter(|_| !few);
    let changed = files > 0 && !few;
    let pulls: Vec<_> =
        run_sessions(shown.run, app.state.sessions()).into_iter().filter_map(|own| Some((own.id.as_str(), own.pull_requests.as_deref().filter(|all| !all.is_empty())?))).collect();
    let folds = shown.several && usize::from(branch.is_some()) + pulls.len() + usize::from(changed) > 2;
    let mut chips: Vec<El> = vec![];
    // the cards of the pull requests, over the list they may be opened from
    let mut cards = vec![];
    if let Some(worktree) = branch {
        let name = text(worktree.branch.clone()).font(CODE).color(c.text_secondary).truncate().max_w(126.0);
        let chip = row().key(format!("room-branch-{id}")).role("img").label(worktree.branch.clone()).help(worktree.branch.clone()).h(20.0).px(6.0).gap(6.0).items_center();
        chips.push(chip.child(icons::sized(icons::branch(), sizes::ICON_SM).color(c.text_muted)).child(name));
    }
    for (session, all) in pulls {
        let folded = folds && !chips.is_empty();
        chips.extend(pill(app, id, session, folded, all, cx, &mut cards));
    }
    if changed {
        let count = |sign: &str, count: u64, ink: Color| text(format!("{sign}{}", short_count(locale(), count))).font(CODE).color(ink);
        let label = (t().session.changes.line_counts)(added as f64, removed as f64);
        let session = shown.from.to_owned();
        let on = shown.asked == PanelView::Changes;
        let mut chip = row().key(format!("room-changes-{id}")).h(20.0).px(6.0).gap(7.0).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).hover_fill(c.tint_2);
        if on {
            chip = chip.fill(c.tint_2);
        }
        let chip = chip.focus_ring(2.0, 2.0, c.focus).help(label.clone()).child(count("+", added, c.reply)).child(count("−", removed, c.error));
        chips.push(
            headless::Button::new(chip)
                .label(label)
                .pressed(on)
                .on_press(move |app: &mut Atrium, tx: &mut Tx| app.act(tx, |desk| desk.set_panel(&session, PanelView::Changes)))
                .build(),
        );
    }
    if folds {
        let rest = chips.split_off(1);
        let words = (t().focus.more)(rest.len() as f64);
        let over = |open: &super::Over| open.run == *id && matches!(open.what, Opened::Chips | Opened::PullRequests { folded: true, .. });
        let open = app.room.open.as_ref().is_some_and(over);
        let toggled = id.clone();
        let body = row()
            .key(format!("room-more-chips-{id}"))
            .h(20.0)
            .px(6.0)
            .items_center()
            .radius(sizes::RADIUS_XS)
            .cursor(Cursor::Pointer)
            .hover_fill(c.tint_2)
            .focus_ring(2.0, 2.0, c.focus);
        let body = body.help(t().focus.more_title).child(digits(text(words.clone()).font(sizes::LABEL).color(c.text_muted)));
        let button = headless::Button::new(body).label(words).on_press(move |app: &mut Atrium, tx: &mut Tx| toggle(app, &toggled, Opened::Chips, tx)).build().expanded(open);
        let more = Popover::new(&format!("room-chips-{id}"), t().focus.more_title, button, open).on_close(|app: &mut Atrium, _| app.room.open = None);
        chips.push(more.content(move || col().gap(4.0).padding(4.0).children(rest)).build(theme, layer));
    }
    layer.append(&mut cards);
    if chips.is_empty() {
        return None;
    }
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    Some(row().key(format!("room-chips-line-{id}")).h(sizes::HEIGHT_SMALL).px(2.0).items_center().radius(sizes::RADIUS_SM).fill(c.tint_1).box_shadow(edge).children(chips))
}

fn pill(app: &Atrium, run: &str, session: &str, folded: bool, all: &[PullRequestLink], cx: &Cx<Atrium>, layer: &mut Vec<El>) -> Option<El> {
    let what = Opened::PullRequests { session: session.to_owned(), folded };
    let open = opened(app, run, &what);
    let (toggled, stopped) = (run.to_owned(), session.to_owned());
    let press = move |app: &mut Atrium, on: bool, tx: &mut Tx| {
        // closed, it goes back to the list it was opened from
        let next = if on { Some(what.clone()) } else { folded.then_some(Opened::Chips) };
        app.room.open = next.map(|what| super::Over { run: toggled.clone(), window: tx.window_key().map(str::to_owned), what });
    };
    let stop = move |app: &mut Atrium, url: &str, unlink: bool, tx: &mut Tx| {
        let message = ClientMessage::PullRequest { session_id: stopped.clone(), url: url.to_owned(), watched: false, unlink };
        app.act(tx, |desk| desk.send(&message));
    };
    pull_request_pill(&format!("room-pr-{session}"), all, open, &app.look.theme, cx, layer, press, stop)
}

/// What is open under the head, drawn over the whole window.
pub(super) fn overlay(app: &Atrium, shown: &Shown, cx: &mut Cx<Atrium>) -> El {
    let mut layer = vec![];
    drop(crew_row(app, shown, cx, &mut layer));
    el().absolute(0.0, 0.0).w_full().h_full().children(layer)
}

/// The icon of a control alone, a size above the ones beside words.
fn large(icon: El, ink: Color, over: Color) -> El {
    row().center().child(icons::sized(icon, sizes::ICON_MD).color(ink).group_color(over))
}

fn controls(app: &Atrium, shown: &Shown) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().session.detail;
    let id = &shown.run.id;
    let resting = run_state(Some(shown.run), app.state.sessions(), app.state.store.seen()) == RunState::Resting;
    let mut controls = row().key("controls").pl(4.0).gap(4.0);
    if !resting && allowed(app, "haltTeamRun") {
        let halted = shown.run.halted == Some(true);
        let run = &t().teams.run;
        let icon = if halted { large(icons::play(), c.text_muted, c.text) } else { large(icons::stop(), c.error, c.error) };
        let button = icon_button(format!("halt-{id}"), if halted { run.r#continue } else { run.stop }, icon).help(if halted { run.r#continue } else { run.stop_hint });
        controls = controls.child(button.on_press(hold(id, halted)).build(theme));
    }
    let more = icon_button(format!("room-more-{id}"), words.more, large(icons::more(), c.text_muted, c.text)).build(theme);
    let items = Rc::new(MenuOf { run: id.clone(), from: shown.from.to_owned(), several: shown.several, detached: shown.detached });
    let closed = shown.from.to_owned();
    let in_tabs = in_tabs(app, shown);
    let hides = if in_tabs { t().focus.open_tabs.close_window } else { words.hide };
    let close = icon_button(format!("room-close-{id}"), if shown.detached { t().common.out.close } else { hides }, large(icons::close(), c.text_muted, c.text));
    let close = close.on_press(move |app: &mut Atrium, tx: &mut Tx| if in_tabs { app.act(tx, |desk| desk.close_window(&closed)) } else { super::hide(app, &closed, tx) });
    controls.child(menu_under(format!("room-more-{id}"), more, move |app| menu(app, &items))).children((!in_tabs || shown.several).then(|| close.build(theme)))
}

/// Stops a run, or lets it go on.
pub(super) fn hold(run: &str, halted: bool) -> impl Fn(&mut Atrium, &mut Tx) + 'static {
    let run_id = run.to_owned();
    move |app: &mut Atrium, tx: &mut Tx| {
        let run_id = run_id.clone();
        let message = if halted { ClientMessage::ContinueTeamRun { run_id } } else { ClientMessage::HaltTeamRun { run_id } };
        app.act(tx, |desk| desk.send(&message));
    }
}

struct MenuOf {
    run: String,
    from: String,
    several: bool,
    detached: bool,
}

fn menu(app: &Atrium, of: &MenuOf) -> MenuItems {
    let words = &t().session.detail;
    let salon = &t().teams.salon;
    let mut menu = MenuItems::new(words.more);
    let Some(run) = find_run(app, &of.run) else { return menu };
    let own = || (of.run.clone(), of.from.clone());
    let ended = run.ended == Some(true);
    let (id, _) = own();
    menu = menu.item(Item::new(words.rename).key("rename").icon(icons::pencil()).help(words.rename_hint).on_select(move |app: &mut Atrium, tx| write_name(app, &id, tx)));
    if of.several {
        let zoomed = app.state.desk.ui().zoomed.as_ref() == Some(&of.from);
        let (_, from) = own();
        let item = if zoomed { Item::new(words.unzoom).icon(icons::minimize()).help(words.unzoom_title) } else { Item::new(words.zoom).icon(icons::maximize()) };
        menu = menu.item(item.key("zoom").on_select(move |app: &mut Atrium, tx| zoom(app, &from, tx)));
    }
    if !of.detached {
        let target = OutTarget::Session { session_id: of.from.clone() };
        let out = Item::new(t().common.out.pop_out).key("pop-out").icon(icons::pop_out());
        menu = menu.item(out.on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.pop_out(&target))));
    }
    let searching = app.room.views.get(&of.run).is_some_and(|view| view.find.is_some());
    let (id, from) = own();
    let search = Item::new(if searching { words.search_close } else { words.search }).key("search").icon(icons::search()).shortcut(search_keys(app));
    menu = menu.item(search.on_select(move |app: &mut Atrium, tx| if searching { super::close_find(app, &id, tx) } else { super::find(app, &id, &from, tx) }));
    if !ended && allowed(app, "teamSecrets") {
        let (id, _) = own();
        menu = menu.item(Item::new(words.keys).key("keys").icon(icons::key()).on_select(move |app: &mut Atrium, tx| {
            super::ask(app, &id, Asked::Keys(Box::default()), tx);
            tx.focus_when_shown("secret-name-0", false);
        }));
    }
    let team = run.team_id.clone();
    if app.state.teams.pipelines().teams.iter().any(|each| each.id == team) {
        menu = menu.item(
            Item::new(salon.edit_flow).key("edit-flow").icon(icons::pipeline()).on_select(move |app: &mut Atrium, tx| app.act(tx, |desk| desk.open_teams(true, Some(&team)))),
        );
    }
    if !ended {
        let (run_id, from) = own();
        menu = menu.item(Item::new(words.rest).key("rest").icon(icons::rest()).help(salon.rest_title).on_select(move |app: &mut Atrium, tx| {
            // not sent, and said: the group stays in sight
            if app.act(tx, |desk| desk.send(&ClientMessage::StopTeamRun { run_id: run_id.clone() })) {
                super::hide(app, &from, tx);
            }
        }));
    }
    let (id, _) = own();
    menu.item(
        Item::new(words.switch_off).key("off").icon(icons::power()).danger(true).apart(false).on_select(move |app: &mut Atrium, tx| super::ask(app, &id, Asked::SwitchOff, tx)),
    )
}

/// The keys of the search, as the user set them.
fn search_keys(app: &Atrium) -> String {
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let mac = cfg!(target_os = "macos");
    let names = KeyNames { r#mod: platform::modifier(mac).into(), alt: platform::option(mac).into(), shift: platform::shift(mac).into(), mac };
    let keys = resolve_shortcuts(&own).get("threadSearch").map(|combo| combo_keys(combo, &names)).unwrap_or_default();
    keys.join(if mac { "" } else { "+" })
}

/// Asks before a run is switched off for good.
pub(super) fn switch_off(app: &Atrium, run: &TeamRun, from: &str, cx: &Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let id = &run.id;
    let words = &t().teams.salon;
    let detail = &t().session.detail;
    let text = text(words.switch_off_text).font(sizes::BODY).color(theme.colors.text_muted).wrap().w_full();
    let cancel = crate::kit::Button::new(format!("switch-off-cancel-{id}"), detail.cancel).on_press(|app: &mut Atrium, _: &mut Tx| app.room.asked = None);
    let (run_id, from) = (id.clone(), from.to_owned());
    let off = crate::kit::Button::new(format!("switch-off-{id}"), detail.switch_off).tone(Tone::Danger).on_press(move |app: &mut Atrium, tx: &mut Tx| {
        // not sent, and said: it is still asked
        if app.act(tx, |desk| desk.send(&ClientMessage::ForgetTeamRun { run_id: run_id.clone() })) {
            app.room.asked = None;
            super::hide(app, &from, tx);
        }
    });
    Dialog::new(&format!("switch-off-ask-{id}"), &(words.switch_off_question)(&name_of(run)))
        .on_close(|app: &mut Atrium, _| app.room.asked = None)
        .child(text)
        .actions([cancel.build(theme), off.build(theme).autofocus()])
        .build(theme, cx.window_size())
}

/// Over the thread of one agent: back to its group, and the button that stops the run.
pub(super) fn bar(app: &Atrium, run: &TeamRun, session: &Session, halt: El) -> El {
    let theme: &Theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams;
    let halted = run.halted == Some(true);
    let name = name_of(run);
    let said = (words.bar.back)(&name);
    let (run_id, from, lead) = (run.id.clone(), session.id.clone(), run.lead_session_id.clone().unwrap_or_else(|| session.id.clone()));
    let back = row().key(format!("bar-back-{}", run.id)).h(sizes::HEIGHT).pl(4.0).pr(8.0).gap(4.0).items_center().shrink().min_w(0.0).radius(sizes::RADIUS_MD).hover_group();
    let back = back.hover_fill(c.panel_active).cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
    let back = back.child(icons::sized(icons::chevron_left(), sizes::ICON_SM).color(c.text_secondary).group_color(c.text));
    let label = text(said.clone()).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(19.5)).color(c.text_secondary).group_color(c.text).truncate().shrink().min_w(0.0);
    let back = headless::Button::new(back.child(label)).label(said).on_press(move |app: &mut Atrium, tx: &mut Tx| out::team_tab(app, &run_id, &from, None, &lead, tx));
    let note = text(if halted { words.states.halted } else { words.bar.private }).font(sizes::SMALL).color(if halted { c.error } else { c.text_faint });
    let line = row().role("navigation").label(name).w_full().px(12.0).py(4.0).gap(10.0).items_center().child(back.build()).child(el().grow(1.0)).child(note).child(halt);
    col().w_full().child(line).child(el().w_full().h(1.0).fill(c.panel_divider))
}
