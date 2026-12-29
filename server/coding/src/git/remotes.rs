//! Which remote a branch is pushed to and which one its pull request goes to, as git's own configuration says: the same
//! one for a clone of the project, two for a fork.

use shared::types::GitRemote;

use super::changes::forges::parse_remote;
use crate::base::text;

const ORIGIN: &str = "origin";
const UPSTREAM: &str = "upstream";

/// What `git config` is asked for.
pub const ASKED: [&str; 4] = ["config", "-z", "--get-regexp", r"^(remote|branch)\."];

#[derive(Debug, Clone, PartialEq)]
pub struct Remotes {
    /// a remote's name, or an address git was told to push this branch to
    pub push: String,
    pub base: String,
    pub names: Vec<String>,
}

impl Remotes {
    pub fn read(config: &str, branch: &str) -> Self {
        let entries: Vec<(&str, &str)> = config.split('\0').filter_map(|entry| entry.split_once('\n')).collect();
        let last = |key: &str| entries.iter().rev().find(|(each, _)| *each == key).map(|(_, value)| (*value).to_owned()).filter(|value| !value.is_empty());
        let mut names: Vec<String> = Vec::new();
        for (key, _) in &entries {
            if let Some(name) = key.strip_prefix("remote.").and_then(|rest| rest.strip_suffix(".url"))
                && !names.iter().any(|each| each == name)
            {
                names.push(name.to_owned());
            }
        }
        let has = |name: &str| names.iter().any(|each| each == name);
        let first = || if has(ORIGIN) || names.len() != 1 { ORIGIN.to_owned() } else { names[0].clone() };
        let chosen = names.iter().find(|name| last(&format!("remote.{name}.gh-resolved")).as_deref() == Some("base")).cloned();
        let base = chosen.unwrap_or_else(|| if has(UPSTREAM) { UPSTREAM.to_owned() } else { first() });
        let followed = || {
            let same_name = last(&format!("branch.{branch}.merge")).as_deref() == Some(&*format!("refs/heads/{branch}"));
            last(&format!("branch.{branch}.remote")).filter(|remote| same_name && remote != ".")
        };
        let push = last(&format!("branch.{branch}.pushremote")).or_else(|| last("remote.pushdefault")).or_else(followed).unwrap_or_else(first);
        Self { push, base, names }
    }

    /// Another remote the user may push to when the one used refuses them, if there is a single one.
    pub fn other(&self) -> Option<&str> {
        let mut others = self.names.iter().filter(|name| **name != self.push);
        others.next().filter(|_| others.next().is_none()).map(String::as_str)
    }
}

pub fn repository_of(address: Option<&str>) -> Option<GitRemote> {
    address.map(text::trim).and_then(parse_remote).map(|found| GitRemote { host: found.host, repo: found.repo, path: found.path, forge: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(entries: &[(&str, &str)], branch: &str) -> (String, String) {
        let config: String = entries.iter().map(|(key, value)| format!("{key}\n{value}\0")).collect();
        let found = Remotes::read(&config, branch);
        (found.push, found.base)
    }

    fn both(push: &str, base: &str) -> (String, String) {
        (push.to_owned(), base.to_owned())
    }

    #[test]
    fn a_plain_clone_has_one_remote_for_both() {
        assert_eq!(read(&[], "x"), both("origin", "origin"));
        assert_eq!(read(&[("remote.origin.url", "a")], "x"), both("origin", "origin"));
        assert_eq!(read(&[("remote.work.url", "a")], "x"), both("work", "work"));
        assert_eq!(read(&[("remote.origin.url", "a"), ("remote.fork.url", "b")], "x"), both("origin", "origin"));
    }

    #[test]
    fn a_fork_pushes_to_its_own_and_opens_in_the_project() {
        let fork = [("remote.origin.url", "a"), ("remote.upstream.url", "b")];
        assert_eq!(read(&fork, "x"), both("origin", "upstream"));
        // a branch made from the project's main follows it under another name
        let made = [&fork[..], &[("branch.x.remote", "upstream"), ("branch.x.merge", "refs/heads/main")]].concat();
        assert_eq!(read(&made, "x"), both("origin", "upstream"));
        assert_eq!(read(&[&fork[..], &[("remote.origin.gh-resolved", "base")]].concat(), "x"), both("origin", "origin"));
    }

    #[test]
    fn what_git_was_told_for_a_branch_wins_then_for_all_then_where_it_already_is() {
        let told = [("remote.origin.url", "a"), ("remote.fork.url", "b"), ("branch.x.y.remote", "fork"), ("branch.x.y.merge", "refs/heads/x.y")];
        assert_eq!(read(&told, "x.y"), both("fork", "origin"));
        let told = [&told[..], &[("remote.pushdefault", "origin")]].concat();
        assert_eq!(read(&told, "x.y"), both("origin", "origin"));
        assert_eq!(read(&[&told[..], &[("branch.x.y.pushremote", "fork")]].concat(), "x.y"), both("fork", "origin"));
    }
}
