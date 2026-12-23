//! The languages the system asks for, preferred first, as a browser lists them.

use std::process::Command;
use std::sync::OnceLock;

/// Read once: as for the page, a new system language is taken at the next start.
pub fn languages() -> &'static [String] {
    static LANGUAGES: OnceLock<Vec<String>> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        if cfg!(target_os = "macos") {
            from_defaults(&said("/usr/bin/defaults", &["read", "-g", "AppleLanguages"]))
        } else if cfg!(windows) {
            from_registry(&said("reg", &["query", r"HKCU\Control Panel\International\User Profile", "/v", "Languages"]))
        } else {
            from_environment(|name| std::env::var(name).ok())
        }
    })
}

/// What a command prints, or nothing: the words are then English, as the page's are for a browser that says nothing.
fn said(program: &str, args: &[&str]) -> String {
    let mut command = Command::new(program);
    command.args(args);
    // no console window flashes over the app
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    command.output().ok().filter(|output| output.status.success()).map_or_else(String::new, |output| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The list `defaults read` writes: one language a line, between brackets.
pub fn from_defaults(output: &str) -> Vec<String> {
    output.lines().map(|line| line.trim().trim_end_matches(',').trim_matches('"')).filter(|tag| !tag.is_empty() && *tag != "(" && *tag != ")").map(str::to_owned).collect()
}

/// The value `reg query` writes, its entries joined by `\0`.
pub fn from_registry(output: &str) -> Vec<String> {
    let value = output.lines().find_map(|line| line.split_once("REG_MULTI_SZ")).map_or("", |(_, value)| value.trim());
    value.split(r"\0").filter(|tag| !tag.is_empty()).map(str::to_owned).collect()
}

/// The locale of a Linux session, `LANGUAGE` first; none under the `C` locale.
pub fn from_environment(variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let tag = |locale: &str| locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    let Some(locale) = ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|name| variable(name).filter(|value| !value.is_empty())) else { return Vec::new() };
    let locale = tag(&locale);
    if locale == "C" || locale == "POSIX" {
        return Vec::new();
    }
    let preferred = variable("LANGUAGE").unwrap_or_default();
    preferred.split(':').map(tag).chain([locale]).filter(|tag| !tag.is_empty()).collect()
}
