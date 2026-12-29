//! How the search in the files looks: the palette's frame, its field, then the files, or the lines under their file.

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use rune_kit::headless::text_field::TextField;
use snowkite_core::help::format::folder_name;
use snowkite_core::help::media::is_small;
use snowkite_core::protocol::Session;
use snowkite_core::state::desk::ProjectSearch;
use snowkite_core::state::list::worktrees::shown_folder;
use snowkite_core::state::workspace::text_search::files_of;
use snowkite_core::words::t;

use super::{changed, close, files, key, long_enough, pick, places, results, switch_to, typed};
use crate::kit::shown::kbd;
use crate::kit::{Choice, digits, icon_button, segmented};
use crate::screens::files::kind_icon;
use crate::screens::palette::{NARROW, cap, dialog};
use crate::screens::shared::marks::snippet;
use crate::theme::sizes;
use crate::{Snowkite, icons};

pub const FIELD: &str = "project-search-query";
pub const LIST: &str = "project-search-list";
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING);
const NUMBER: f32 = 44.0;

pub fn row_key(at: usize) -> String {
    format!("project-search-{at}")
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn small(app: &Snowkite, words: impl Into<String>) -> El {
    text(words.into()).font(sizes::SMALL).color(app.look.theme.colors.text_muted)
}

fn option(app: &Snowkite, at: usize, active: bool, said: String) -> El {
    let c = &app.look.theme.colors;
    let line = row().key(row_key(at)).w_full().min_h(28.0).px(12.0).py(4.0).gap(8.0).items_center().radius(sizes::RADIUS_MD);
    let line = if active { line.fill(c.tint_2) } else { line };
    line.on_pointer_move(move |app: &mut Snowkite, _| app.project_search.active = at)
        .on_press(move |app: &mut Snowkite, tx: &mut Tx| pick(app, at, tx))
        .role("option")
        .label(said)
        .a11y_selected(active)
        .focusable(false)
}

fn file(app: &Snowkite, at: usize, path: &str, active: bool) -> El {
    let theme = &app.look.theme;
    let name = name_of(path);
    let folder = path.strip_suffix(name).unwrap_or_default().trim_end_matches('/');
    option(app, at, active, path.to_owned())
        .child(kind_icon(name, sizes::ICON_SM, theme).a11y_hidden())
        .child(text(name.to_owned()).font(NAME).color(theme.colors.text).a11y_hidden())
        .child(small(app, folder).truncate().shrink().min_w(0.0).a11y_hidden())
}

fn lines(app: &Snowkite, session: &str, active: usize) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().search.project;
    let mut at = 0;
    let mut groups = vec![];
    for (order, group) in places(app, session).chunk_by(|a, b| a.path == b.path).enumerate() {
        let path = group[0].path.as_str();
        let head = row().w_full().px(12.0).pt(8.0).pb(4.0).gap(8.0).items_center().fill(c.work).a11y_hidden();
        let head = head.child(kind_icon(name_of(path), sizes::ICON_SM, theme)).child(small(app, path).truncate().shrink().min_w(0.0)).sticky_top(0.0);
        let mut body = col().key(format!("project-search-file-{order}")).w_full().role("group").label(path.to_owned()).child(head);
        if order > 0 {
            body = body.pt(8.0);
        }
        for place in group {
            let number = row().w(NUMBER).shrink_by(0.0).justify_end().child(digits(text(place.line.to_string()).font(sizes::SMALL.mono()).color(c.text_muted)));
            let code = snippet(&format!("project-search-code-{at}"), &place.text, place.start, place.length, sizes::SMALL.mono(), c.text_secondary, theme).truncate();
            let said = format!("{path}, {}: {}", (words.line)(place.line as f64), place.text);
            let code = row().grow(1.0).min_w(0.0).child(code);
            body = body.child(option(app, at, at == active, said).child(number.a11y_hidden()).child(code.a11y_hidden()));
            at += 1;
        }
        groups.push(body);
    }
    groups
}

fn nothing(app: &Snowkite, mode: ProjectSearch, asking: bool) -> Option<El> {
    let (words, typed) = (&t().search.project, typed(app));
    if typed.is_empty() || asking {
        return None;
    }
    let long = mode == ProjectSearch::Files || long_enough(typed);
    let said = match mode {
        ProjectSearch::Files => (words.no_file)(typed),
        ProjectSearch::Text if long => (words.no_text)(typed),
        ProjectSearch::Text => words.too_short.to_owned(),
    };
    let c = &app.look.theme.colors;
    let line = |words: String, ink| text(words).font(sizes::BODY).color(ink).wrap().max_w_full();
    let none = col().key("project-search-none").w_full().grow(1.0).px(16.0).py(40.0).gap(4.0).justify_center().items_center().role("status");
    Some(none.child(line(said, c.text)).children(long.then(|| line(words.ignored.to_owned(), c.text_muted))))
}

pub fn search(app: &Snowkite, session: &Session, mode: ProjectSearch, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let (words, keys) = (&t().search.project, &t().search.keys);
    let window = cx.window_size();
    let edge = || el().w_full().h(1.0).fill(c.tint_2);
    let found = results(app, &session.id);
    let asking = mode == ProjectSearch::Text && long_enough(typed(app)) && found.is_none_or(|found| found.query != typed(app));
    let names = if mode == ProjectSearch::Files { files(app, &session.id) } else { vec![] };
    let count = if mode == ProjectSearch::Files { names.len() } else { places(app, &session.id).len() };
    let active = app.project_search.active.min(count.saturating_sub(1));

    let folder = folder_name(shown_folder(session));
    let font = TextStyle::new(sizes::TEXT_LG, sizes::REGULAR).lh(sizes::TEXT_LG * sizes::LEADING);
    let placeholder = if mode == ProjectSearch::Files { words.files_placeholder } else { words.text_placeholder };
    let mut field = TextField::input(&app.project_search.query, font)
        .key(FIELD)
        .label(words.title)
        .placeholder(placeholder(folder), c.text_muted)
        .on_edit(|app: &mut Snowkite| &mut app.project_search.query)
        .on_change(changed)
        .on_key(key)
        .build()
        .color(c.text)
        .no_focus_ring()
        .autofocus()
        .role("combobox")
        .controls(LIST);
    if count > 0 {
        field = field.active_descendant(row_key(active));
    }
    let head = row().w_full().px(16.0).py(12.0).gap(12.0).items_center();
    let head = head.child(icons::sized(icons::search(), sizes::ICON_MD).color(c.text_muted)).child(row().grow(1.0).min_w(0.0).py(8.0).child(field.w_full()));
    let head = head.children(is_small(window.0).then(|| icon_button("project-search-close", t().settings.close, icons::close()).on_press(close).build(theme)));

    let modes = [ProjectSearch::Files, ProjectSearch::Text];
    let choices = vec![Choice::new("files", words.modes.files), Choice::new("text", words.modes.text)];
    let choose = move |app: &mut Snowkite, at: usize, tx: &mut Tx| switch_to(app, modes[at], tx);
    let chosen = modes.iter().position(|each| *each == mode);
    let told = if asking {
        Some(words.searching.to_owned())
    } else {
        found.filter(|_| mode == ProjectSearch::Text && count > 0).map(|found| (words.count)(count as f64, files_of(&found.matches) as f64, found.more))
    };
    let bar = row().w_full().flex_wrap().px(16.0).py(8.0).gap(8.0).items_center();
    let bar = bar.child(segmented("project-search-modes", words.title, choices, chosen).tabs().on_choose(choose).build(theme));
    let bar = bar.children(told.map(|told| row().grow(1.0).justify_end().role("status").label(told.clone()).child(digits(small(app, told)).a11y_hidden())));

    let mut list = col().key(LIST).w_full().grow(1.0).min_h(0.0).padding(8.0).scroll(ScrollSpec::default()).role("listbox").label(t().search.results);
    list = match mode {
        ProjectSearch::Files => list.children(names.iter().enumerate().map(|(at, path)| file(app, at, path, at == active))),
        ProjectSearch::Text => list.children(lines(app, &session.id, active)),
    };
    if count == 0 {
        list = list.children(nothing(app, mode, asking));
    }

    let body = col().w_full().h_full().min_h(0.0).child(head).child(edge()).child(bar).child(edge()).child(list);
    let body = if window.0 <= NARROW {
        body
    } else {
        let hint = |caps: Vec<El>, said: &str| row().gap(4.0).items_center().children(caps).child(small(app, said));
        let key = |key: &str| kbd(key, false, theme);
        let foot = row().w_full().flex_wrap().px(16.0).py(8.0).gap(16.0).items_center();
        let foot = foot.child(hint(vec![key("↑"), key("↓")], keys.navigate)).child(hint(vec![cap(app, icons::enter())], keys.open));
        body.child(edge()).child(foot.child(hint(vec![key("tab")], words.switch_mode)).child(hint(vec![key("esc")], keys.close)))
    };
    dialog(app, &format!("project-search-open-{}", app.project_search.times), words.title, body, window, close)
}
