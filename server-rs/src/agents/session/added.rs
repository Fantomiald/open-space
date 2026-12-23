//! An agent the user added: how it is started from its command line, and which of the catalog's are on this computer
//! (findAddedAgent, findCatalog and unshimmed of server/workers/run.ts). Nothing is run to find one.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use fancy_regex::Regex;
use shared::accounts::agents::{agent_catalog, parse_custom_command};

use crate::agents::specs::agents::{AgentLaunch, custom_launch};
use crate::base::config::resolve;
use crate::base::environment::Environment;

/// Where the installers of the catalog's agents put their program when the PATH does not hold it.
const INSTALL_FOLDERS: [&str; 4] = [".local/bin", ".bun/bin", ".cargo/bin", ".npm-global/bin"];

/// The program of this name on the PATH, else where installers put it; an absolute path is taken as it is, and no program
/// is looked for relative to a folder.
fn find_program(program: &str, env: &Environment) -> Option<PathBuf> {
    let path = Path::new(program);
    // `path.isAbsolute`: Windows holds a path from its root absolute, drive or not
    if path.has_root() {
        return path.is_file().then(|| path.to_owned());
    }
    if program.contains(['/', '\\']) {
        return None;
    }
    let names = if cfg!(windows) { vec![format!("{program}.exe"), format!("{program}.cmd"), program.to_owned()] } else { vec![program.to_owned()] };
    let search = env.get("PATH").or_else(|| env.get("Path")).map(String::as_str).unwrap_or_default();
    let home = std::env::home_dir().unwrap_or_default();
    let usual = ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from);
    std::env::split_paths(search)
        .chain(INSTALL_FOLDERS.map(|folder| home.join(folder)))
        .chain(usual)
        .filter(|folder| folder.has_root())
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|candidate| candidate.is_file())
}

/// What a Windows `.cmd` shim runs, for a launch without a shell: its target, through the shim's `node.exe` or the one on
/// the PATH when the target is a script. Anything else, or a shim it cannot read, is launched as it is.
pub fn unshimmed(launch: AgentLaunch, windows: bool) -> AgentLaunch {
    // the target of an npm or pnpm shim (cmd-shim): `"%dp0%\<target>" %*`, the last one of the file
    static SHIM_TARGET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)"%~?dp0%?\\([^"%]+)"\s+%\*"#).expect("a fixed pattern"));
    let file = Path::new(&launch.file);
    if !windows || !file.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("cmd")) {
        return launch;
    }
    let Ok(bytes) = fs::read(file) else { return launch };
    let text = String::from_utf8_lossy(&bytes);
    let Some(relative) = SHIM_TARGET.captures_iter(&*text).filter_map(Result::ok).last().and_then(|found| found.get(1)) else { return launch };
    let folder = file.parent().unwrap_or(Path::new(""));
    let target = relative.as_str().split(['\\', '/']).filter(|part| !part.is_empty()).fold(folder.to_owned(), |target, part| target.join(part));
    let target = resolve(&target.to_string_lossy());
    let program = target.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    let target = target.to_string_lossy().into_owned();
    if program {
        return AgentLaunch { file: target, ..launch };
    }
    let beside = folder.join("node.exe");
    let node = if beside.exists() { beside.to_string_lossy().into_owned() } else { "node.exe".to_owned() };
    AgentLaunch { file: node, args: std::iter::once(target).chain(launch.args).collect(), ..launch }
}

/// An agent written for Node runs on the recent one found for the others, not on whatever version the PATH holds.
fn on_node(launch: AgentLaunch, node: Option<&str>) -> AgentLaunch {
    static NODE_SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#!\S*(?:/env )?\s*(?:\S*/)?node\s*\n").expect("a fixed pattern"));
    let Some(node) = node.filter(|_| !cfg!(windows)) else { return launch };
    let mut start = Vec::new();
    if fs::File::open(&launch.file).and_then(|file| file.take(64).read_to_end(&mut start)).is_err() {
        return launch;
    }
    let start: String = start.into_iter().map(char::from).collect();
    if !NODE_SCRIPT.is_match(&start).unwrap_or(false) {
        return launch;
    }
    AgentLaunch { file: node.to_owned(), args: std::iter::once(launch.file).chain(launch.args).collect(), ..launch }
}

/// An added agent's launch from its command line: the program on the cleaned PATH (or an absolute path), under Windows its
/// `.exe` then its `.cmd` (unshimmed) before the bare name. None when the line is refused (parse_custom_command) or the
/// program is not there.
pub fn find_added_agent(line: &str, env: &Environment, node: Option<&str>) -> Option<AgentLaunch> {
    let command = parse_custom_command(line).command?;
    let file = find_program(&command.program, env)?;
    let launch = custom_launch(&file.to_string_lossy(), &command, env);
    Some(on_node(unshimmed(launch, cfg!(windows)), node))
}

/// The catalog's agents whose program is on this computer, by id.
pub fn find_catalog(env: &Environment) -> Vec<String> {
    let here = |line: &str| parse_custom_command(line).command.is_some_and(|command| find_program(&command.program, env).is_some());
    agent_catalog().iter().filter(|agent| here(&agent.command)).map(|agent| agent.id.clone()).collect()
}

#[cfg(test)]
mod tests;
