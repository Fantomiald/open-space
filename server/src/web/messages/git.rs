//! What a page may ask of the Git panel, checked field by field (server/git-messages.ts): a path stays inside its
//! repository, a text is bounded, and nothing starts like an option of git or gh.

use std::path::{Component, Path};

use serde_json::Value;
use shared::types::{GitAction, GitRange, MergeMethod, Num, PilotMode, PilotOption, PrAction, Record, ReviewComment, ReviewEvent, SuggestFor};

use super::fields::{list_of, matching, word};
use crate::base::text;

const MAX_MESSAGE: usize = 10_000;
const MAX_BODY: usize = 60_000;
const MAX_OUTPUT: usize = 4_000;
const MAX_LIST: usize = 500;

fn said(value: &Value, max: usize) -> Option<String> {
    matching(value, |found| text::len(found) <= max && !found.contains('\0'))
}

fn filled(value: &Value, max: usize) -> Option<String> {
    said(value, max).filter(|found| !text::trim(found).is_empty())
}

/// A full path written as it reads: no "." nor "..", no separator twice.
pub(super) fn git_root(value: &Value) -> Option<String> {
    matching(value, |found| {
        let path = Path::new(found);
        let whole: std::path::PathBuf = path.components().collect();
        let ended = found.strip_suffix(std::path::MAIN_SEPARATOR).filter(|rest| !rest.is_empty()).unwrap_or(found);
        text::len(found) <= 1024 && !found.contains('\0') && path.is_absolute() && whole.as_os_str() == ended && !path.components().any(|part| part == Component::ParentDir)
    })
}

/// A path from a repository's root, as git writes it.
fn repo_path(value: &Value) -> Option<String> {
    let found = filled(value, 2048).filter(|found| !Path::new(found).has_root())?;
    let named = found.split('/').all(|name| !name.is_empty() && name != "." && name != "..");
    (named && !found.split('/').next().is_some_and(|first| first.eq_ignore_ascii_case(".git"))).then_some(found)
}

/// `^[0-9a-f]{7,64}$`, shortened names included: the panel names a commit as git listed it.
fn sha(value: &Value) -> Option<String> {
    matching(value, |found| (7..=64).contains(&found.len()) && found.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

fn files(value: &Value) -> Option<Vec<String>> {
    list_of(value, MAX_LIST, repo_path)
}

fn option(value: &Value) -> Option<PilotOption> {
    word(value, &["review", "checks", "comments", "conflicts", "merge"])
}

pub(super) fn git_range(raw: &Value) -> Option<GitRange> {
    Some(match raw["kind"].as_str()? {
        "branch" => GitRange::Branch,
        "commit" => GitRange::Commit { sha: sha(&raw["sha"])? },
        "since" => GitRange::Since { sha: sha(&raw["sha"])? },
        _ => return None,
    })
}

pub(super) fn git_action(raw: &Value) -> Option<GitAction> {
    use GitAction as A;
    let kind = raw["kind"].as_str()?;
    if kind == "seen" {
        return Some(A::Seen { point: filled(&raw["point"], 40)? });
    }
    if kind == "review" {
        let by = match raw.get("by") {
            None => None,
            Some(by) => Some(matching(by, |by| shared::lists::js::is_id(by, 60))?),
        };
        return Some(A::Review { by });
    }
    let root = git_root(&raw["root"])?;
    let on = || raw["on"].as_bool();
    let own = raw["own"] == true;
    Some(match kind {
        "commit" => {
            let branch = match raw.get("branch") {
                None => None,
                Some(branch) => Some(filled(branch, 200).filter(|branch| !branch.starts_with('-'))?),
            };
            A::Commit { root, message: filled(&raw["message"], MAX_MESSAGE)?, files: files(&raw["files"])?, push: raw["push"] == true, branch }
        }
        "push" => A::Push { root },
        "update" => A::Update { root, own },
        "discard" => A::Discard { root, path: repo_path(&raw["path"])? },
        "restore" => A::Restore { root, undo: filled(&raw["undo"], 60)? },
        "suggest" => A::Suggest { root, files: files(&raw["files"])?, r#for: word::<SuggestFor>(&raw["for"], &["commit", "pullRequest"])? },
        "open" => A::Open { root, title: filled(&raw["title"], 256)?, body: said(&raw["body"], MAX_BODY)?, draft: raw["draft"] == true },
        "settle" => A::Settle { root, files: files(&raw["files"])?, own },
        "repair" => A::Repair { root, output: said(&raw["output"], MAX_OUTPUT)? },
        "fixPoints" => A::FixPoints { root },
        "passReview" => A::PassReview { root },
        "fly" => A::Fly { root, on: on()? },
        "flyOption" => A::FlyOption { root, option: option(&raw["option"])?, on: on()? },
        _ => return None,
    })
}

/// The replies to send with a push, by thread.
fn replies(value: &Value) -> Option<Record<String>> {
    let entries = value.as_object().filter(|entries| entries.len() <= 200)?;
    entries.iter().map(|(thread, reply)| Some((thread.clone(), said(reply, MAX_MESSAGE).filter(|_| text::len(thread) <= 300)?))).collect()
}

fn review_comment(item: &Value) -> Option<ReviewComment> {
    let path = if item["path"] == "" { String::new() } else { repo_path(&item["path"])? };
    let line = match item.get("line")? {
        Value::Null => None,
        line => Some(Num(line.as_f64().filter(|line| line.fract() == 0.0 && *line > 0.0)?)),
    };
    Some(ReviewComment { path, line, text: filled(&item["text"], MAX_MESSAGE)? })
}

pub(super) fn pr_action(raw: &Value) -> Option<PrAction> {
    use PrAction as A;
    let head = || sha(&raw["headSha"]);
    let method = || word::<MergeMethod>(&raw["method"], &["squash", "merge", "rebase"]);
    Some(match raw["kind"].as_str()? {
        "triage" => A::Triage,
        "cancelFix" => A::CancelFix,
        "ready" => A::Ready,
        "reopen" => A::Reopen,
        "review" => A::Review,
        "mode" => A::Mode { mode: word::<PilotMode>(&raw["mode"], &["manual", "auto"])? },
        "option" => A::Option { option: option(&raw["option"])?, on: raw["on"].as_bool()? },
        "fix" => A::Fix { items: list_of(&raw["items"], 200, |item| filled(item, 300)).filter(|items| !items.is_empty())? },
        "choose" => A::Choose { item: filled(&raw["item"], 300)?, choice: filled(&raw["choice"], 1_000)? },
        "push" => A::Push { replies: replies(&raw["replies"])? },
        "reply" => {
            let (thread, text, resolve) = (filled(&raw["thread"], 300)?, said(&raw["text"], MAX_MESSAGE)?, raw["resolve"] == true);
            if text::trim(&text).is_empty() && !resolve {
                return None;
            }
            A::Reply { thread, text, resolve }
        }
        "rerun" => A::Rerun { check: filled(&raw["check"], 300)? },
        "method" => A::Method { method: method()? },
        "merge" => {
            let title = match raw.get("title") {
                None => None,
                Some(title) => Some(filled(title, 256)?),
            };
            let body = match raw.get("body") {
                None => None,
                Some(body) => Some(said(body, MAX_BODY)?),
            };
            A::Merge { method: method()?, head_sha: head()?, title, body }
        }
        "askReview" => A::AskReview { login: matching(&raw["login"], is_login)? },
        "submitReview" => A::SubmitReview {
            event: word::<ReviewEvent>(&raw["event"], &["COMMENT", "REQUEST_CHANGES", "APPROVE"])?,
            body: said(&raw["body"], MAX_BODY)?,
            // `asArray`: no list is no point
            points: if raw["points"].is_array() { list_of(&raw["points"], 60, review_comment)? } else { Vec::new() },
            head_sha: head()?,
        },
        _ => return None,
    })
}

/// A user or a team of a forge: `^[A-Za-z\d][\w-]{0,60}(?:\/[\w.-]{1,60})?$`.
fn is_login(login: &str) -> bool {
    let (user, team) = match login.split_once('/') {
        Some((user, team)) => (user, Some(team)),
        None => (login, None),
    };
    let named = |name: &str, others: &[u8], max: usize| (1..=max).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || others.contains(&byte));
    user.starts_with(|first: char| first.is_ascii_alphanumeric()) && named(user, b"_-", 61) && team.is_none_or(|team| named(team, b"_.-", 60))
}
