//! Where the server of the Windows app runs: Windows itself, or a WSL distribution. Asked at the first launch of a
//! computer that has one, changed from the settings; each choice starts the app again.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

use rune::{Cx, El, Tx, row};
use serde_json::{Value, json};
use snowkite_core::net::link::Link;
use snowkite_core::words;

use crate::desktop::{old_data, server, update};
use crate::kit::{Button, Tone};
use crate::screens::notices;
use crate::{Place, Snowkite};

/// Names the distribution, and then nothing is asked. Empty or unset: the choice of the user.
pub const VARIABLE: &str = "SNOWKITE_WSL";
const DISTRIBUTIONS: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss";
/// Made by programs for themselves: nobody's projects are there.
const NOT_FOR_PROJECTS: [&str; 3] = ["docker-desktop", "rancher-desktop", "podman-"];

#[derive(Default)]
pub struct Wsl {
    asked: Option<Asked>,
    pub(super) next: Option<Option<String>>,
}

struct Asked {
    distributions: Vec<String>,
    /// at the first launch, no server runs until the answer: the link to one is waited for as long as this is held
    first: Option<Sender<Link>>,
}

impl Wsl {
    pub fn first(distributions: Vec<String>, link: Sender<Link>) -> Self {
        Self { asked: Some(Asked { distributions, first: Some(link) }), next: None }
    }
}

/// Whether the choice is the user's to make here.
pub fn can_choose() -> bool {
    follows_choice() && server::runs_its_own()
}

/// Whether the server runs where the user chose: no variable names another one.
pub fn follows_choice() -> bool {
    cfg!(windows) && [VARIABLE, "SNOWKITE_SERVER"].iter().all(|name| std::env::var_os(name).is_none_or(|value| value.is_empty()))
}

fn file() -> Option<PathBuf> {
    Some(old_data::folder()?.join("server.json"))
}

/// None: never asked. Some(None): Windows.
pub fn chosen() -> Option<Option<String>> {
    read(&file()?)
}

fn read(file: &Path) -> Option<Option<String>> {
    match server::read_settings(file).get("wsl")? {
        Value::String(distribution) => Some(Some(distribution.clone())),
        _ => Some(None),
    }
}

fn write(file: &Path, distribution: Option<&str>) -> std::io::Result<()> {
    std::fs::create_dir_all(file.parent().unwrap_or(file))?;
    std::fs::write(file, json!({ "wsl": distribution }).to_string())
}

/// Those of this account, its default one first. Read in the registry: `wsl.exe` offers to install WSL where it is not.
pub fn distributions() -> Vec<String> {
    let mut command = Command::new("reg");
    command.args(["query", DISTRIBUTIONS, "/s"]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // no console window
    command.output().map_or_else(|_| vec![], |output| listed(&String::from_utf8_lossy(&output.stdout)))
}

fn listed(output: &str) -> Vec<String> {
    let value = |line: &str, name: &str| Some(line.trim().strip_prefix(name)?.trim_start().strip_prefix("REG_SZ")?.trim().to_owned());
    let default = output.lines().find_map(|line| value(line, "DefaultDistribution"));
    let (mut found, mut key) = (vec![], "");
    for line in output.lines() {
        if line.starts_with("HKEY_") {
            key = line.trim();
        } else if let Some(name) = value(line, "DistributionName").filter(|name| !NOT_FOR_PROJECTS.iter().any(|start| name.starts_with(start))) {
            found.push((!default.as_ref().is_some_and(|default| key.ends_with(default.as_str())), name));
        }
    }
    found.sort();
    found.into_iter().map(|(_, name)| name).collect()
}

pub fn ask(app: &mut Snowkite, _: &mut Tx) {
    app.wsl.asked = Some(Asked { distributions: distributions(), first: None });
}

pub fn choose(app: &mut Snowkite, distribution: Option<&str>, tx: &mut Tx) {
    app.wsl.next = Some(distribution.map(str::to_owned));
    if app.wsl.asked.as_ref().is_some_and(|asked| asked.first.is_none()) {
        app.wsl.asked = None;
    }
    if matches!(update::status(app), Some(update::Status::Ready(_))) {
        // its installer starts the app again by itself
        notices::ask_restart(app, tx);
    } else {
        tx.request_relaunch();
    }
}

/// The restart was given up: nothing changes at the next launch either.
pub fn forget(app: &mut Snowkite) {
    app.wsl.next = None;
}

/// To be called as the app quits, which the user may still have refused until then.
pub fn keep(app: &mut Snowkite) {
    if let (Some(next), Some(file)) = (app.wsl.next.take(), file())
        && let Err(why) = write(&file, next.as_deref())
    {
        eprintln!("the place of the server is not kept: {why}");
    }
}

pub fn in_windows() -> &'static str {
    if words::language() == "fr" { "Utiliser Windows" } else { "Use Windows" }
}

impl Place for Wsl {
    fn overlay(app: &Snowkite, _: &mut Cx<Snowkite>) -> Option<El> {
        let asked = app.wsl.asked.as_ref()?;
        let theme = &app.look.theme;
        let french = words::language() == "fr";
        let title = if french { "Où sont tes projets ?" } else { "Where are your projects?" };
        let details = match (french, asked.first.is_some(), asked.distributions.is_empty()) {
            (true, true, _) => "Snowkite lance tes agents là où sont tes projets. Tu pourras changer d’avis dans Réglages > Dossiers et notes.",
            (false, true, _) => "Snowkite runs your agents where your projects are. You can change your mind in Settings > Folders and notes.",
            (true, _, true) => "Aucune distribution WSL n’est installée sur cet ordinateur.",
            (false, _, true) => "No WSL distribution is installed on this computer.",
            (true, ..) => "Snowkite redémarre pour lancer tes agents là où sont tes projets. Sessions et réglages sont propres à chaque endroit.",
            (false, ..) => "Snowkite starts again to run your agents where your projects are. Each place has its own sessions and settings.",
        };
        let windows = Button::new("wsl-windows", "Windows").on_press(|app: &mut Snowkite, tx: &mut Tx| choose(app, None, tx)).build(theme);
        let mut buttons = row().gap(8.0).pt(12.0).wrap();
        for (at, name) in asked.distributions.iter().enumerate() {
            let button = Button::new(format!("wsl-{name}"), format!("WSL ({name})")).tone(if at == 0 { Tone::Primary } else { Tone::default() });
            let name = name.clone();
            let button = button.on_press(move |app: &mut Snowkite, tx: &mut Tx| choose(app, Some(&name), tx)).build(theme);
            buttons = buttons.child(if at == 0 { button.autofocus() } else { button });
        }
        buttons = buttons.child(windows);
        if asked.first.is_none() {
            let cancel = if french { "Annuler" } else { "Cancel" };
            buttons = buttons.child(Button::new("wsl-cancel", cancel).tone(Tone::Quiet).on_press(|app: &mut Snowkite, _: &mut Tx| app.wsl.asked = None).build(theme));
        }
        Some(server::cover("wsl-asked", title, details, theme).items_center().justify_center().child(buttons))
    }
}

/// Said above the folders, with the way to change it.
pub fn setting(app: &Snowkite) -> Option<(String, El)> {
    if !can_choose() {
        return None;
    }
    let french = words::language() == "fr";
    let place = app.server.wsl().map_or_else(|| "Windows".to_owned(), |name| format!("WSL ({name})"));
    let note = if french { format!("Les sessions tournent dans {place}.") } else { format!("Sessions run in {place}.") };
    let change = if french { "Changer" } else { "Change" };
    Some((note, Button::new("wsl-change", change).small().on_press(ask).build(&app.look.theme)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Window, nowhere};

    const TWO: &str = "\r\nHKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\r\n    DefaultDistribution    REG_SZ    {b}\r\n\r\n\
        HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{a}\r\n    State    REG_DWORD    0x1\r\n    DistributionName    REG_SZ    Arch\r\n\r\n\
        HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{b}\r\n    DistributionName    REG_SZ    Ubuntu 24\r\n    Flavor    REG_SZ    ubuntu\r\n\r\n\
        HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Lxss\\{c}\r\n    DistributionName    REG_SZ    docker-desktop\r\n";

    #[test]
    fn the_default_distribution_comes_first_and_those_of_docker_are_left_out() {
        assert_eq!(listed(TWO), ["Ubuntu 24", "Arch"]);
        assert!(listed("").is_empty() && listed("ERROR: The system was unable to find the specified registry key").is_empty());
    }

    #[test]
    fn a_choice_is_read_back_and_windows_is_one() {
        let folder = std::env::temp_dir().join(format!("snowkite-wsl-choice-{}", std::process::id()));
        let file = folder.join("Snowkite/server.json");
        assert_eq!(read(&file), None, "never asked");
        write(&file, Some("Debian")).unwrap();
        assert_eq!(read(&file), Some(Some("Debian".to_owned())));
        write(&file, None).unwrap();
        assert_eq!(read(&file), Some(None));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_first_launch_offers_each_distribution_and_windows_and_no_way_around() {
        words::follow(Some("en"));
        let offered = |first: bool| {
            let mut window = Window::new(nowhere().0);
            let first = first.then(|| std::sync::mpsc::channel().0);
            let asked = Asked { distributions: vec!["Ubuntu".into(), "Debian".into()], first };
            window.rt.update(move |app, _| app.wsl.asked = Some(asked));
            window.frame();
            assert_eq!(window.names("alert-dialog").len(), 1);
            window.names("button")
        };
        let has = |buttons: &[String], name: &str| buttons.iter().any(|button| button == name);
        let first = offered(true);
        assert!(["WSL (Ubuntu)", "WSL (Debian)", "Windows"].iter().all(|name| has(&first, name)), "{first:?}");
        assert!(!has(&first, "Cancel"), "{first:?}");
        assert!(has(&offered(false), "Cancel"), "from the settings");
    }
}
