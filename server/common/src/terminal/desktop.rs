//! What Snowkite opens on the user's computer: a terminal window, from the room (a click on the user's own screen), an
//! editor, a folder, and a web page in the default browser (an MCP server's sign-in).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::OnceLock;

use shared::types::{EditorKind, TerminalChoice, TerminalKind};
use tokio::process::Command;

use crate::base::environment::{self, Environment};
use crate::base::{process_tree, windows};
use crate::i18n::st;

/// The system, where what runs differs: the three are written, so that a test tries each on any of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
    Linux,
}

impl Platform {
    pub const CURRENT: Self = if cfg!(windows) {
        Self::Windows
    } else if cfg!(target_os = "macos") {
        Self::Mac
    } else {
        Self::Linux
    };
}

// A detached cmd.exe with ignored stdio exits at once when started by a process that has no console, as the app's server. Only the
// PowerShell launcher is hidden; Start-Process opens an independent, visible console window. Paths travel through the
// environment, never through shell source; the Git Bash argument is quoted for Windows argv.
const OPEN_WINDOWS_TERMINAL: &str = r#"$terminalArgs = switch ($env:OPEN_SPACE_TERMINAL_KIND) { 'cmd' { @('/d', '/k') } 'powershell' { @('-NoLogo', '-NoExit') } 'git-bash' { @('--cd="' + $env:OPEN_SPACE_TERMINAL_FOLDER.Replace([char]92, [char]47) + '"') } }; Start-Process -FilePath $env:OPEN_SPACE_TERMINAL_EXE -ArgumentList $terminalArgs -WorkingDirectory $env:OPEN_SPACE_TERMINAL_FOLDER -WindowStyle Normal"#;

/// `env[name]`, whatever the case on Windows, as Node read `process.env`.
fn variable<'a>(env: &'a Environment, name: &str) -> Option<&'a str> {
    let found = if cfg!(windows) { env.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value) } else { env.get(name) };
    found.map(String::as_str)
}

/// The folders of PATH that say where they are.
fn search_path(env: &Environment) -> Vec<PathBuf> {
    let path = variable(env, "PATH").or_else(|| variable(env, "Path")).unwrap_or_default();
    std::env::split_paths(path).filter(|folder| folder.is_absolute()).collect()
}

/// `%ProgramFiles%` and the like; with `%LOCALAPPDATA%\Programs` first or last.
fn program_folders(env: &Environment, own_first: bool) -> Vec<PathBuf> {
    let set = |name| variable(env, name).filter(|value| !value.is_empty()).map(PathBuf::from);
    let own = set("LOCALAPPDATA").map(|folder| folder.join("Programs"));
    let mut folders: Vec<PathBuf> = [set("ProgramFiles"), set("ProgramFiles(x86)")].into_iter().flatten().collect();
    if let Some(own) = own {
        folders.insert(if own_first { 0 } else { folders.len() }, own);
    }
    folders
}

fn first(candidates: impl IntoIterator<Item = PathBuf>, exists: &impl Fn(&Path) -> bool) -> Option<PathBuf> {
    candidates.into_iter().find(|candidate| candidate.is_absolute() && exists(candidate))
}

/// Fixed executable names only: a saved preference never supplies executable code or a command line.
pub fn find_terminals(env: &Environment, exists: impl Fn(&Path) -> bool) -> Vec<TerminalChoice> {
    let set = |name| variable(env, name).filter(|value| !value.is_empty());
    let system = Path::new(set("SystemRoot").unwrap_or("C:\\Windows")).join("System32");
    let search = search_path(env);
    let programs = program_folders(env, false);
    let told = set("CLAUDE_CODE_GIT_BASH_PATH").and_then(|bash| Path::new(bash).parent()?.parent().map(Path::to_path_buf));
    let around_path = search.iter().flat_map(|folder| [Some(folder.as_path()), folder.parent()]).flatten().map(Path::to_path_buf);
    let git_roots = told.into_iter().chain(around_path).chain(programs.iter().map(|folder| folder.join("Git")));

    let cmd = set("ComSpec").map_or_else(|| system.join("cmd.exe"), PathBuf::from);
    let powershell = (search.iter().map(|folder| folder.join("pwsh.exe")))
        .chain(programs.iter().map(|folder| folder.join("PowerShell").join("7").join("pwsh.exe")))
        .chain([system.join("WindowsPowerShell").join("v1.0").join("powershell.exe")]);
    let candidates = [
        (TerminalKind::Cmd, "cmd", first([cmd], &exists)),
        (TerminalKind::Powershell, "PowerShell", first(powershell, &exists)),
        (TerminalKind::GitBash, "Git Bash", first(git_roots.map(|folder| folder.join("git-bash.exe")), &exists)),
    ];
    let choice = |(id, name, file): (TerminalKind, &str, Option<PathBuf>)| Some(TerminalChoice { id, name: name.to_owned(), path: file?.to_string_lossy().into_owned() });
    candidates.into_iter().filter_map(choice).collect()
}

/// A visible terminal in the folder: the one picked in the settings on Windows (cmd when none), iTerm or Terminal on macOS.
pub async fn open_terminal(platform: Platform, folder: &str, kind: Option<&TerminalKind>) -> Result<(), String> {
    let failed = || st().terminal.failed.to_owned();
    match platform {
        Platform::Windows => {
            let kind = kind.unwrap_or(&TerminalKind::Cmd);
            let found = find_terminals(&environment::current(), |file| file.exists());
            let choice = found.iter().find(|terminal| &terminal.id == kind).ok_or_else(failed)?;
            let values = [("OPEN_SPACE_TERMINAL_EXE", choice.path.as_str()), ("OPEN_SPACE_TERMINAL_FOLDER", folder), ("OPEN_SPACE_TERMINAL_KIND", choice.id.as_str())];
            windows::script(OPEN_WINDOWS_TERMINAL, &values, windows::TIMEOUT).await.map(drop).map_err(|_| failed())
        }
        Platform::Mac => {
            let home = std::env::home_dir().unwrap_or_default();
            let mut open = Command::new("/usr/bin/open");
            open.args(mac_terminal(folder, |file| file.exists(), &home)).kill_on_drop(true);
            match tokio::time::timeout(windows::TIMEOUT, open.status()).await {
                Ok(Ok(status)) if status.success() => Ok(()),
                _ => Err(failed()),
            }
        }
        Platform::Linux => Err(st().terminal.unsupported.to_owned()),
    }
}

/// What `open` is given for a terminal on macOS.
fn mac_terminal(folder: &str, exists: impl Fn(&Path) -> bool, home: &Path) -> [String; 3] {
    let iterm = [PathBuf::from("/Applications/iTerm.app"), home.join("Applications").join("iTerm.app")];
    let application = iterm.into_iter().find(|candidate| exists(candidate)).map_or_else(|| "Terminal".to_owned(), |found| found.to_string_lossy().into_owned());
    ["-a".to_owned(), application, folder.to_owned()]
}

/// An editor found, and the program that opens a folder in it: `args`, then the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorLaunch {
    pub id: EditorKind,
    pub name: &'static str,
    pub file: PathBuf,
    pub args: Vec<String>,
}

/// Where an editor is: its command on PATH, its program on Windows (from the folder of its command, else where its
/// installer puts it; the command itself is a .cmd, which only runs through a shell), its app on macOS.
struct EditorPlace {
    id: EditorKind,
    name: &'static str,
    command: &'static str,
    from_command: &'static [&'static str],
    installed: &'static [&'static str],
    app: &'static str,
}

#[rustfmt::skip]
const EDITOR_PLACES: [EditorPlace; 3] = [
    EditorPlace { id: EditorKind::Vscode, name: "VS Code", command: "code", from_command: &["..", "Code.exe"], installed: &["Microsoft VS Code", "Code.exe"], app: "Visual Studio Code.app" },
    EditorPlace { id: EditorKind::Cursor, name: "Cursor", command: "cursor", from_command: &["..", "..", "..", "Cursor.exe"], installed: &["cursor", "Cursor.exe"], app: "Cursor.app" },
    EditorPlace { id: EditorKind::Zed, name: "Zed", command: "zed", from_command: &[], installed: &["Zed", "Zed.exe"], app: "Zed.app" },
];

/// `path.resolve(folder, ...steps)` of an absolute folder.
fn walk(folder: &Path, steps: &[&str]) -> PathBuf {
    let mut path = folder.to_path_buf();
    for step in steps {
        if *step == ".." {
            path.pop();
        } else {
            path.push(step);
        }
    }
    path
}

/// The code editors installed, by fixed names only: nothing the page sends ever names a program.
pub fn find_editors(env: &Environment, exists: impl Fn(&Path) -> bool, platform: Platform, home: &Path) -> Vec<EditorLaunch> {
    let search = search_path(env);
    let programs = program_folders(env, true);
    let find = |place: &EditorPlace| {
        let launch = |file, args| EditorLaunch { id: place.id.clone(), name: place.name, file, args };
        let on_path = |name: String| search.iter().map(move |folder| folder.join(&name));
        match platform {
            Platform::Windows => {
                let script = format!("{}.cmd", place.command);
                let next_to_command = search.iter().filter(|folder| !place.from_command.is_empty() && exists(&folder.join(&script))).map(|folder| walk(folder, place.from_command));
                let installed = programs.iter().map(|folder| walk(folder, place.installed));
                return first(next_to_command.chain(installed), &exists).map(|file| launch(file, Vec::new()));
            }
            Platform::Mac => {
                let bundles = [PathBuf::from("/Applications"), home.join("Applications")].map(|folder| folder.join(place.app));
                if let Some(bundle) = bundles.into_iter().find(|bundle| exists(bundle)) {
                    return Some(launch("/usr/bin/open".into(), vec!["-a".to_owned(), bundle.to_string_lossy().into_owned()]));
                }
            }
            Platform::Linux => {}
        }
        first(on_path(place.command.to_owned()), &exists).map(|file| launch(file, Vec::new()))
    };
    EDITOR_PLACES.iter().filter_map(find).collect()
}

/// The editors found, looked for once.
pub fn installed_editors() -> &'static [EditorLaunch] {
    static EDITORS: OnceLock<Vec<EditorLaunch>> = OnceLock::new();
    EDITORS.get_or_init(|| find_editors(&environment::current(), |file| file.exists(), Platform::CURRENT, &std::env::home_dir().unwrap_or_default()))
}

/// Opens a folder in one of the editors found, on its own: it stays open when Snowkite stops.
pub fn open_in_editor(folder: &str, kind: &EditorKind) -> Result<(), String> {
    let Some(editor) = installed_editors().iter().find(|editor| &editor.id == kind) else {
        let name = EDITOR_PLACES.iter().find(|place| &place.id == kind).map_or(kind.as_str(), |place| place.name);
        return Err((st().editor.failed)(name));
    };
    launch(editor, folder)
}

fn editor_command(editor: &EditorLaunch, folder: &str) -> Command {
    let mut command = Command::new(&editor.file);
    command.args(&editor.args).arg(folder).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Snowkite's own Electron may have set it: the editor, an Electron app too, would then run as plain Node
    command.env_remove("ELECTRON_RUN_AS_NODE");
    command
}

fn launch(editor: &EditorLaunch, folder: &str) -> Result<(), String> {
    // a group of its own, as Node's `detached`; neither the child nor its group is stopped when dropped
    process_tree::spawn(editor_command(editor, folder)).map(drop).map_err(|_| (st().editor.failed)(editor.name))
}

fn folder_opener(platform: Platform) -> &'static str {
    match platform {
        Platform::Mac => "open",
        Platform::Windows => "explorer.exe",
        Platform::Linux => "xdg-open",
    }
}

/// A folder in the Finder, the Explorer on Windows, the file manager elsewhere.
pub fn open_folder(folder: &str) {
    // nothing to say when it cannot: the old server said nothing either
    let _ = Command::new(folder_opener(Platform::CURRENT)).arg(folder).spawn();
}

/// What opens a web page: only an https address (they come from Claude Code, not from the page).
fn web_page(platform: Platform, address: &str) -> Option<(&'static str, &str)> {
    let opener = match platform {
        Platform::Mac => "open",
        Platform::Windows => "explorer",
        Platform::Linux => "xdg-open",
    };
    address.starts_with("https://").then_some((opener, address))
}

/// A web page in the default browser.
pub fn open_web_page(address: &str) {
    if let Some((opener, address)) = web_page(Platform::CURRENT, address) {
        let _ = Command::new(opener).arg(address).spawn();
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    fn joined(folders: &[&Path]) -> String {
        std::env::join_paths(folders).unwrap().into_string().unwrap()
    }

    fn text(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    /// An absolute folder that does not exist, on any system.
    fn root(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    /// reports a Windows terminal launch failure when the chosen folder disappeared
    #[cfg(windows)]
    #[tokio::test]
    async fn says_when_a_terminal_cannot_be_opened_on_windows() {
        let missing = root("missing-terminal-7f3a & 100% O'Brien");
        assert_eq!(open_terminal(Platform::Windows, text(&missing), None).await, Err(st().terminal.failed.to_owned()));
    }

    #[tokio::test]
    async fn opens_no_terminal_window_on_another_system() {
        assert_eq!(open_terminal(Platform::Linux, "/work", None).await, Err(st().terminal.unsupported.to_owned()));
    }

    #[test]
    fn opens_iterm_when_it_is_there_else_terminal_on_macos() {
        let home = root("home");
        let own = home.join("Applications").join("iTerm.app");
        assert_eq!(mac_terminal("/work", |_| false, &home), ["-a", "Terminal", "/work"]);
        assert_eq!(mac_terminal("/work", |file| file == own, &home), ["-a", text(&own), "/work"]);
        assert_eq!(mac_terminal("/work", |_| true, &home)[1], "/Applications/iTerm.app");
    }

    /// detects installed terminals, prefers PowerShell 7, and finds a portable Git installation on PATH
    #[test]
    fn detects_the_terminals_installed() {
        let root = root("terminal-detection");
        let system = root.join("Windows").join("System32");
        let git = root.join("PortableGit");
        let modern = root.join("PowerShell").join("7");
        let files = HashSet::from([system.join("cmd.exe"), modern.join("pwsh.exe"), git.join("git-bash.exe")]);
        let windows = root.join("Windows");
        let path = joined(&[&modern, &git.join("cmd")]);
        let found = find_terminals(&environment(&[("SystemRoot", text(&windows)), ("PATH", &path)]), |file| files.contains(file));
        assert_eq!(found.iter().map(|choice| choice.id.clone()).collect::<Vec<_>>(), [TerminalKind::Cmd, TerminalKind::Powershell, TerminalKind::GitBash]);
        assert_eq!((found[1].name.as_str(), found[1].path.as_str()), ("PowerShell", text(&modern.join("pwsh.exe"))));
        assert_eq!(found[2].path, text(&git.join("git-bash.exe")));
        assert_eq!(find_terminals(&Environment::new(), |_| false), []);
    }

    #[test]
    fn looks_for_git_where_claude_code_was_told_it_is_and_in_the_program_folders() {
        let root = root("git-places");
        let said = root.join("Told").join("bin").join("bash.exe");
        let told = root.join("Told").join("git-bash.exe");
        let found = find_terminals(&environment(&[("CLAUDE_CODE_GIT_BASH_PATH", text(&said))]), |file| file == told);
        assert_eq!(found.iter().map(|choice| choice.path.as_str()).collect::<Vec<_>>(), [text(&told)]);
        let installed = root.join("Local").join("Programs").join("Git").join("git-bash.exe");
        let local = root.join("Local");
        let found = find_terminals(&environment(&[("LOCALAPPDATA", text(&local))]), |file| file == installed);
        assert_eq!(found[0].path, text(&installed));
    }

    /// only accepts a known terminal preference, never an executable path or injected command
    #[tokio::test]
    async fn runs_no_program_for_an_unknown_terminal_preference() {
        for word in ["cmd", "powershell", "git-bash"] {
            assert_eq!(TerminalKind::from(word).as_str(), word);
            assert!(!matches!(TerminalKind::from(word), TerminalKind::Other(_)));
        }
        for word in ["cmd.exe /c echo injected", "D:\\tools\\custom.exe", "unknown"] {
            let kind = TerminalKind::from(word);
            assert!(matches!(kind, TerminalKind::Other(_)));
            // none of the terminals found has it: nothing is started
            assert_eq!(open_terminal(Platform::Windows, "C:\\work", Some(&kind)).await, Err(st().terminal.failed.to_owned()));
        }
    }

    /// finds an editor on Windows by the program next to its command on PATH, or where its installer puts it
    #[test]
    fn finds_an_editor_on_windows() {
        let root = root("editor-detection");
        let code = root.join("Tools").join("Microsoft VS Code");
        let cursor = root.join("Local").join("Programs").join("cursor");
        let files = HashSet::from([code.join("bin").join("code.cmd"), code.join("Code.exe"), cursor.join("Cursor.exe")]);
        let (bin, local) = (code.join("bin"), root.join("Local"));
        let env = environment(&[("PATH", text(&bin)), ("LOCALAPPDATA", text(&local))]);
        let found = find_editors(&env, |file| files.contains(file), Platform::Windows, &root);
        let launch = |id, name, file| EditorLaunch { id, name, file, args: Vec::new() };
        assert_eq!(found, [launch(EditorKind::Vscode, "VS Code", code.join("Code.exe")), launch(EditorKind::Cursor, "Cursor", cursor.join("Cursor.exe"))]);
        let empty = root.join("empty");
        assert_eq!(find_editors(&environment(&[("PATH", text(&empty))]), |_| false, Platform::Windows, &root), []);
    }

    /// finds an editor on macOS in /Applications or ~/Applications and opens it through `open -a`, else by its command
    #[test]
    fn finds_an_editor_on_macos() {
        let home = root("editor-home");
        let code = Path::new("/Applications").join("Visual Studio Code.app");
        let cursor = home.join("Applications").join("Cursor.app");
        let bin = root("opt-bin");
        let zed = bin.join("zed");
        let found = find_editors(&environment(&[("PATH", text(&bin))]), |file| file == code || file == cursor || file == zed, Platform::Mac, &home);
        let open = |id, name, bundle: &Path| EditorLaunch { id, name, file: "/usr/bin/open".into(), args: vec!["-a".to_owned(), text(bundle).to_owned()] };
        let command = EditorLaunch { id: EditorKind::Zed, name: "Zed", file: zed.clone(), args: Vec::new() };
        assert_eq!(found, [open(EditorKind::Vscode, "VS Code", &code), open(EditorKind::Cursor, "Cursor", &cursor), command]);
        assert_eq!(find_editors(&Environment::new(), |_| false, Platform::Mac, &home), []);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn starts_an_editor_on_its_own_with_the_folder_last() {
        let folder = tempfile::tempdir().unwrap();
        let said = folder.path().join("said");
        let script = format!("ps -o pgid= -p $$ > '{0}.part'; echo \"$1\" >> '{0}.part'; mv '{0}.part' '{0}'", said.display());
        let editor = EditorLaunch { id: EditorKind::Zed, name: "Zed", file: "/bin/sh".into(), args: vec!["-c".to_owned(), script, "editor".to_owned()] };
        assert!(editor_command(&editor, "/work").as_std().get_envs().any(|(name, value)| name == "ELECTRON_RUN_AS_NODE" && value.is_none()));
        assert_eq!(launch(&editor, "/work/it's here"), Ok(()));
        for _ in 0..200 {
            if said.exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        let said = std::fs::read_to_string(said).unwrap();
        let (group, rest) = said.split_once('\n').unwrap();
        // SAFETY: a number is read
        assert_ne!(group.trim(), unsafe { libc::getpgrp() }.to_string(), "a group of its own: stopping Snowkite leaves it");
        assert_eq!(rest, "/work/it's here\n");
    }

    #[tokio::test]
    async fn says_when_an_editor_does_not_start() {
        let editor = EditorLaunch { id: EditorKind::Zed, name: "Zed", file: "/no/such/editor".into(), args: Vec::new() };
        assert_eq!(launch(&editor, "/work"), Err((st().editor.failed)("Zed")));
    }

    #[test]
    fn opens_folders_and_https_pages_with_the_program_of_each_system() {
        let all = [Platform::Mac, Platform::Windows, Platform::Linux];
        assert_eq!(all.map(folder_opener), ["open", "explorer.exe", "xdg-open"]);
        let address = "https://example.com/sign-in?a=1&b=2";
        assert_eq!(all.map(|platform| web_page(platform, address).unwrap()), [("open", address), ("explorer", address), ("xdg-open", address)]);
        for refused in ["http://example.com", "file:///etc/passwd", "-a Calculator", "HTTPS://example.com", " https://example.com", ""] {
            assert_eq!(web_page(Platform::Mac, refused), None, "{refused}");
        }
    }
}
