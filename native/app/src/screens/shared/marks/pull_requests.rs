//! The pull requests linked to a session: a compact mark and a pill with its menu.

use std::rc::Rc;

use rune::{Color, Cursor, Cx, El, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ChecksState, PullRequestLink, PullRequestState};
use snowkite_core::words::t;

use crate::icons;
use crate::kit::icon_button;
use crate::kit::over::Popover;
use crate::kit::shown::scrolling_name;
use crate::theme::{Theme, sizes};

fn state_icon(key: &str, pull_request: &PullRequestLink, size: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let (icon, color) = match pull_request.state {
        PullRequestState::Open => (icons::pull_request(), c.reply),
        PullRequestState::Draft => (icons::pull_request_draft(), c.idle),
        PullRequestState::Merged => (icons::merge(), c.compact),
        PullRequestState::Closed => (icons::pull_request_closed(), c.error),
        PullRequestState::Other(_) => (icons::pull_request(), c.text_muted),
    };
    icons::sized(icon, size).key(key.to_owned()).color(color)
}

fn checks_icon(key: &str, pull_request: &PullRequestLink, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let (icon, color) = match pull_request.checks {
        ChecksState::None => return None,
        ChecksState::Pending => (icons::pending(), c.permission),
        ChecksState::Success => (icons::check(), c.reply),
        ChecksState::Failure => (icons::close(), c.error),
        ChecksState::Other(_) => (icons::pending(), c.text_muted),
    };
    Some(icons::sized(icon, sizes::ICON_XS).key(key.to_owned()).color(color))
}

fn number(pull_request: &PullRequestLink) -> El {
    crate::kit::digits(text(format!("#{}", pull_request.number)).font(sizes::LABEL))
}

/// How many others there are, after the latest one.
fn others(pull_requests: &[PullRequestLink]) -> Option<El> {
    (pull_requests.len() > 1).then(|| crate::kit::digits(text(format!("+{}", pull_requests.len() - 1)).font(sizes::LABEL)))
}

fn label(pull_requests: &[PullRequestLink]) -> String {
    let latest = pull_requests.last().expect("a pull request");
    let words = &t().session.pull_requests;
    (words.mark)(
        latest.number as f64,
        words.states.get(latest.state.as_str()).unwrap_or_default(),
        words.checks.get(latest.checks.as_str()).unwrap_or_default(),
        pull_requests.len().saturating_sub(1) as f64,
    )
}

/// The latest pull request in a list row: its state and checks as icons, with the full words on hover and for assistive
/// technology. `numbered`: with its number and how many others there are, where no tag shares the line.
pub fn pull_request_mark(key: &str, pull_requests: &[PullRequestLink], numbered: bool, theme: &Theme) -> Option<El> {
    let latest = pull_requests.last()?;
    let said = label(pull_requests);
    let ink = theme.colors.text_secondary;
    let part = |name: &str| format!("{key}-{name}");
    Some(
        row()
            .key(key.to_owned())
            .gap(if numbered { 4.0 } else { 2.0 })
            .items_center()
            .role("img")
            .label(said.clone())
            .help(said)
            .child(state_icon(&part("state"), latest, sizes::ICON_XS, theme))
            .children(numbered.then(|| number(latest).key(part("number")).color(ink)))
            .children(checks_icon(&part("checks"), latest, theme))
            .children(others(pull_requests).filter(|_| numbered).map(|more| more.key(part("more")).color(ink))),
    )
}

/// The same in a row of the list: one icon, in the colour of the checks while it is open. Its number is in its tooltip.
pub fn pull_request_brief(key: &str, pull_requests: &[PullRequestLink], theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let latest = pull_requests.last()?;
    let said = label(pull_requests);
    let icon = state_icon(&format!("{key}-state"), latest, sizes::ICON_SM, theme);
    let icon = match (&latest.state, &latest.checks) {
        (PullRequestState::Open, ChecksState::Pending) => icon.color(c.permission),
        (PullRequestState::Open, ChecksState::Failure) => icon.color(c.error),
        (PullRequestState::Open, ChecksState::None | ChecksState::Other(_)) => icon.color(c.text_muted),
        _ => icon,
    };
    Some(row().key(key.to_owned()).shrink_by(0.0).items_center().role("img").label(said.clone()).help(said).child(icon))
}

/// The pill in a session's head. Its menu opens links and stops watching or unlinks each pull request.
#[allow(clippy::too_many_arguments)]
pub fn pull_request_pill<S: 'static>(
    key: &str,
    pull_requests: &[PullRequestLink],
    open: bool,
    theme: &Theme,
    cx: &Cx<S>,
    layer: &mut Vec<El>,
    toggle: impl Fn(&mut S, bool, &mut Tx) + 'static,
    stop: impl Fn(&mut S, &str, bool, &mut Tx) + 'static,
) -> Option<El> {
    let latest = pull_requests.last()?;
    let words = &t().session.pull_requests;
    let toggle = Rc::new(toggle);
    let stop = Rc::new(stop);
    let c = &theme.colors;
    let visual = row()
        .key(format!("{key}-trigger"))
        .h(20.0)
        .px(7.0)
        .gap(6.0)
        .items_center()
        .radius(4.0)
        .fill(if open { c.tint_2 } else { Color::TRANSPARENT })
        .cursor(Cursor::Pointer)
        .hover_fill(c.tint_2)
        .focus_ring(2.0, 2.0, c.focus)
        .child(state_icon(&format!("{key}-state"), latest, sizes::ICON_SM, theme))
        .child(number(latest).key(format!("{key}-number")).color(c.text))
        .children(checks_icon(&format!("{key}-checks"), latest, theme))
        .children(others(pull_requests).map(|more| more.key(format!("{key}-more")).color(c.text_faint)));
    let said = (words.pill)(pull_requests.len() as f64);
    let press = toggle.clone();
    let button = headless::Button::new(visual.help(said.clone()))
        .description(said)
        .expanded(open)
        .controls(format!("{key}-menu"))
        .on_press(move |state: &mut S, tx: &mut Tx| press(state, !open, tx))
        .build();
    let close = toggle.clone();
    let content_key = key.to_owned();
    let pull_requests = pull_requests.to_vec();
    let content = move || {
        // `w_full` and not `grow`, which would count for nothing in the width the menu takes from its titles
        let mut menu = col().key(format!("{content_key}-menu")).min_w(374.0).max_w(502.0).role("dialog").label(words.menu);
        for pull_request in pull_requests.iter().rev() {
            let number = pull_request.number;
            let row_key = format!("{content_key}-row-{number}");
            let open_words = (words.open)(number as f64, &pull_request.repo);
            let mut link = row()
                .key(format!("{content_key}-open-{number}"))
                .w_full()
                .shrink()
                .min_w(0.0)
                .gap(8.0)
                .items_center()
                .px(8.0)
                .py(8.0)
                .radius(sizes::RADIUS_SM)
                .cursor(Cursor::Pointer)
                .hover_fill(c.tint_2)
                .focus_ring(2.0, -2.0, c.focus)
                .child(state_icon(&format!("{row_key}-state"), pull_request, sizes::ICON_XS, theme))
                .child(text(format!("#{number}")).font(sizes::LABEL.mono()).color(c.text))
                .children(checks_icon(&format!("{row_key}-checks"), pull_request, theme))
                .child(
                    row().w_full().shrink().min_w(0.0).child(scrolling_name(&format!("{row_key}-title"), &pull_request.title, sizes::BODY, c.text, false, cx).w_fit().min_w(0.0)),
                )
                .child(text(pull_request.repo.clone()).font(sizes::SMALL).color(c.text_muted));
            link = link.help(open_words.clone());
            let url = pull_request.url.clone();
            let close = toggle.clone();
            let link = headless::Button::new(link)
                .description(open_words)
                .on_press(move |state: &mut S, tx: &mut Tx| {
                    if url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
                        let _ = tx.open_url(&url);
                    }
                    close(state, false, tx);
                })
                .build();
            let mut line = row().key(row_key).w_full().min_w(0.0).gap(4.0).items_center().child(link);
            if pull_request.watched {
                let url = pull_request.url.clone();
                let stop = stop.clone();
                line = line.child(
                    icon_button(format!("{content_key}-unwatch-{number}"), (words.unwatch_label)(number as f64), icons::unwatch())
                        .help(words.unwatch)
                        .on_press(move |state: &mut S, tx: &mut Tx| stop(state, &url, false, tx))
                        .build(theme),
                );
            }
            let url = pull_request.url.clone();
            let stop = stop.clone();
            line = line.child(
                icon_button(format!("{content_key}-unlink-{number}"), (words.unlink_label)(number as f64), icons::close())
                    .help(words.unlink)
                    .on_press(move |state: &mut S, tx: &mut Tx| stop(state, &url, true, tx))
                    .build(theme),
            );
            menu = menu.child(line);
        }
        menu
    };
    Some(Popover::new(key, words.menu, button, open).on_close(move |state: &mut S, tx: &mut Tx| close(state, false, tx)).content(content).build(theme, layer))
}
