//! What a new session can start from besides the branch of its folder, as the launcher's menu lists them
//! (`src/state/starts.ts`).

use shared::types::StartItem;

use crate::protocol::{FolderRepo, Isolation, StartPoints, Ticket};

#[derive(Debug, Clone, PartialEq)]
pub enum StartFrom {
    Branch(String),
    Worktree { folder: String, branch: String },
    Pull { number: u64, title: String },
    Issue { number: u64, title: String, url: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartKind {
    Branches,
    Worktrees,
    Pulls,
    Issues,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartRow {
    pub id: String,
    pub name: String,
    pub hint: String,
    /// a branch only the remote has
    pub remote: bool,
    pub from: StartFrom,
}

const FOUND: usize = 20;

fn digits(text: &str) -> Option<u64> {
    (!text.is_empty() && text.len() <= 8 && text.bytes().all(|byte| byte.is_ascii_digit())).then(|| text.parse().ok()).flatten().filter(|number| *number > 0)
}

/// The number of a pull request typed or pasted: "#12", "12", or its address in this repository.
pub fn pull_number(typed: &str, repo: &str) -> Option<u64> {
    let typed = typed.trim();
    if let Some(number) = digits(typed.strip_prefix('#').unwrap_or(typed)) {
        return Some(number);
    }
    let (_, path) = typed.strip_prefix("https://").or_else(|| typed.strip_prefix("http://"))?.split_once('/')?;
    let (at, mark) = ["/pull/", "/-/merge_requests/"].into_iter().find_map(|mark| path.find(mark).map(|at| (at, mark)))?;
    let number = path[at + mark.len()..].split(['/', '?', '#']).next()?;
    path[..at].eq_ignore_ascii_case(repo).then(|| digits(number)).flatten()
}

fn rows_of(kind: StartKind, repo: &FolderRepo, points: Option<&StartPoints>, number: Option<u64>) -> Vec<StartRow> {
    let empty = StartPoints::default();
    let points = points.unwrap_or(&empty);
    let numbered = |item: &StartItem| (item.number.0 as u64, format!("#{} {}", item.number.0, item.title));
    match kind {
        StartKind::Worktrees => points
            .worktrees
            .iter()
            .map(|tree| StartRow {
                id: format!("worktree-{}", tree.folder),
                name: tree.branch.clone(),
                hint: tree.folder.clone(),
                remote: false,
                from: StartFrom::Worktree { folder: tree.folder.clone(), branch: tree.branch.clone() },
            })
            .collect(),
        StartKind::Branches => {
            let named = |remote| {
                move |branch: &String| StartRow { id: format!("branch-{branch}"), name: branch.clone(), hint: String::new(), remote, from: StartFrom::Branch(branch.clone()) }
            };
            repo.branches.iter().map(named(false)).chain(points.remote.iter().map(named(true))).collect()
        }
        StartKind::Pulls => {
            let row = |item: &StartItem| {
                let (number, name) = numbered(item);
                StartRow { id: format!("pull-{number}"), name, hint: item.author.clone(), remote: false, from: StartFrom::Pull { number, title: item.title.clone() } }
            };
            let mut rows: Vec<StartRow> = points.pulls.iter().map(row).collect();
            let is_listed = |number: u64| points.pulls.iter().chain(&points.issues).any(|item| item.number.0 as u64 == number);
            if let Some(number) = number.filter(|number| !is_listed(*number)) {
                let from = StartFrom::Pull { number, title: String::new() };
                rows.insert(0, StartRow { id: format!("pull-{number}"), name: format!("#{number}"), hint: String::new(), remote: false, from });
            }
            rows
        }
        StartKind::Issues => {
            let row = |item: &StartItem| {
                let (number, name) = numbered(item);
                let from = StartFrom::Issue { number, title: item.title.clone(), url: item.url.clone() };
                StartRow { id: format!("issue-{number}"), name, hint: item.author.clone(), remote: false, from }
            };
            points.issues.iter().map(row).collect()
        }
    }
}

pub fn start_groups(repo: &FolderRepo, points: Option<&StartPoints>, query: &str) -> Vec<(StartKind, Vec<StartRow>)> {
    let wanted = query.trim().to_lowercase();
    let number = points.and_then(|points| points.repo.as_deref()).and_then(|repo| pull_number(query, repo));
    let fits = |row: &StartRow| {
        let same_number = |kind: &str| number.is_some_and(|number| row.id == format!("{kind}-{number}"));
        wanted.is_empty() || format!("{} {}", row.name, row.hint).to_lowercase().contains(&wanted) || same_number("pull") || same_number("issue")
    };
    let kinds = [(StartKind::Branches, 6), (StartKind::Worktrees, 4), (StartKind::Pulls, 5), (StartKind::Issues, 5)];
    let groups = kinds.map(|(kind, shown)| {
        let most = if wanted.is_empty() { shown } else { FOUND };
        (kind, rows_of(kind, repo, points, number).into_iter().filter(fits).take(most).collect::<Vec<_>>())
    });
    groups.into_iter().filter(|(_, rows)| !rows.is_empty()).collect()
}

/// The row of what was chosen; `base`: the branch a session starts from when nothing was.
pub fn start_id(from: Option<&StartFrom>, base: &str) -> String {
    match from {
        Some(StartFrom::Worktree { folder, .. }) => format!("worktree-{folder}"),
        Some(StartFrom::Pull { number, .. }) => format!("pull-{number}"),
        Some(StartFrom::Issue { number, .. }) => format!("issue-{number}"),
        Some(StartFrom::Branch(branch)) => format!("branch-{branch}"),
        None => format!("branch-{base}"),
    }
}

pub fn issue_ticket(number: u64, title: &str, url: &str) -> Ticket {
    Ticket { key: format!("#{number}"), title: title.to_owned(), url: url.to_owned() }
}

/// What the server is asked for, from what was chosen; `branch`: the one a session starts from when nothing was.
pub fn isolation_of(from: Option<&StartFrom>, branch: &str) -> Isolation {
    match from {
        Some(StartFrom::Worktree { folder, .. }) => Isolation { worktree: Some(folder.clone()), ..Isolation::default() },
        Some(StartFrom::Pull { number, .. }) => Isolation { pull: Some(*number), ..Isolation::default() },
        Some(StartFrom::Branch(base)) if base != branch => Isolation { base: Some(base.clone()), ..Isolation::default() },
        _ => Isolation::default(),
    }
}
