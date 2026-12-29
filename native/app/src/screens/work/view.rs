//! The page: its head, what could not be read, and the rows of the list chosen.

use rune::{Color, Current, Cursor, Cx, El, ScrollSpec, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::{format, media};
use snowkite_core::protocol::{ChecksState, Forge, PullRequestState, ReviewState, WorkItem, WorkKind, WorkList};
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::state::list::labels::Words;
use snowkite_core::state::workspace::work::{WORK_LISTS, in_list, repos_of, sessions_on};
use snowkite_core::words::t;

use super::{change_list, detail, items, list_of, pick, picked, read, repo_of, rows};
use crate::kit::{Button, Choice, Field, Tone, digits, frames, icon_button, segmented};
use crate::screens::decoration::ground::empty_in_halo;
use crate::screens::git::panel::parts::line_counts;
use crate::screens::menus::{Item, MenuItems, menu_under};
use crate::theme::{Colors, Theme, sizes};
use crate::{Snowkite, icons};

pub(super) const MEDIUM: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);
/// Under it, the detail is narrower.
const ROOMY: f32 = 1120.0;
/// Under it, a row has neither its verdicts nor its size, and the list no search.
const SMALL: f32 = 640.0;

pub(super) fn card(theme: &Theme) -> El {
    let c = &theme.colors;
    col().radius(sizes::RADIUS_LG).clip_rounded(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border).min_h(0.0)
}

pub(super) fn point(c: &Colors) -> El {
    el().size(3.0, 3.0).radius(1.5).fill(c.text_faint)
}

pub(super) fn ago(app: &Snowkite, item: &WorkItem) -> String {
    format::ago(&Words, app.work.now - item.updated_at as i64)
}

pub(super) fn forge_name(forge: &Forge) -> &'static str {
    t().automata.forges.names.get(forge.as_str()).unwrap_or_default()
}

pub(super) fn tile(item: &WorkItem, side: f32, c: &Colors) -> El {
    let icon = match (&item.kind, &item.state) {
        (WorkKind::Issue, _) => icons::issue(),
        (_, PullRequestState::Draft) => icons::pull_request_draft(),
        _ => icons::pull_request(),
    };
    let ink = if item.state == PullRequestState::Draft { c.idle } else { c.reply };
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let radius = if side > 30.0 { 10.0 } else { sizes::RADIUS_MD };
    row().size(side, side).center().radius(radius).fill(c.node).box_shadow(edge).child(icons::sized(icon, sizes::ICON_MD).color(ink)).a11y_hidden()
}

/// What the checks and the reviews say of it: drawn, and said.
fn verdicts(item: &WorkItem, c: &Colors) -> (Vec<El>, Vec<&'static str>) {
    let words = &t().work;
    let (mut drawn, mut said) = (vec![], vec![]);
    let checks = match item.checks {
        ChecksState::Success => Some((icons::check(), c.reply)),
        ChecksState::Failure => Some((icons::close(), c.error)),
        ChecksState::Pending => Some((icons::pending(), c.permission)),
        _ => None,
    };
    if let Some((icon, ink)) = checks {
        let name = words.checks.get(item.checks.as_str()).unwrap_or_default();
        drawn.push(row().child(icons::sized(icon, sizes::ICON_SM).color(ink)).help(name));
        said.push(name);
    }
    let mut word = |name: &'static str, ink: Color| {
        drawn.push(text(name).font(sizes::SMALL).color(ink).nowrap());
        said.push(name);
    };
    match item.review {
        ReviewState::Approved => word(words.review.approved, c.reply),
        ReviewState::ChangesRequested => word(words.review.changes_requested, c.permission),
        _ => {}
    }
    if item.conflicts {
        word(words.conflicts, c.error);
    }
    (drawn, said)
}

pub(super) fn page(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let width = cx.window_width();
    let narrow = !media::is_wide(width);
    let rows = rows(app);
    let shown = picked(app, &rows, narrow);
    let body = row().key("work").w_full().h_full().min_h(0.0).gap(sizes::GAP).role("region").label(t().work.title);
    if narrow && let Some(item) = shown {
        return body.child(detail::draw(app, item, true).grow(1.0).min_w(0.0));
    }
    let failed = app.state.workspace.work.failed.iter().enumerate().map(|(at, failure)| {
        let c = &theme.colors;
        let name = text((t().work.failed)(forge_name(&failure.forge))).font(TextStyle::new(sizes::TEXT_XS, sizes::MEDIUM)).color(c.text).nowrap();
        let why = text(failure.why.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().help_when_truncated(failure.why.clone());
        let line = row().key(format!("work-failed-{at}")).w_full().px(16.0).py(8.0).gap(8.0).items_center().radius(sizes::RADIUS_LG).fill(c.work).border(1.0, c.border);
        line.role("status").child(icons::sized(icons::alert(), sizes::ICON_SM).color(c.permission)).child(name).child(why)
    });
    let main = col().key("work-main").grow(1.0).min_w(0.0).h_full().min_h(0.0).gap(sizes::GAP).child(head(app)).children(failed.collect::<Vec<_>>());
    let main = main.child(list(app, &rows, shown, width, cx));
    let side = if width > ROOMY { 416.0 } else { 352.0 };
    body.child(main).children(shown.map(|item| detail::draw(app, item, false).w(side)))
}

fn head(app: &Snowkite) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().work;
    let reading = app.state.workspace.work.reading;
    let again = icon_button("work-refresh", words.refresh, icons::refresh()).tone(Tone::Secondary).busy(reading).on_press(read);
    let line = row().key("work-head").w_full().h(48.0).pl(16.0).pr(10.0).gap(10.0).items_center().radius(sizes::RADIUS_LG).fill(c.head).border(1.0, c.border);
    let title = text(words.title).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD)).color(c.text).nowrap().role("heading");
    line.child(title).child(el().grow(1.0)).child(again.build(theme))
}

fn filters(app: &Snowkite, small: bool) -> El {
    let theme = &app.look.theme;
    let words = &t().work;
    let list = list_of(app);
    let count = |list: &WorkList| in_list(items(app), list).len().to_string();
    let choices = WORK_LISTS.iter().map(|each| Choice::new(each.as_str(), words.lists.get(each.as_str()).unwrap_or_default()).count(count(each), false)).collect();
    let choice = segmented("work-list", words.lists_label, choices, WORK_LISTS.iter().position(|each| *each == list));
    let choice = choice.on_choose(|app: &mut Snowkite, at, _: &mut Tx| change_list(app, WORK_LISTS[at].clone()));
    let line = row().w_full().h(44.0).pl(10.0).pr(8.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], theme.colors.tint_2);
    let mut line = line.child(choice.build(theme)).child(el().grow(1.0));
    if !small {
        let search = Field::new("work-search", words.search, &app.work.query).placeholder(words.search).icon(icons::search());
        line = line.child(row().w(240.0).min_w(0.0).shrink().child(search.on_edit(|app: &mut Snowkite| &mut app.work.query).build(theme)));
    }
    let listed = in_list(items(app), &list);
    if repos_of(&listed).len() < 2 {
        return line;
    }
    let name = repo_of(app, &listed).unwrap_or(words.all_repos).to_owned();
    let button = Button::new("work-repo-trigger", name).tone(Tone::Quiet).help(words.repos).after(icons::sized(icons::chevron_down(), sizes::ICON_XS));
    line.child(menu_under("work-repo", button.build(theme), |app: &Snowkite| {
        let words = &t().work;
        let listed = in_list(items(app), &list_of(app));
        let shown = repo_of(app, &listed);
        let all = Item::new(words.all_repos).key("work-repo-all").radio(shown.is_none()).on_select(|app: &mut Snowkite, _| app.work.repo = None);
        repos_of(&listed).into_iter().fold(MenuItems::new(words.repos).item(all), |menu, repo| {
            let item = Item::new(repo.clone()).key(format!("work-repo-{repo}")).radio(shown == Some(&repo));
            menu.item(item.on_select(move |app: &mut Snowkite, _| app.work.repo = Some(repo.clone())))
        })
    }))
}

fn list(app: &Snowkite, rows: &[&WorkItem], shown: Option<&WorkItem>, width: f32, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let words = &t().work;
    let list = list_of(app);
    let work = &app.state.workspace.work;
    let name = words.lists.get(list.as_str()).unwrap_or_default();
    let mut frame = card(theme).key("work-card").w_full().grow(1.0);
    if !work.forges.is_empty() {
        frame = frame.child(filters(app, width <= SMALL));
    }
    let mut halo = |title: &str, about: Option<&str>, busy: bool| empty_in_halo(app, "work-empty", icons::pull_request(), title, about, busy, cx);
    let blank = if work.items().is_none() {
        Some(halo(words.reading, None, true))
    } else if work.forges.is_empty() {
        let settings = |app: &mut Snowkite, tx: &mut Tx| app.act(tx, |desk| desk.open_settings(true, Some(SettingsSection::Git), None));
        Some(halo(words.off, Some(words.off_text), false).child(Button::new("work-settings", words.open_settings).tone(Tone::Primary).on_press(settings).build(theme)))
    } else if in_list(items(app), &list).is_empty() {
        Some(halo(words.empty.get(list.as_str()).unwrap_or_default(), words.empty_text.get(list.as_str()), false))
    } else {
        rows.is_empty().then(|| frames::empty(icons::search(), words.no_match, Some(words.no_match_text), theme))
    };
    let mut body = col().w_full().px(6.0).py(6.0).gap(2.0);
    body = match blank {
        Some(blank) => body.child(blank),
        None => body.role("list").label(name).children(rows.iter().map(|item| line(app, item, shown.is_some_and(|shown| shown.url == item.url), width)).collect::<Vec<_>>()),
    };
    frame.child(col().key("work-rows").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
}

fn line(app: &Snowkite, item: &WorkItem, on: bool, width: f32) -> El {
    let c = &app.look.theme.colors;
    let key = format!("work-{}#{}", item.repo, item.number);
    let when = ago(app, item);
    let session = sessions_on(app.state.sessions(), &item.url).first().map(|session| display_name(&session.name, session.title.as_deref()));
    let (verdicts, said) = verdicts(item, c);

    let name = text(item.title.clone()).font(MEDIUM).color(c.text).truncate().a11y_hidden();
    let name = row().key(format!("{key}-name")).max_w_full().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).child(name);
    let url = item.url.clone();
    let name = headless::Button::new(name).label(item.title.clone()).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &url, tx)).build();
    let small = |words: String, ink: Color| text(words).font(sizes::SMALL).color(ink).nowrap();
    let number = digits(small(format!("#{}", item.number), c.text_faint));
    let mut about = row().w_full().gap(6.0).items_center().clip_x().child(small(item.repo.clone(), c.text_muted)).child(number).child(point(c));
    about = about.child(small(item.author.clone(), c.text_muted));
    if let Some(session) = &session {
        about = about.child(point(c)).child(text(session.to_string()).font(sizes::SMALL).color(c.working).truncate().shrink());
    }
    let named = col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(1.0).child(row().w_full().child(name)).child(about);

    let number = format!("{} #{}", item.repo, item.number);
    let label = [item.title.as_str(), &number, &item.author].into_iter().chain(session).chain(said).chain([when.as_str()]).collect::<Vec<_>>().join(", ");
    let mut body = row().key(key).w_full().min_h(50.0).pl(10.0).pr(12.0).gap(14.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer);
    body = if on { body.fill(c.tint_2).current(Current::True) } else { body.hover_fill(c.tint_1) };
    body = body.role("listitem").label(label).child(tile(item, 28.0, c)).child(named);
    if width > SMALL {
        let changed = (item.added + item.removed > 0).then(|| line_counts(item.added, item.removed, false, c));
        body = body.child(row().gap(8.0).items_center().justify_end().children(verdicts)).child(row().w(88.0).justify_end().children(changed));
    }
    let when = digits(small(when, c.text_muted));
    let url = item.url.clone();
    body.child(row().w(80.0).justify_end().child(when)).on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, &url, tx))
}
