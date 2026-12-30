//! The launcher as it is drawn: its title, the box, what is said under it, and the conversations to go on with.

use rune::{Color, Cursor, Cx, El, Key, KeyEvent, ScrollSpec, Shadow, TextDecoration, TextStyle, Tx, col, el, row, text, text_input};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::{age, folder_name, home_relative};
use snowkite_core::help::platform::{modifier, option};
use snowkite_core::protocol::{Conversation, FolderRepo, MachineState, Preferences};
use snowkite_core::rules::shortcuts::{KeyNames, ShortcutAction, combo_keys, resolve_shortcuts};
use snowkite_core::rules::worktrees::{BRANCH_PREFIX, work_slug};
use snowkite_core::state::accounts::agents::agent_name;
use snowkite_core::state::desk::NewSessionDraft;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::list::machines::on_computer;
use snowkite_core::words::t;

use super::choice::{self, Choice};
use snowkite_core::state::store::drafts::LAUNCHER_DRAFT;

use super::{FIELD, choose_machine, choose_who, dictated, insert, keep, pick_conversation, start, tune};
use crate::icons::fibre::fibre;
use crate::icons::marks::{agent_logo, snowkite};
use crate::kit::choices::segmented;
use crate::kit::shown::{kbd, skeleton_rows};
use crate::kit::{self, Button, Tone, digits, icon_button, ring, switch};
use crate::screens::composer::r#box::{self as message_box, drop_overlay};
use crate::screens::composer::dictation;
use crate::screens::conversation::message::quotes;
use crate::screens::menus::{FolderMenuProps, Item, MenuItems, PersonPickerProps, Tuning, folder_menu, menu_under, tune_menu, who_picker};
use crate::screens::rail::saved_tags;
use crate::screens::shared::marks::{snippet, tag_chips};
use crate::screens::window::stack;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

const RESUME_SHOWN: usize = 6;
/// The branches are to be cleaned from this many merged ones on.
const TO_TIDY: u64 = 3;
/// The widest the launcher is, and up to where it is laid out as in a column.
const WIDTH: f32 = 736.0;
const COMPACT: f32 = 544.0;
/// Under this the choice of the model says nothing of the permissions.
const SHORT: f32 = 576.0;
const MONO: TextStyle = TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM).lh(sizes::TEXT_XS * sizes::LEADING).mono();

/// A new session, in the place of the sessions or in a slot beside them. `replacing`: the name of the session whose
/// place it will take, when there is no room for one more.
pub fn launcher(app: &Snowkite, replacing: Option<&str>, cx: &mut Cx<Snowkite>) -> El {
    if !app.new_session.drawn.replace(true)
        && let Some(waker) = &app.waker
    {
        // a request waits for it
        waker();
    }
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let now = Choice::of(app);
    let [width, height] = cx.layout_size("launcher").unwrap_or([WIDTH, 0.0]);
    // the page counts the window's own height
    let frame = Frame { compact: width <= COMPACT, short: width <= SHORT, low: cx.window_height() <= 640.0 };
    let (top, side, bottom) = match (frame.low, frame.compact) {
        (true, compact) => (20.0, if compact { 16.0 } else { 24.0 }, 20.0),
        (_, true) => (20.0, 16.0, 20.0),
        _ => ((cx.window_height() * 0.08).clamp(24.0, 72.0), 24.0, (cx.window_height() * 0.06).clamp(24.0, 48.0)),
    };
    let mut page = col().key("launcher-page").w_full().max_w(WIDTH).min_h(height).justify_center().pt(top).px(side).pb(bottom).gap(if frame.compact { 10.0 } else { 12.0 });
    page = page.child(intro(replacing, frame, theme)).child(field_box(app, &now, frame, cx));
    let note = now.note();
    if !note.is_empty() {
        page =
            page.child(el().key("launcher-note").px(8.0).role("status").label(note.clone()).child(text(note).font(sizes::SMALL).color(c.text_muted).wrap().w_full().a11y_hidden()));
    }
    page = page.children(under(app, &now, frame));
    if let Some(repo) = now.repo.filter(|repo| !now.resuming() && now.team.is_none() && repo.merged >= TO_TIDY) {
        page = page.child(tidy(&now, repo, theme));
    }
    if now.team.is_none() && now.away.is_none() {
        page = page.child(resume(app, &now, frame, cx));
    }
    let body = col().key("launcher-scroll").w_full().h_full().items_center().scroll(ScrollSpec::default()).child(page);
    let mut card = el().key("launcher").role("complementary").label(words.label).w_full().h_full().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG);
    card = card.on_key_preview(escape).linear_gradient(std::f32::consts::PI, theme.work_fill()).border(sizes::BORDER, c.border).child(body);
    // in tabs, its tab has the cross
    if app.state.desk.ui().launcher_open && !stack::in_a_tab(app) {
        let close = icon_button("launcher-close", words.close, icons::close()).on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.close_launcher()));
        card = card.child(row().key("launcher-corner").pin(None, Some(if frame.compact { 9.0 } else { 12.0 }), Some(12.0), None).child(close.build(theme)));
    }
    card.child(drop_overlay(app, LAUNCHER_DRAFT, cx).key("launcher-drop"))
}

/// Escape is for the window, but in the middle of a composition: a field would keep it for itself.
fn escape(app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx) -> bool {
    let composing = [&app.new_session.edit, &app.new_session.find].iter().any(|edit| edit.preedit().is_some());
    // with a list open over the field, Escape closes the list
    let listed = message_box::suggesting(app, LAUNCHER_DRAFT).is_some();
    event.key == Key::Escape && !composing && !listed && crate::key(app, event, tx)
}

/// How much room it has.
#[derive(Clone, Copy)]
struct Frame {
    /// a column among others
    compact: bool,
    short: bool,
    /// a window with little height
    low: bool,
}

fn intro(replacing: Option<&str>, frame: Frame, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let (side, mark, radius) = if frame.compact { (40.0, 22.0, sizes::RADIUS_MD) } else { (48.0, 26.0, sizes::RADIUS_LG) };
    let light = [(0.0, c.text.alpha(0.0)), (0.7, c.text.alpha(0.0)), (0.8, c.text.alpha(0.15)), (0.88, c.text.alpha(0.85)), (0.93, c.text.alpha(0.0)), (1.0, c.text.alpha(0.0))];
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let shade = Shadow { y: 8.0, blur: 24.0, spread: -8.0, color: c.shade_3, inset: false, ..edge };
    let mark =
        el().size(side, side).center().radius(radius).fill(c.tint_1).box_shadow(shade).box_shadow(edge).child(snowkite(mark).color(c.text)).child(fibre(&light, 1.0, radius, 4.0));
    let size = if frame.compact || frame.low { sizes::TEXT_XL } else { 28.0 };
    let title = text(words.title).font(TextStyle::new(size, sizes::SEMIBOLD).lh(size * 1.2).tracking(size * -0.025)).color(c.text).wrap();
    let title = el().role("heading").label(words.title).child(title.a11y_hidden());
    let mut intro = col().key("launcher-intro").w_full().items_center().gap(if frame.compact { 12.0 } else { 16.0 });
    intro = intro.pb(if frame.low {
        4.0
    } else if frame.compact {
        8.0
    } else {
        12.0
    });
    if !frame.low {
        intro = intro.child(mark.a11y_hidden());
    }
    intro.child(title).children(replacing.map(|name| text((words.replaces)(name)).font(sizes::BODY).color(c.text_muted).wrap()))
}

fn field_box(app: &Snowkite, now: &Choice, frame: Frame, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let (least, room) = match (frame.low, frame.compact) {
        (true, _) => (56.0, 14.0),
        (_, true) => (64.0, 14.0),
        _ => (88.0, 18.0),
    };
    // twelve lines, and never more than its share of the window
    let most = ((cx.window_height() * 0.4 / 24.0) as usize).clamp(2, 12);
    let input = text_input(&app.new_session.edit, TextStyle::new(sizes::TEXT_MD, sizes::REGULAR).lh(24.0))
        .key(FIELD)
        .label(words.field_label)
        .placeholder(if now.resuming() { words.placeholder_resume } else { words.placeholder }, c.text_muted)
        .color(c.text)
        .spellcheck(true)
        .no_focus_ring()
        .w_full()
        .on_edit(|app: &mut Snowkite| &mut app.new_session.edit)
        .on_input_change(|app: &mut Snowkite, tx: &mut Tx| {
            message_box::typed(app, LAUNCHER_DRAFT);
            keep(app, tx);
        })
        .on_submit(start);
    let input = message_box::assisted(app, LAUNCHER_DRAFT, input);
    let field = col().w_full().min_h(least).pt(if frame.compact { 14.0 } else { 16.0 }).px(room).pb(4.0).child(message_box::grown(
        app,
        LAUNCHER_DRAFT,
        input,
        sizes::TEXT_MD,
        (most, f32::INFINITY),
        cx,
    ));
    let field = field.on_key_preview(|app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| {
        let sends = message_box::sends(app, LAUNCHER_DRAFT, event);
        if sends {
            start(app, tx);
        }
        sends
    });
    // under the words too, a press is for the field
    let field = field.cursor(Cursor::Text).on_press(|_: &mut Snowkite, tx: &mut Tx| tx.focus(FIELD, false)).focusable(false).role("presentation");

    let mut options = row().key("launcher-options").w_full().items_center().gap(4.0).pt(12.0).px(10.0).pb(10.0);
    if now.team.is_none() {
        options = options.child(add_menu(theme));
    }
    options = options.child(dictation::control(app, &dictated()));
    // the wave takes the room of the others
    let others = !dictation::busy(app, LAUNCHER_DRAFT);
    if others && frame.compact {
        options = options.children(machine_menu(app, now)).children(folder(app, now, true));
    }
    let agents = app.state.teams.agents();
    let bare = frame.compact;
    let people = PersonPickerProps { agents: agents.to_vec(), teams: teams(app, now), chosen: choice::who(now), bare, ..PersonPickerProps::default() };
    if others && now.machine.is_none() && !(people.agents.is_empty() && people.teams.is_empty()) {
        let fresh = move |app: &Snowkite| {
            let now = Choice::of(app);
            PersonPickerProps { agents: app.state.teams.agents().to_vec(), teams: teams(app, &now), chosen: choice::who(&now), bare, ..PersonPickerProps::default() }
        };
        options = options.child(who_picker(app, "launcher-who", fresh, |app, who, _| choose_who(app, who)));
    }
    if others {
        let short = frame.short;
        let tuning = tune_menu(app, "launcher-tune", move |app| Choice::of(app).tuning().map(|tuning| Tuning { short, ..tuning }), |app, tuned, _| tune(app, tuned));
        options = options.child(el().grow(1.0)).children(tuning).child(send(now, theme));
    }

    let line = |spread, color, inset| Shadow { x: 0.0, y: 0.0, blur: 0.0, spread, color, inset };
    let shade = Shadow { y: 16.0, blur: 40.0, ..line(-16.0, c.shade_3, false) };
    col()
        .key("launcher-box")
        .w_full()
        .radius(sizes::RADIUS_XL)
        .fill(c.field)
        .box_shadow(shade)
        .box_shadow(line(1.0, c.tint_3, true))
        .focus_within_ring(4.0, 0.0, c.tint_1)
        .child(dictation::note(app, &dictated()))
        .children(quotes(app, LAUNCHER_DRAFT, cx))
        .children(message_box::strip(app, LAUNCHER_DRAFT))
        .child(message_box::assisted_box(LAUNCHER_DRAFT, field))
        .child(options)
}

fn teams(app: &Snowkite, now: &Choice) -> Vec<snowkite_core::protocol::Team> {
    if now.machine.is_none() && crate::screens::shared::marks::can_now(&app.state.store, "launchTeam", None) { app.state.teams.pipelines().teams.clone() } else { vec![] }
}

/// "+": files, a command, a session to name.
fn add_menu(theme: &Theme) -> El {
    let words = &t().composer.attachments;
    menu_under("launcher-add", icon_button("launcher-add-trigger", words.add, icons::plus()).build(theme), |_| {
        let words = &t().composer.attachments;
        MenuItems::new(words.add)
            .item(Item::new(words.attach).key("launcher-add-files").icon(icons::paperclip()).on_select(|_: &mut Snowkite, tx| message_box::choose_files(LAUNCHER_DRAFT, tx)))
            .item(Item::new(words.commands).key("launcher-add-command").icon(icons::slash_command()).shortcut("/").on_select(|app: &mut Snowkite, tx| insert(app, '/', tx)))
            .item(Item::new(words.mention).key("launcher-add-mention").icon(icons::at()).shortcut("@").on_select(|app: &mut Snowkite, tx| insert(app, '@', tx)))
    })
}

fn send(now: &Choice, theme: &Theme) -> El {
    let words = &t().composer.launcher;
    let (ready, team) = (now.ready(), now.team.is_some());
    let button = if team || now.resuming() {
        let button = Button::new("launcher-send", if team { words.start_pipeline } else { words.resume }).after_icon(icons::sized(icons::send_up(), sizes::ICON_MD));
        // what it lacks
        if team && !ready { button.help(words.pipeline_task) } else { button }
    } else {
        icon_button("launcher-send", words.start, icons::send_up()).help(format!("{} ↵", words.start))
    };
    let labelled = team || now.resuming();
    let button = button.tone(Tone::Primary).disabled(!ready).on_press(start).build(theme).h(sizes::CONTROL);
    if labelled { button } else { button.w(sizes::CONTROL) }
}

/// The computers to choose from, once one is linked.
fn machine_menu(app: &Snowkite, now: &Choice) -> Option<El> {
    app.state.store.machines().next()?;
    let words = &t().composer.launcher;
    let name = now.on().map_or(words.this_computer, |machine| machine.listed.name.as_str());
    let mut trigger = Button::new("launcher-machine-trigger", name).icon(icons::machine()).after(icons::sized(icons::chevron_down(), sizes::ICON_SM)).tone(Tone::Quiet);
    if now.away.is_some() {
        trigger = trigger.help(now.why_away());
    }
    let trigger = trigger.build(&app.look.theme).label(format!("{}: {name}", words.computer)).max_w(176.0);
    let items = |app: &Snowkite| {
        let words = &t().composer.launcher;
        let now = Choice::of(app).machine.map(str::to_owned);
        let here = Item::new(words.this_computer).key("launcher-machine-here").radio(now.is_none()).on_select(|app: &mut Snowkite, tx| choose_machine(app, "", tx));
        app.state.store.machines().fold(MenuItems::new(words.computer).item(here), |menu, machine| {
            let (id, on) = (machine.listed.id.clone(), now.as_ref() == Some(&machine.listed.id));
            let state = &machine.listed.state;
            let name = match words.machine_option.get(state.as_str()) {
                Some(why) if *state != MachineState::Online => format!("{} ({why})", machine.listed.name),
                _ => machine.listed.name.clone(),
            };
            let item = Item::new(name).key(format!("launcher-machine-{id}")).radio(on).disabled(*state != MachineState::Online && !on);
            menu.item(item.on_select(move |app: &mut Snowkite, tx| choose_machine(app, &id, tx)))
        })
    };
    // its whole name: the folder beside it is cut first
    Some(menu_under("launcher-machine", trigger, items).shrink_by(0.0))
}

fn quick_keys(app: &Snowkite) -> String {
    let mac = cfg!(target_os = "macos");
    let own = app.state.store.preferences().and_then(|preferences| preferences.shortcuts.clone()).unwrap_or_default();
    let names = KeyNames { r#mod: modifier(mac).into(), alt: option(mac).into(), shift: "⇧".into(), mac };
    let shortcuts = resolve_shortcuts(&own);
    shortcuts.get(ShortcutAction::QuickSession.as_str()).map(|combo| combo_keys(combo, &names).join(if mac { "" } else { "+" })).unwrap_or_default()
}

/// The folder, none to show for a machine not heard from.
fn folder(app: &Snowkite, now: &Choice, bare: bool) -> Option<El> {
    if now.machine.is_some() && now.cwd.is_empty() {
        return None;
    }
    let props = move |app: &Snowkite| {
        let now = Choice::of(app);
        let words = &t().composer.launcher;
        let mut theirs = on_computer(app.state.sessions(), now.machine);
        theirs.sort_by(|a, b| b.created_at.total_cmp(&a.created_at));
        let mut recent: Vec<String> = vec![];
        for session in theirs {
            if !recent.contains(&session.cwd) {
                recent.push(session.cwd.clone());
            }
        }
        FolderMenuProps {
            directories: app.state.store.home(now.machine).directories.clone(),
            recent,
            value: if now.cwd == now.start_folder { String::new() } else { now.cwd.clone() },
            start_folder: if now.team.is_some() { now.cwd.clone() } else { now.start_folder.clone() },
            quick_keys: if now.machine.is_some() { String::new() } else { quick_keys(app) },
            disabled: now.team.is_some() || now.away.is_some(),
            title: if now.team.is_some() { Some(words.pipeline_folder.to_owned()) } else { now.away.is_some().then(|| now.why_away()) },
            bare,
        }
    };
    Some(folder_menu(app, "launcher-folder", props, |app, folder, _| {
        let machine = Choice::of(app).machine.map(str::to_owned);
        app.new_session.chosen.folder = (machine, folder.to_owned());
        app.new_session.followed = false;
    }))
}

/// Where it works, in a line under the box.
fn under(app: &Snowkite, now: &Choice, frame: Frame) -> Option<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let isolate = now.repo.filter(|_| now.can_isolate && (now.offer.shown || now.isolated)).map(|repo| isolate(now, repo, frame, theme));
    if frame.compact {
        let ticket = ticket(app, theme).map(|chip| row().w_full().px(4.0).child(chip));
        return (isolate.is_some() || ticket.is_some()).then(|| col().w_full().gap(8.0).children(ticket).children(isolate));
    }
    let bar = || el().w(1.0).h_full().fill(c.tint_3);
    let mut place = row().key("launcher-where").h(sizes::HEIGHT).shrink().min_w(0.0).items_center().radius(sizes::RADIUS_SM).border(sizes::BORDER, c.tint_3);
    let machine = machine_menu(app, now);
    let two = machine.is_some();
    place = place.children(machine);
    if let Some(folder) = folder(app, now, false) {
        place = place.children(two.then(bar)).child(folder);
    }
    if let Some(repo) = now.repo.filter(|repo| !repo.branch.is_empty()) {
        let name = text(repo.branch.clone()).key("launcher-branch").font(sizes::SMALL).color(c.text_secondary).truncate().shrink().min_w(0.0).help(repo.branch.clone());
        let branch = row().px(8.0).gap(4.0).max_w(192.0).items_center().child(icons::sized(icons::branch(), sizes::ICON_XS).color(c.text_muted)).child(name);
        place = place.child(bar()).child(branch);
    }
    let mut line = row().w_full().min_h(sizes::HEIGHT).px(4.0).gap(12.0).items_center().child(place).children(section(app, theme)).children(ticket(app, theme));
    // on, it says much: a line of its own
    let below = if now.isolated {
        isolate
    } else {
        line = line.children(isolate);
        None
    };
    if now.machine.is_none() {
        let hint = row().gap(4.0).items_center().child(kbd(&quick_keys(app), false, theme)).child(text(words.start_now_short).font(sizes::SMALL).color(c.text_faint));
        line = line.child(el().grow(1.0)).child(hint);
    }
    Some(col().key("launcher-under").w_full().gap(8.0).child(line).children(below.map(|pill| el().w_full().px(4.0).child(pill))))
}

/// What it is for: a press takes it off.
fn ticket(app: &Snowkite, theme: &Theme) -> Option<El> {
    let ticket = app.new_session.chosen.ticket.as_ref()?;
    let words = &t().composer.launcher;
    let close = icons::sized(icons::close(), sizes::ICON_XS).color(theme.colors.text_secondary);
    let chip = Button::new("launcher-ticket", ticket.key.clone()).icon(icons::ticket()).after(close).small().help(words.leave_ticket);
    let chip = chip
        .on_press(|app: &mut Snowkite, tx: &mut Tx| {
            app.new_session.chosen.ticket = None;
            tx.focus(FIELD, false);
        })
        .build(theme);
    Some(chip.max_w(224.0).label(format!("{}, {}", (words.on_ticket)(&ticket.key), words.leave_ticket)))
}

/// The section of the list it will be filed in: a press files it nowhere.
fn section(app: &Snowkite, theme: &Theme) -> Option<El> {
    let id = app.state.desk.ui().new_session_section.as_ref()?;
    let section = app.state.store.preferences()?.list_sections.as_ref()?.sections.iter().find(|section| &section.id == id)?;
    let words = &t().composer.launcher;
    let close = icons::sized(icons::close(), sizes::ICON_XS).color(theme.colors.text_secondary);
    let chip = Button::new("launcher-section", section.name.clone()).icon(icons::inbox()).after(close).small().help(words.leave_section);
    // a request for no section, taken like any other
    let chip = chip.on_press(|app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_new_session(Some(NewSessionDraft::default())))).build(theme);
    Some(chip.max_w(224.0).label(format!("{}, {}", (words.in_section)(&section.name), words.leave_section)))
}

fn branch_name(name: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    el().px(4.0)
        .radius(sizes::RADIUS_XS)
        .fill(c.tint_1)
        .min_w(0.0)
        .shrink()
        .child(text(name.to_owned()).font(MONO).color(c.text_secondary).truncate().max_w(200.0).help(name.to_owned()))
}

fn link(key: &str, words: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let body = text(words.to_owned()).font(sizes::SMALL).color(c.text_secondary).text_decoration(TextDecoration::underline(0..words.len())).a11y_hidden();
    ring(el().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).child(body), theme).key(key.to_owned())
}

/// A branch of its own: its switch, what for, and where it starts from.
fn isolate(now: &Choice, repo: &FolderRepo, frame: Frame, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().branches.launcher;
    let folder = folder_name(&repo.root);
    let small = |words: String| text(words).font(sizes::SMALL).color(c.text_muted);
    let toggle = switch("launcher-isolate", words.title, now.isolated).on_change(|app: &mut Snowkite, on, _| tune(app, crate::screens::menus::Tuned::Isolated(on))).build(theme);
    let title = text(words.title).font(sizes::LABEL).color(c.text_secondary).a11y_hidden();
    let pill = col().key("launcher-isolation").role("region").label(words.title).px(8.0).py(5.0).gap(4.0).radius(sizes::RADIUS_MD).border(sizes::BORDER, c.tint_3);
    let pill = if now.isolated || frame.compact { pill.w_full() } else { pill.w_fit() };
    let why = match now.taken.split_first() {
        Some((first, others)) => (words.busy)(&first.name, others.len() as f64, folder),
        None => words.alone.to_owned(),
    };
    let head = row().w_full().gap(8.0).items_center().child(toggle).child(title);
    if !now.isolated {
        return pill.child(head.help(why));
    }
    // the name it will get is the server's: here, only what the work is about
    let slug = work_slug(now.text());
    let prefix = now.preferences().and_then(|preferences| preferences.branch_prefix.as_deref()).unwrap_or(BRANCH_PREFIX);
    let preview = if slug.is_empty() { format!("{prefix}…") } else { format!("{prefix}…-{slug}") };
    let base = now.base().to_owned();
    let mut starts = row().gap(4.0).items_center();
    starts = starts
        .children(frame.compact.then(|| small((words.starts_on)(None))))
        .child(branch_name(&preview, theme))
        .child(small(words.from.trim_start_matches([',', ' ']).to_owned()))
        .child(branch_name(&base, theme));
    if repo.branches.len() > 1 {
        let change = headless::Button::new(link("launcher-base-trigger", words.change, theme).help(words.change_title)).label(words.change).build();
        starts = starts.child(menu_under("launcher-base", change, |app| {
            let now = Choice::of(app);
            let (base, place) = (now.base(), now.place());
            now.repo.map_or(&[][..], |repo| &repo.branches).iter().fold(MenuItems::new(t().branches.launcher.base), |menu, branch| {
                let (picked, place) = (branch.clone(), place.clone());
                let item = Item::new(branch.clone()).key(format!("launcher-base-{branch}")).radio(branch == base);
                menu.item(item.on_select(move |app: &mut Snowkite, _| app.new_session.chosen.base = Some((place.clone(), picked.clone()))))
            })
        }));
    }
    let dirty = (repo.dirty > 0).then(|| (words.dirty)(repo.dirty as f64, folder));
    if frame.compact {
        let dirty = dirty.map(|dirty| small(dirty).color(c.permission).wrap().w_full());
        return pill.child(head).child(small(why).wrap().w_full()).child(starts.w_full().flex_wrap()).children(dirty);
    }
    // one line, as on the page; what is cut is whole when pointed at, and the way to another branch is never cut
    let cut = |words: String| small(words.clone()).truncate().shrink().min_w(0.0).help(words);
    pill.child(head.child(cut(format!("{why} {}", (words.starts_on)(None)))).child(starts).children(dirty.map(|dirty| cut(dirty).color(c.permission))))
}

fn tidy(now: &Choice, repo: &FolderRepo, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().branches.launcher;
    let (cwd, machine) = (now.cwd.clone(), now.machine.map(str::to_owned));
    let action = link("launcher-tidy", words.tidy_action, theme);
    let action = headless::Button::new(action)
        .label(words.tidy_action)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_branches(Some(&cwd), machine.as_deref())));
    let line = row().key("launcher-to-tidy").w_full().px(8.0).gap(8.0).items_center().child(icons::sized(icons::clean(), sizes::ICON_XS).color(c.text_muted));
    line.child(text((words.tidy)(repo.merged as f64, folder_name(&repo.root))).font(sizes::SMALL).color(c.text_muted).wrap().shrink()).child(action.build())
}

/// The conversations of the folder, to go on with one.
fn resume(app: &Snowkite, now: &Choice, frame: Frame, cx: &Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let title = el().role("heading").label(words.resume).child(text(words.resume).font(sizes::LABEL).color(c.text_muted).a11y_hidden());
    let head = row().w_full().min_h(sizes::HEIGHT).mb(4.0).pl(4.0).gap(12.0).items_center().justify_between();
    let section = col().key("launcher-resume").role("region").w_full().gap(4.0).pt(if frame.low {
        20.0
    } else if frame.compact {
        24.0
    } else {
        36.0
    });
    let said = |words: String| {
        let line = text(words.clone()).font(sizes::BODY).color(c.text_muted).wrap().w_full().a11y_hidden();
        el().key("launcher-resume-status").role("status").label(words).w_full().px(4.0).py(12.0).child(line)
    };
    if !now.lists_conversations() {
        let none = snowkite_core::protocol::Preferences::default();
        let name = agent_name(&now.provider, now.preferences().unwrap_or(&none));
        let section = section.label(words.resume).child(head.child(title)).child(said((words.resume_on_agent)(&name)));
        // as tall as the list it takes the place of: the launcher, centred, does not jump under the settings
        return section.min_h(cx.layout_size("launcher-resume").map_or(0.0, |[_, height]| height));
    }
    let folder = if now.everywhere() { words.all_folders.to_owned() } else { home_relative(&now.cwd) };
    let places = [kit::choices::Choice::new("folder", words.resume_folder), kit::choices::Choice::new("all", words.resume_everywhere)];
    let place = segmented("launcher-resume-where", words.resume_where, places.into(), Some(usize::from(now.everywhere()))).on_choose(|app: &mut Snowkite, at, _| {
        (app.new_session.chosen.everywhere, app.new_session.chosen.all_shown, app.new_session.followed) = (at == 1, false, false);
    });
    let title = row().gap(12.0).items_center().child(title).child(place.build(theme));
    let section = section.label((words.conversations_of)(&folder)).child(head.child(title).child(find(app, frame)));
    let looked = !now.query.is_empty();
    let Some(found) = now.conversations() else {
        let name = if looked { (words.searching_words)(&folder) } else { (words.searching)(&folder) };
        return section.child(skeleton_rows("launcher-resume-skeleton", &name, 4, Some(16.0), theme));
    };
    if found.is_empty() {
        return section.child(said(if looked { (words.no_match)(now.query, &folder) } else { (words.no_conversation)(&folder) }));
    }
    let whole = app.new_session.chosen.all_shown || looked;
    let shown = if whole { found.len() } else { found.len().min(RESUME_SHOWN) };
    let rows = found[..shown].iter().map(|conversation| conversation_row(app, now, conversation, frame));
    let section = section.child(col().key("launcher-resume-list").role("list").mx(-8.0).gap(1.0).children(rows));
    if shown == found.len() {
        return section;
    }
    let others = (words.see_others)((found.len() - shown) as f64);
    let body = row().h(sizes::HEIGHT).mt(4.0).px(4.0).items_center().radius(sizes::RADIUS_MD).hover_fill(c.tint_1).cursor(Cursor::Pointer).hover_group();
    let body = body.child(text(others.clone()).font(sizes::SMALL).color(c.text_muted).group_color(c.text).a11y_hidden());
    let more =
        headless::Button::new(ring(body, theme).key("launcher-resume-more")).label(others).on_press(|app: &mut Snowkite, _: &mut Tx| app.new_session.chosen.all_shown = true);
    section.child(row().w_full().child(more.build()))
}

fn find(app: &Snowkite, frame: Frame) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let used = !app.new_session.find.text.is_empty() || app.new_session.finding;
    // in a column it is its icon until it is used
    let closed = frame.compact && !used;
    let input = TextField::input(&app.new_session.find, sizes::SMALL)
        .key("launcher-find")
        .label(words.search_conversations)
        .placeholder(words.search_messages, if closed { Color::TRANSPARENT } else { c.text_muted })
        .on_edit(|app: &mut Snowkite| &mut app.new_session.find)
        .on_change(|app: &mut Snowkite, _: &mut Tx| app.new_session.followed = false);
    let input = input.build().role("searchbox").color(c.text).no_focus_ring().spellcheck(false).grow(1.0).min_w(0.0);
    let ground = row()
        .key("launcher-find-box")
        .h(sizes::HEIGHT)
        .shrink()
        .px(if closed { 6.0 } else { 8.0 })
        .gap(if closed { 0.0 } else { 6.0 })
        .items_center()
        .radius(sizes::RADIUS_MD)
        .focus_within_ring(1.0, -1.0, c.tint_3)
        .on_focus_within_change(|app: &mut Snowkite, on, _: &mut Tx| app.new_session.finding = on);
    let ground = if used {
        ground.w(288.0).fill(c.tint_1)
    } else if closed {
        ground.w(sizes::HEIGHT).clip_x().cursor(Cursor::Text).on_press(|_: &mut Snowkite, tx: &mut Tx| tx.focus("launcher-find", false)).focusable(false).hover_fill(c.tint_1)
    } else {
        ground.w(208.0).hover_fill(c.tint_1)
    };
    ground.child(icons::sized(icons::search(), sizes::ICON_SM).color(c.text_muted)).child(input)
}

/// The title of a conversation, without the name its session had.
pub(super) fn heading(conversation: &Conversation) -> &str {
    let name = conversation.name.as_deref().filter(|name| !name.is_empty());
    name.and_then(|name| conversation.title.strip_prefix(name)).and_then(|rest| rest.strip_prefix(" · ")).unwrap_or(&conversation.title)
}

fn conversation_row(app: &Snowkite, now: &Choice, conversation: &Conversation, frame: Frame) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().composer.launcher;
    let id = conversation.id.clone();
    let on = app.new_session.chosen.resume.as_ref() == Some(&id);
    let (title, when) = (heading(conversation).to_owned(), age(&Words, choice::now() - conversation.updated_at as i64));
    let ink = if on { c.text } else { c.text_secondary };
    let name = text(title.clone()).font(sizes::BODY).color(ink).group_color(c.text).truncate().grow(1.0).min_w(0.0).help(title.clone());
    let mut said = vec![title];
    let mut end = row().gap(8.0).items_center();
    if let Some(provider) = conversation.provider.as_deref() {
        let name = agent_name(provider, now.preferences().unwrap_or(&Preferences::default()));
        said.push(name.clone());
        end = end.child(row().help(name).child(agent_logo(provider, sizes::ICON_SM).color(c.text_muted)));
    }
    if let Some(cwd) = conversation.cwd.as_deref().filter(|_| now.everywhere()) {
        said.push(home_relative(cwd));
        end = end.child(text(folder_name(cwd).to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().max_w(160.0).help(home_relative(cwd)));
    }
    if let Some(tags) = conversation.tags.as_ref().filter(|tags| !tags.is_empty()) {
        said.push(tags.join(", "));
        if !frame.compact {
            end = end.child(tag_chips(&format!("launcher-tags-{id}"), tags, false, saved_tags(app), theme));
        }
    }
    if conversation.archived == Some(true) {
        said.push(words.archived.to_owned());
        let ground = row().h(sizes::HEIGHT_TAG).px(6.0).gap(4.0).items_center().radius(sizes::RADIUS_SM).border(sizes::BORDER, c.line).help(words.archived_title);
        end = end.child(ground.child(icons::sized(icons::keep(), sizes::ICON_XS).color(c.text_muted)).child(text(words.archived).font(sizes::CAPTION).color(c.text_muted)));
    }
    said.push(when.clone());
    let line = row().w_full().gap(16.0).items_center().child(name).child(end.child(digits(text(when).font(sizes::SMALL).color(c.text_muted))));
    let mut body = col().w_full().min_h(40.0).px(12.0).py(6.0).gap(2.0).justify_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).hover_group().child(line.a11y_hidden());
    if let Some(found) = &conversation.r#match {
        said.push(found.text.clone());
        body = body.child(snippet(&format!("launcher-match-{id}"), &found.text, found.start as usize, found.length as usize, sizes::SMALL, c.text_muted, theme).a11y_hidden());
    }
    body = if on { body.fill(c.tint_2).box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_3, inset: true }) } else { body.hover_fill(c.tint_1) };
    let (press, provider) = (id.clone(), conversation.provider.clone().unwrap_or_else(|| "claude".into()));
    let button = headless::Button::new(ring(body, theme).key(format!("launcher-resume-{id}"))).label(said.join(", ")).pressed(on);
    el().role("listitem").w_full().child(button.on_press(move |app: &mut Snowkite, tx: &mut Tx| pick_conversation(app, &press, &provider, tx)).build())
}
