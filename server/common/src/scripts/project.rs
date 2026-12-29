//! The commands a project offers to run (dev, test, build): the user's own for it, then what its files name. They are
//! only offered here: one runs when the user presses it, as it was shown.

use std::fs;
use std::io::Read;
use std::path::Path;

use serde_json::Value;
use shared::automation::scripts::MAX_SCRIPT_COMMAND;
use shared::types::ProjectCommand;

use crate::base::json;

const LARGEST_FILE: u64 = 1 << 20;
const MAX_COMMANDS: usize = 12;
const MAX_NAME: usize = 24;
const NO_TEST: &str = "no test specified";
const LOCK_FILES: [(&str, &str); 5] = [("pnpm-lock.yaml", "pnpm"), ("yarn.lock", "yarn"), ("bun.lock", "bun"), ("bun.lockb", "bun"), ("package-lock.json", "npm")];

fn read(file: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(file).ok().filter(|opened| opened.metadata().is_ok_and(|about| about.is_file()))?.take(LARGEST_FILE).read_to_string(&mut text).ok()?;
    Some(text)
}

fn command(name: &str, command: impl Into<String>) -> ProjectCommand {
    ProjectCommand { name: name.to_owned(), command: command.into() }
}

fn runner(folder: &Path, package: &Value) -> &'static str {
    let named = package["packageManager"].as_str().and_then(|named| LOCK_FILES.iter().find(|(_, runner)| named.split('@').next() == Some(runner)));
    let locked = || {
        let depth = folder.ancestors().position(|each| each.join(".git").exists()).map_or(1, |at| at + 1);
        folder.ancestors().take(depth).find_map(|each| LOCK_FILES.iter().find(|(file, _)| each.join(file).is_file()))
    };
    named.or_else(locked).map_or("npm", |(_, runner)| runner)
}

fn of_package(folder: &Path) -> Vec<ProjectCommand> {
    let Some(package) = read(&folder.join("package.json")).and_then(|text| json::parse(&text)) else { return Vec::new() };
    let runner = runner(folder, &package);
    let has = |script: &str| package["scripts"][script].as_str().is_some_and(|text| !text.trim().is_empty() && !text.contains(NO_TEST));
    let first = |scripts: &[&'static str]| scripts.iter().copied().find(|script| has(script));
    [first(&["dev", "start", "serve"]), first(&["test"]), first(&["build"])].into_iter().flatten().map(|script| command(script, format!("{runner} run {script}"))).collect()
}

fn of_makefile(folder: &Path) -> Vec<ProjectCommand> {
    let Some(text) = ["Makefile", "makefile"].iter().find_map(|name| read(&folder.join(name))) else { return Vec::new() };
    let names = |line: &str, target: &str| line.strip_prefix(target).map(str::trim_start).is_some_and(|rest| rest.starts_with(':') && !rest.starts_with(":="));
    ["dev", "test", "build"].into_iter().filter(|target| text.lines().any(|line| names(line, target))).map(|target| command(target, format!("make {target}"))).collect()
}

fn of_cargo(folder: &Path) -> Vec<ProjectCommand> {
    if !folder.join("Cargo.toml").is_file() {
        return Vec::new();
    }
    let runs = folder.join("src").join("main.rs").is_file().then(|| command("dev", "cargo run"));
    runs.into_iter().chain([command("test", "cargo test"), command("build", "cargo build")]).collect()
}

fn of_go(folder: &Path) -> Vec<ProjectCommand> {
    if folder.join("go.mod").is_file() { vec![command("test", "go test ./..."), command("build", "go build ./...")] } else { Vec::new() }
}

/// The user's own, one a line: "dev: npm run dev", or the command alone.
fn own(written: &str) -> Vec<ProjectCommand> {
    let read = |line: &str| {
        let line = line.trim();
        let named = line.split_once(": ").map(|(name, rest)| (name.trim(), rest.trim())).filter(|(name, rest)| !name.is_empty() && !rest.is_empty());
        let (name, text) = named.unwrap_or((line, line));
        (!line.is_empty() && text.len() <= MAX_SCRIPT_COMMAND).then(|| command(&name.chars().take(MAX_NAME).collect::<String>(), text))
    };
    written.lines().filter_map(read).collect()
}

pub fn commands_of(folder: &Path, written: &str) -> Vec<ProjectCommand> {
    let mut all: Vec<ProjectCommand> = Vec::new();
    for found in [own(written), of_package(folder), of_makefile(folder), of_cargo(folder), of_go(folder)].into_iter().flatten() {
        let taken = |each: &ProjectCommand| each.name == found.name || found.name == "dev" && matches!(each.name.as_str(), "start" | "serve");
        if !all.iter().any(taken) {
            all.push(found);
        }
    }
    all.truncate(MAX_COMMANDS);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let file = folder.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        folder
    }

    fn found(files: &[(&str, &str)], written: &str) -> Vec<String> {
        commands_of(project(files).path(), written).into_iter().map(|each| format!("{}={}", each.name, each.command)).collect()
    }

    #[test]
    fn the_scripts_of_a_package_run_with_its_own_tool() {
        let package = r#"{ "scripts": { "dev": "vite", "test": "vitest", "build": "vite build", "lint": "x" } }"#;
        assert_eq!(found(&[("package.json", package)], ""), ["dev=npm run dev", "test=npm run test", "build=npm run build"]);
        assert_eq!(found(&[("package.json", package), ("pnpm-lock.yaml", "")], "")[0], "dev=pnpm run dev");
        let named = r#"{ "packageManager": "yarn@4.1.0", "scripts": { "start": "x", "test": "echo \"Error: no test specified\" && exit 1" } }"#;
        assert_eq!(found(&[("package.json", named)], ""), ["start=yarn run start"]);
    }

    #[test]
    fn the_lock_file_of_the_repository_counts_in_its_folders_and_no_further() {
        let package = r#"{ "scripts": { "dev": "vite" } }"#;
        let root = project(&[(".git/HEAD", ""), ("bun.lock", ""), ("apps/web/package.json", package)]);
        assert_eq!(commands_of(&root.path().join("apps/web"), "")[0].command, "bun run dev");
        let nested = project(&[("bun.lock", ""), ("app/.git/HEAD", ""), ("app/package.json", package)]);
        assert_eq!(commands_of(&nested.path().join("app"), "")[0].command, "npm run dev");
    }

    #[test]
    fn a_name_is_offered_once_and_the_users_own_come_first() {
        let package = r#"{ "scripts": { "start": "x" } }"#;
        let files = [("package.json", package), ("Makefile", "dev:\n\tx\ntest: dev\n\tx\nbuild := 1\n"), ("Cargo.toml", ""), ("src/main.rs", "")];
        let offered = found(&files, "test: make check\n\n  ./run --port 1:2 \n");
        assert_eq!(offered, ["test=make check", "./run --port 1:2=./run --port 1:2", "start=npm run start", "build=cargo build"]);
    }

    #[test]
    fn a_folder_with_nothing_to_run_offers_nothing() {
        assert_eq!(found(&[("package.json", "not json"), ("README.md", "")], ""), Vec::<String>::new());
        assert_eq!(found(&[("go.mod", "")], ""), ["test=go test ./...", "build=go build ./..."]);
    }
}
