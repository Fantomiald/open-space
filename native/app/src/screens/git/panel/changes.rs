//! The step "changes": the files not committed or those of a commit, what the base gained since, the branch's commits,
//! and what goes in the next one.

use rune::{Cursor, El, TextStyle, Tx, col, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{home_relative, split_path};
use snowkite_core::protocol::{GitAction, GitFile, GitFileStatus, GitRange, GitRepo};
use snowkite_core::state::git::places::{Tone, is_ticked, path_key};
use snowkite_core::state::git::{OpenFile, Source};
use snowkite_core::words::t;

use super::parts::{Choice, StateRow, choice_menu, file_counts, file_path, fold, is_open, note, notice, quiet, say_failure, tick, toast_failure, toggle};
use super::{On, Want, act, commit, following};
use crate::kit::{Button, Tone as Kind, icon_button};
use crate::screens::shared::marks::can;
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// Past one more than this many, the files are shown a few at a time.
const FEW: usize = 6;
/// How many commits the list of what is shown offers.
const COMMITS: usize = 12;

/// What became of taking the base in.
pub(super) enum Update {
    Busy,
    Failed { why: String, conflict: Option<Vec<String>> },
}

pub(super) fn view(app: &Snowkite, on: &On, repo: &GitRepo) -> El {
    let id = &on.session.id;
    if on.can_act {
        commit::view(app, on, repo);
    }
    let update = on.can_act.then(|| update_from_base(app, id, repo)).flatten();
    let all = col().w_full().gap(sizes::SPACE_2).children(files(app, on, repo)).children(update);
    all.children((!repo.commits.is_empty()).then(|| commits(app, id, repo))).children(outside(app, &on.state.outside))
}

/// Which files are listed, unless the commit picked is no longer there or everything is committed.
fn range_of(app: &Snowkite, id: &str, repo: &GitRepo, sent: bool) -> Source {
    match &app.state.git.view(id).range {
        Source::Range(GitRange::Commit { sha }) if !repo.commits.iter().any(|commit| commit.sha == *sha) => Source::Work,
        Source::Work if sent => Source::Range(GitRange::Branch),
        chosen => chosen.clone(),
    }
}

/// Everything the session wrote is committed on its branch.
fn is_sent(repo: &GitRepo) -> bool {
    !repo.on_base && !repo.commits.is_empty() && !repo.files.iter().any(|file| file.mine)
}

fn ranges(app: &Snowkite, id: &str) -> Vec<Choice> {
    let Some(on) = super::on(app, id) else { return vec![] };
    let Some(repo) = on.place.repo else { return vec![] };
    let words = &t().git.work.ranges;
    let sent = is_sent(repo);
    let range = range_of(app, id, repo, sent);
    let choice = |label: &str, source: Source| {
        let (id, checked) = (id.to_owned(), range == source);
        Choice::new(label, move |app, _| app.state.git.show_range(&id, source.clone())).checked(checked)
    };
    let work = (!sent).then(|| choice(words.work, Source::Work));
    let branch = (!repo.on_base).then(|| choice(words.branch, Source::Range(GitRange::Branch)));
    let commits = repo.commits.iter().take(COMMITS).map(|commit| choice(&commit.subject, Source::Range(GitRange::Commit { sha: commit.sha.clone() })).icon(icons::commit()));
    work.into_iter().chain(branch).chain(commits).collect()
}

fn files(app: &Snowkite, on: &On, repo: &GitRepo) -> Vec<El> {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.work;
    let id = &on.session.id;
    let sent = is_sent(repo);
    let range = range_of(app, id, repo, sent);
    let label = match &range {
        Source::Range(GitRange::Commit { sha }) => repo.commits.iter().find(|commit| commit.sha == *sha).map_or(words.ranges.commit, |commit| commit.subject.as_str()),
        Source::Range(GitRange::Since { .. }) => words.ranges.since,
        Source::Range(_) => words.ranges.branch,
        _ => words.ranges.work,
    };
    let mut all = vec![];
    let count = usize::from(!sent) + usize::from(!repo.on_base) + repo.commits.len();
    if !repo.commits.is_empty() && count > 1 {
        let look = row().h(sizes::HEIGHT).ml(-8.0).px(sizes::SPACE_2).gap(6.0).w_fit().max_w(208.0).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_2).hover_group();
        let look = look.cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus).help(words.ranges.label);
        let look = look.child(text(label.to_owned()).font(sizes::LABEL).color(c.text_muted).group_color(c.text).truncate().shrink().min_w(0.0).a11y_hidden());
        let look = look.child(icons::sized(icons::chevron_down(), sizes::ICON_XS).color(c.text_muted));
        let button = headless::Button::new(look).label(format!("{}: {label}", words.ranges.label)).build();
        let whose = id.clone();
        all.push(row().w_full().child(choice_menu(format!("git-range-{id}"), words.ranges.label, button, false, move |app| ranges(app, &whose))));
    }
    if range == Source::Work {
        let own: Vec<&GitFile> = repo.files.iter().filter(|file| file.mine).collect();
        all.push(file_list(app, id, "work", &repo.root, &own, &Source::Work, true));
    } else {
        let list = match app.state.git.listed(id, &repo.root, &range) {
            Some(files) => file_list(app, id, "range", &repo.root, &files.iter().collect::<Vec<_>>(), &range, false),
            None => note(t().git.reading, theme),
        };
        all.push(following(app, Want::Files { session: id.clone(), root: repo.root.clone(), source: range.clone() }, col().w_full().child(list)));
    }
    let others: Vec<&GitFile> = repo.files.iter().filter(|file| !file.mine).collect();
    if (range == Source::Work || sent) && !others.is_empty() {
        all.push(file_list(app, id, "others", &repo.root, &others, &Source::Work, true));
    }
    all.extend((repo.more > 0).then(|| note(&(words.hidden)(repo.more as f64), theme)));
    all
}

/// Files with their lines, each opened by a press. `list` tells it from the others of the session; `ticks`: with a box to
/// put each in the commit, and a button that undoes its changes.
pub fn file_list(app: &Snowkite, id: &str, list: &str, root: &str, files: &[&GitFile], source: &Source, ticks: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.work;
    let machine = super::find(app, id).and_then(|session| session.machine.as_deref());
    let ticks = ticks && can(&app.state.store, "gitAct", machine);
    let of = format!("{id} {root} {list}");
    let all = is_open(app, &of, false);
    let shown = if all || files.len() <= FEW + 1 { files } else { &files[..FEW] };
    let rows = shown.iter().map(|file| file_row(app, id, &of, root, file, source, ticks));
    let mut lines: Vec<El> = rows.collect();
    if files.len() > FEW + 1 {
        let said = if all { words.see_less.to_owned() } else { (words.see_others)((files.len() - FEW) as f64) };
        let look = row().key(format!("git-see-{list}")).w_fit().min_h(32.0).ml(24.0).items_center().hover_group().cursor(Cursor::Pointer).focus_ring(2.0, 2.0, c.focus);
        let look = look.child(text(said.clone()).font(sizes::BODY).color(c.text_muted).group_color(c.text).a11y_hidden());
        lines.push(row().w_full().role("listitem").child(headless::Button::new(look).label(said).expanded(all).on_press(toggle(&of, all)).build()));
    }
    if let Some((path, undo)) = app.git_panel.undone.get(&of) {
        let said = text((words.discarded)(split_path(path).1)).font(sizes::BODY).color(c.text_muted).wrap().grow(1.0).min_w(0.0);
        let (id, root, undo) = (id.to_owned(), root.to_owned(), undo.clone());
        let back = Button::new("git-restore", words.restore).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            app.git_panel.undone.remove(&of);
            act(app, &id, GitAction::Restore { root: root.clone(), undo: undo.clone() }, tx, say_failure);
        });
        lines.push(row().w_full().min_h(32.0).gap(sizes::SPACE_2).items_center().role("status").child(said).child(back.build(theme)));
    }
    col().w_full().py(sizes::SPACE_1).role("list").children(lines)
}

/// Keeps `key` while something is on it.
fn stay(kept: &mut Option<String>, key: &str, on: bool) {
    if on {
        *kept = Some(key.to_owned());
    } else if kept.as_deref() == Some(key) {
        *kept = None;
    }
}

fn file_row(app: &Snowkite, id: &str, of: &str, root: &str, file: &GitFile, source: &Source, ticks: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.work;
    let git = &app.state.git;
    let path = &file.path;
    let ticked = is_ticked(git.ticks(id), root, file);
    let conflict = file.status == GitFileStatus::Conflict;
    let open = git.opened(id).is_some_and(|open| open.path == *path && open.root == root);
    let row_key = format!("{of} {path}");
    let lit = [&app.git_panel.pointed, &app.git_panel.within].into_iter().flatten().any(|key| *key == row_key);
    let (pointed, within) = (row_key.clone(), row_key);
    // its ground goes a little past its words, on both sides
    let mut line = row().min_h(32.0).mx(-8.0).px(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).role("listitem");
    line = line.on_hover_change(move |app: &mut Snowkite, over, _: &mut Tx| stay(&mut app.git_panel.pointed, &pointed, over));
    line = line.on_focus_within_change(move |app: &mut Snowkite, over, _: &mut Tx| stay(&mut app.git_panel.within, &within, over));
    line = if open { line.fill(c.tint_2) } else { line.hover_fill(c.tint_1) };
    if ticks {
        let (whose, key) = (id.to_owned(), path_key(root, path));
        let change = move |app: &mut Snowkite, on, _: &mut Tx| app.state.git.tick(&whose, &key, on);
        line = line.child(tick(format!("git-tick-{path}"), ticked, (words.tick)(path), conflict, theme, change));
    }
    // left out, all its words step back
    let ink = if ticks && !ticked { c.quiet() } else { *c };
    let who = file.by.as_ref().map(|by| {
        let name = text(by.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).lh(sizes::TEXT_2XS * 1.7)).color(ink.text_secondary).truncate();
        row().px(7.0).radius(sizes::RADIUS_SM).fill(c.tint_2).max_w(120.0).help((words.by)(by)).child(name)
    });
    let look = row().key(format!("git-open-{path}")).grow(1.0).min_w(0.0).py(6.0).gap(sizes::SPACE_2).items_center().cursor(Cursor::Pointer);
    let look = look.focus_ring(2.0, 0.0, c.focus).child(file_path(path, &ink)).children(who);
    let (whose, file_open) = (id.to_owned(), OpenFile { root: root.to_owned(), path: path.clone(), source: source.clone(), line: None });
    let press = move |app: &mut Snowkite, _: &mut Tx| app.state.git.open_file(&whose, Some(file_open.clone()));
    line = line.child(headless::Button::new(look).label((words.open_file)(path)).on_press(press).build()).child(file_counts(file, &ink));
    if ticks && !conflict {
        let key = format!("git-undo-{path}");
        let asks = &t().common.sure;
        let ask = Ask::new((asks.restore)(split_path(path).1), asks.restore_yes).said(asks.restore_text);
        let (id, of, root, path) = (id.to_owned(), of.to_owned(), root.to_owned(), path.clone());
        let discard = move |app: &mut Snowkite, tx: &mut Tx| {
            let (of, shown) = (of.clone(), path.clone());
            act(app, &id, GitAction::Discard { root: root.clone(), path: path.clone() }, tx, move |app, outcome, tx| {
                if toast_failure(app, &outcome, tx)
                    && let Some(undo) = outcome.undo
                {
                    app.git_panel.undone.insert(of, (shown, undo));
                }
            });
        };
        let undo = sure::button(icon_button(key, words.discard, icons::undo()).small(), ask, discard, theme);
        // out of sight it takes no room, and the keyboard still finds it
        line = line.child(if lit { undo } else { undo.w(0.0).ml(-8.0).opacity(0.0) });
    }
    line
}

/// The commits the base has and this branch has not: taken in here, or handed to the session when both changed the same
/// lines.
fn update_from_base(app: &Snowkite, id: &str, repo: &GitRepo) -> Option<El> {
    let base = repo.base.as_deref().filter(|_| repo.behind > 0 && repo.operation.is_none())?;
    let theme = &app.look.theme;
    let words = &t().git;
    let of = (id.to_owned(), repo.root.clone());
    let now = app.git_panel.updates.get(&of);
    if let Some(Update::Failed { why, conflict }) = now {
        let mut end = vec![];
        if let Some(files) = conflict.clone() {
            let of = of.clone();
            end.push(Button::new("git-settle", words.commit.settle).small().on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                app.git_panel.updates.remove(&of);
                let action = GitAction::Settle { root: of.1.clone(), files: files.clone(), own: false };
                act(app, &of.0, action, tx, say_failure);
            }));
        }
        end.push(Button::new("git-update-close", words.close).tone(Kind::Quiet).small().on_press(move |app: &mut Snowkite, _: &mut Tx| drop(app.git_panel.updates.remove(&of))));
        let named = conflict.iter().map(|files| format!(" {}", files.iter().take(5).cloned().collect::<Vec<_>>().join(", "))).collect::<String>();
        return Some(notice(Tone::Warn, &(words.commit.conflict)(base), Some(format!("{why}{named}")), None, end.into_iter().map(|button| button.build(theme)).collect(), theme));
    }
    let behind = repo.behind as f64;
    let update = Button::new("git-update", words.update).small().busy(now.is_some()).help((words.update_title)(base, behind));
    let update = update.on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.git_panel.updates.insert(of.clone(), Update::Busy);
        let ended = of.clone();
        act(app, &of.0, GitAction::Update { root: of.1.clone(), own: false }, tx, move |app, outcome, _| {
            if outcome.ok {
                app.git_panel.updates.remove(&ended);
            } else {
                app.git_panel.updates.insert(ended, Update::Failed { why: outcome.why.unwrap_or_default(), conflict: outcome.conflict });
            }
        });
    });
    Some(StateRow::new(icons::download(), (words.pr.behind)(base, behind)).end(update.build(theme)).build(app))
}

fn commits(app: &Snowkite, id: &str, repo: &GitRepo) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().git.work;
    fold(app, "git-fold-commits", words.commits, Some(repo.commits.len().to_string()), false, || {
        let lines = repo.commits.iter().map(|commit| {
            let look = row().key(format!("git-commit-{}", commit.sha)).w_full().min_h(32.0).gap(sizes::SPACE_2).items_center().hover_group().cursor(Cursor::Pointer);
            let look = look.focus_ring(2.0, -2.0, c.focus).child(icons::sized(icons::commit(), sizes::ICON_SM).color(c.text_muted));
            let look = look.child(text(commit.subject.clone()).font(sizes::BODY).color(c.text_secondary).group_color(c.text).truncate().grow(1.0).min_w(0.0));
            let small = |words: String, font: TextStyle| text(words).font(font).color(c.text_muted);
            let look = look.children((!commit.pushed).then(|| small(words.local.to_owned(), sizes::CAPTION)));
            let look = look.child(small(commit.sha.chars().take(7).collect(), sizes::CAPTION.mono()));
            let said = if commit.pushed { commit.subject.clone() } else { format!("{}, {}", commit.subject, words.local) };
            let (id, sha) = (id.to_owned(), commit.sha.clone());
            let press = move |app: &mut Snowkite, _: &mut Tx| app.state.git.show_range(&id, Source::Range(GitRange::Commit { sha: sha.clone() }));
            row().w_full().role("listitem").child(headless::Button::new(look).label(said).on_press(press).build())
        });
        col().w_full().role("list").children(lines.collect::<Vec<_>>())
    })
}

/// The files written outside any repository.
pub(super) fn outside(app: &Snowkite, files: &[String]) -> Option<El> {
    let theme = &app.look.theme;
    let words = &t().git.work;
    (!files.is_empty()).then(|| {
        fold(app, "git-fold-outside", words.outside, Some((words.count)(files.len() as f64)), false, || {
            let lines = files.iter().map(|file| row().w_full().min_h(32.0).items_center().role("listitem").child(file_path(&home_relative(file), &theme.colors)));
            col().w_full().py(sizes::SPACE_1).role("list").children(lines.collect::<Vec<_>>())
        })
    })
}

/// Who wrote what is under review, for the step beside this one.
pub(super) fn from(path: &str, line: Option<u64>, app: &Snowkite) -> El {
    let theme = &app.look.theme;
    row().w_full().gap(6.0).items_center().child(file_path(path, &theme.colors)).children(line.map(|line| quiet(line.to_string(), theme)))
}
