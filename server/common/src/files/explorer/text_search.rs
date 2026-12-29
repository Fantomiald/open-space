//! The search for a text in the files of a session's folder: those "@" offers (file_mentions.rs), read here rather than
//! by git, so that a folder without a repository is searched the same way. Capitals and accents do not count.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use shared::lists::search::{fold, fold_query, snippet_of};
use shared::types::{Num, TextPlace};

use super::files::Closed;
use crate::files::guard::paths::resolve_inside;

pub const MAX_TEXT_MATCHES: usize = 300;
const MAX_PER_FILE: usize = 20;
const LARGEST: u64 = 1024 * 1024;
const WIDTH: usize = 200;
const THREADS: usize = 4;
const SEARCH_TIME: Duration = Duration::from_secs(5);

/// What was found; `more`: there may be other places.
#[derive(Debug, Default, PartialEq)]
pub struct TextFound {
    pub matches: Vec<TextPlace>,
    pub more: bool,
}

fn read(file: &Path) -> Option<String> {
    fs::metadata(file).ok().filter(|info| info.is_file() && info.len() <= LARGEST)?;
    let content = fs::read(file).ok().filter(|content| !content.contains(&0))?;
    Some(String::from_utf8(content).unwrap_or_else(|odd| String::from_utf8_lossy(odd.as_bytes()).into_owned()))
}

fn holds(text: &str, wanted: &str) -> bool {
    if text.is_ascii() { text.to_ascii_lowercase().contains(wanted) } else { fold(text).folded.contains(wanted) }
}

/// The lines of a text that hold the query, and whether there are more.
fn matches_in(path: &str, text: &str, query: &str, wanted: &str) -> (Vec<TextPlace>, bool) {
    if !holds(text, wanted) {
        return (Vec::new(), false);
    }
    let lines = text.lines().enumerate().filter(|(_, line)| holds(line, wanted));
    let mut found: Vec<TextPlace> = lines
        .take(MAX_PER_FILE + 1)
        .filter_map(|(at, line)| {
            let shown = snippet_of(line.trim(), query, WIDTH)?;
            Some(TextPlace { path: path.to_owned(), line: Num((at + 1) as f64), text: shown.text, start: Num(shown.start.max(0) as f64), length: Num(shown.length as f64) })
        })
        .collect();
    let more = found.len() > MAX_PER_FILE;
    found.truncate(MAX_PER_FILE);
    (found, more)
}

/// Reads the files on a few threads until they are all read, enough was found or it takes too long.
fn scan(root: &Path, files: &[String], query: &str) -> TextFound {
    let wanted = fold_query(query);
    let until = Instant::now() + SEARCH_TIME;
    let (next, count, more) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicBool::new(false));
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                while let Some((at, file)) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|at| Some((at, files.get(at)?))) {
                    if count.load(Ordering::Relaxed) >= MAX_TEXT_MATCHES || Instant::now() > until {
                        more.store(true, Ordering::Relaxed);
                        return;
                    }
                    let Some(text) = read(&root.join(file)) else { continue };
                    let (lines, left) = matches_in(file, &text, query, &wanted);
                    more.fetch_or(left, Ordering::Relaxed);
                    if !lines.is_empty() {
                        count.fetch_add(lines.len(), Ordering::Relaxed);
                        found.lock().unwrap_or_else(PoisonError::into_inner).push((at, lines));
                    }
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    found.sort_by_key(|(at, _)| *at);
    TextFound { matches: found.into_iter().flat_map(|(_, lines)| lines).collect(), more: more.into_inner() }
}

/// The places of `root` that hold `query`, in the order of its files; nothing under two characters.
pub(super) async fn search_text(root: &Path, files: Vec<String>, query: &str, closed: &Closed) -> TextFound {
    if fold_query(query).chars().count() < 2 {
        return TextFound::default();
    }
    let (place, asked) = (root.to_owned(), query.to_owned());
    let mut found = tokio::task::spawn_blocking(move || scan(&place, &files, &asked)).await.unwrap_or_default();
    let mut last = (String::new(), false);
    found.matches.retain(|each| {
        if last.0 != each.path {
            last = (each.path.clone(), resolve_inside(root, &each.path).is_some_and(|real| !closed(&real)));
        }
        last.1
    });
    found.more |= found.matches.len() > MAX_TEXT_MATCHES;
    found.matches.truncate(MAX_TEXT_MATCHES);
    found
}
