//! What a tab runs, its title, and what it remembers of its output.

use shared::types::{ShellFamily, TerminalChoice, TerminalKind};

use super::desktop::Platform;
use crate::base::environment::Environment;
use crate::base::text;

/// What a tab remembers of its output, for a page that attaches later, in UTF-16 units.
pub const MAX_SCROLLBACK: usize = 256 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct ShellSpec {
    pub file: String,
    pub args: Vec<String>,
    pub title: String,
    /// added to the environment for this shell only
    pub env: Vec<(&'static str, &'static str)>,
    pub family: ShellFamily,
}

/// How far past the cut a line break is looked for.
const LINE_SEARCH: usize = 4096;

/// The shell a new tab runs. Windows: the one picked in the settings among those found (find_terminals), else cmd; for
/// Git Bash the `bash.exe` of the Git folder, not `git-bash.exe` (which opens a window of its own). macOS and Linux: the
/// user's login shell.
pub fn choose_shell(platform: Platform, kind: Option<&TerminalKind>, choices: &[TerminalChoice], env: &Environment, exists: impl Fn(&str) -> bool) -> ShellSpec {
    let variable = |name| env.get(name).map(String::as_str).filter(|value| !value.is_empty());
    let spec = |file: &str, args: &[&str], title: &str, family| ShellSpec {
        file: file.to_owned(),
        args: args.iter().map(|&arg| arg.to_owned()).collect(),
        title: title.to_owned(),
        env: Vec::new(),
        family,
    };
    if platform != Platform::Windows {
        let fallback = if platform == Platform::Mac { "/bin/zsh" } else { "/bin/bash" };
        let shell = variable("SHELL").filter(|shell| shell.starts_with('/')).unwrap_or(fallback);
        return spec(shell, &["-l"], shell.rsplit('/').next().unwrap_or(shell), ShellFamily::Posix);
    }
    let found = |id: &TerminalKind| choices.iter().find(|choice| &choice.id == id);
    let cmd = || {
        let file = found(&TerminalKind::Cmd).map(|choice| choice.path.as_str()).or_else(|| variable("ComSpec")).unwrap_or("cmd.exe");
        spec(file, &["/d"], "cmd", ShellFamily::Cmd)
    };
    let Some(choice) = found(kind.unwrap_or(&TerminalKind::Cmd)) else { return cmd() };
    match choice.id {
        TerminalKind::Powershell => spec(&choice.path, &["-NoLogo"], &choice.name, ShellFamily::Powershell),
        TerminalKind::GitBash => {
            // the separators of Windows, whatever the system this is read on
            let root = choice.path.rfind(['\\', '/']).map_or("", |end| &choice.path[..end]).replace('/', "\\");
            match [format!("{root}\\bin\\bash.exe"), format!("{root}\\usr\\bin\\bash.exe")].into_iter().find(|bash| exists(bash)) {
                // CHERE_INVOKING: Git's login profile would otherwise start in the home folder
                Some(bash) => ShellSpec { env: vec![("CHERE_INVOKING", "1")], ..spec(&bash, &["--login", "-i"], &choice.name, ShellFamily::Posix) },
                None => cmd(),
            }
        }
        _ => cmd(),
    }
}

/// What the shell is given to run one command, as if typed in it, and end with it.
pub fn running(shell: &ShellSpec, command: &str) -> Vec<String> {
    let told: &[&str] = match shell.family {
        ShellFamily::Cmd => &["/s", "/c"],
        ShellFamily::Powershell => &["-Command"],
        _ if shell.args.iter().any(|arg| arg == "-i") => &["-c"],
        _ => &["-i", "-c"],
    };
    shell.args.iter().cloned().chain(told.iter().map(|&arg| arg.to_owned())).chain([command.to_owned()]).collect()
}

/// "PowerShell", then "PowerShell 2", "PowerShell 3"... the first number not taken by a tab of the session.
pub fn tab_title(base: &str, taken: &[&str]) -> String {
    if !taken.contains(&base) {
        return base.to_owned();
    }
    (2..).map(|number| format!("{base} {number}")).find(|title| !taken.contains(&title.as_str())).expect("a session has a few tabs")
}

/// The scrollback with `chunk` added, cut from its start to `max` UTF-16 units or a little less: it then begins after the
/// next line break (a replay must not start inside an escape sequence), else never between the two halves of an emoji.
pub fn append_scrollback(scrollback: &str, chunk: &str, max: usize) -> String {
    let mut all = [scrollback, chunk].concat();
    let length = text::len(&all);
    if length <= max {
        return all;
    }
    let start = length - max;
    // the first character that starts at the cut or after it: half of an emoji is left out
    let mut units = 0;
    let (cut, at) = all
        .char_indices()
        .find_map(|(byte, character)| {
            let here = units;
            units += character.len_utf16();
            (here >= start).then_some((byte, here))
        })
        .unwrap_or((all.len(), length));
    let after_line = all[cut..].find('\n').map(|end| cut + end).filter(|&end| at - start + text::len(&all[cut..end]) < LINE_SEARCH);
    all.drain(..after_line.map_or(cut, |end| end + 1));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASH: &str = "C:\\Program Files\\Git\\bin\\bash.exe";

    fn choices() -> Vec<TerminalChoice> {
        let choice = |id, name: &str, path: &str| TerminalChoice { id, name: name.to_owned(), path: path.to_owned() };
        vec![
            choice(TerminalKind::Cmd, "cmd", "C:\\Windows\\System32\\cmd.exe"),
            choice(TerminalKind::Powershell, "PowerShell", "C:\\Program Files\\PowerShell\\7\\pwsh.exe"),
            choice(TerminalKind::GitBash, "Git Bash", "C:\\Program Files\\Git\\git-bash.exe"),
        ]
    }

    fn environment(pairs: &[(&str, &str)]) -> Environment {
        pairs.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect()
    }

    fn windows(kind: Option<TerminalKind>) -> ShellSpec {
        choose_shell(Platform::Windows, kind.as_ref(), &choices(), &Environment::new(), |file| file == BASH)
    }

    /// is the one picked in the settings on Windows, cmd when none
    #[test]
    fn takes_the_shell_of_the_settings_on_windows() {
        let powershell = windows(Some(TerminalKind::Powershell));
        assert_eq!(powershell.file, "C:\\Program Files\\PowerShell\\7\\pwsh.exe");
        assert_eq!(powershell.args, ["-NoLogo"]);
        assert_eq!(powershell.title, "PowerShell");
        assert_eq!(windows(None).file, "C:\\Windows\\System32\\cmd.exe");
        assert_eq!(windows(Some(TerminalKind::Cmd)).title, "cmd");
        assert_eq!(
            [powershell.family, windows(Some(TerminalKind::Cmd)).family, windows(Some(TerminalKind::GitBash)).family],
            [ShellFamily::Powershell, ShellFamily::Cmd, ShellFamily::Posix]
        );
    }

    /// runs Git’s bash.exe, not git-bash.exe which opens a window of its own, and stays in the folder
    #[test]
    fn runs_the_bash_of_git() {
        let shell = windows(Some(TerminalKind::GitBash));
        assert_eq!(shell.file, BASH);
        assert_eq!(shell.args, ["--login", "-i"]);
        assert_eq!(shell.env, [("CHERE_INVOKING", "1")]);
        // the second place Git puts it, and a choice written with forward slashes
        let usr = "D:\\Git\\usr\\bin\\bash.exe";
        let choice = TerminalChoice { id: TerminalKind::GitBash, name: "Git Bash".to_owned(), path: "D:/Git/git-bash.exe".to_owned() };
        assert_eq!(choose_shell(Platform::Windows, Some(&TerminalKind::GitBash), &[choice], &Environment::new(), |file| file == usr).file, usr);
    }

    /// falls back to cmd when the picked shell is gone or has no bash.exe
    #[test]
    fn falls_back_to_cmd() {
        let without_bash = choose_shell(Platform::Windows, Some(&TerminalKind::GitBash), &choices(), &Environment::new(), |_| false);
        assert_eq!((without_bash.title.as_str(), without_bash.family), ("cmd", ShellFamily::Cmd));
        let gone: Vec<_> = choices().into_iter().filter(|choice| choice.id != TerminalKind::Powershell).collect();
        assert_eq!(choose_shell(Platform::Windows, Some(&TerminalKind::Powershell), &gone, &Environment::new(), |_| true).title, "cmd");
        let found = choose_shell(Platform::Windows, Some(&TerminalKind::Cmd), &[], &environment(&[("ComSpec", "D:\\x\\cmd.exe")]), |_| true);
        assert_eq!((found.file.as_str(), found.args.as_slice()), ("D:\\x\\cmd.exe", ["/d".to_owned()].as_slice()));
        let bare = choose_shell(Platform::Windows, None, &[], &environment(&[("ComSpec", "")]), |_| true);
        assert_eq!(bare.file, "cmd.exe");
    }

    /// is the login shell elsewhere, with a default per system
    #[test]
    fn takes_the_login_shell_elsewhere() {
        let on = |platform, shell: Option<&str>| {
            let env = shell.map_or_else(Environment::new, |shell| environment(&[("SHELL", shell)]));
            choose_shell(platform, Some(&TerminalKind::Powershell), &choices(), &env, |_| true)
        };
        let fish = on(Platform::Mac, Some("/opt/homebrew/bin/fish"));
        assert_eq!((fish.file.as_str(), fish.title.as_str()), ("/opt/homebrew/bin/fish", "fish"));
        assert_eq!(on(Platform::Mac, Some("/bin/zsh")).args, ["-l"]);
        assert_eq!(on(Platform::Mac, None).file, "/bin/zsh");
        assert_eq!(on(Platform::Linux, None).file, "/bin/bash");
        assert_eq!(on(Platform::Linux, Some("zsh")).file, "/bin/bash", "a SHELL that is not an absolute path is not run");
    }

    /// number the shells of a session from the second, reusing a freed number
    #[test]
    fn numbers_the_shells_of_a_session() {
        assert_eq!(tab_title("zsh", &[]), "zsh");
        assert_eq!(tab_title("zsh", &["zsh"]), "zsh 2");
        assert_eq!(tab_title("zsh", &["zsh", "zsh 2", "zsh 3"]), "zsh 4");
        assert_eq!(tab_title("zsh", &["zsh", "zsh 3"]), "zsh 2");
    }

    /// keeps the end of the output, up to the limit
    #[test]
    fn keeps_the_end_of_the_output() {
        assert_eq!(append_scrollback("abc", "def", 10), "abcdef");
        assert_eq!(append_scrollback("abcdef", "ghij", 5), "fghij");
        assert_eq!(append_scrollback("", &"x".repeat(20), 5), "xxxxx");
        // a length is counted as the page counts it: é is one, not two bytes
        assert_eq!(append_scrollback("ééé", "éé", 4), "éééé");
    }

    /// starts after a line break, not inside an escape sequence
    #[test]
    fn starts_after_a_line_break() {
        assert_eq!(append_scrollback("\u{1b}[31mred\u{1b}[0m\nline two\n", "tail", 20), "line two\ntail");
        assert_eq!(append_scrollback(&"x".repeat(10_000), &"y".repeat(10), 20).len(), 20, "a break too far away is not looked for");
        // a break 4096 units past the cut is too far, one less is not
        let far = |max| append_scrollback(&format!("{}\n", "a".repeat(10_000)), "tail", max).len();
        assert_eq!((far(4_100), far(4_101)), (4, 4_101));
    }

    /// never starts in the middle of an emoji
    #[test]
    fn never_starts_in_the_middle_of_an_emoji() {
        // the cut falls between the two halves of the emoji: it goes whole or not at all
        assert_eq!(append_scrollback("ab😀", "cd", 3), "cd");
        assert_eq!(append_scrollback("ab😀", "cd", 4), "😀cd");
    }
}
