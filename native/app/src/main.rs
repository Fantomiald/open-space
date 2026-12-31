//! The Rune window on a Snowkite server: how it is started.

use std::process::ExitCode;

use rune::Tx;
use snowkite_core::Part;
use snowkite_rune::desktop::{background, old_data, server, update, webview, window, wsl};
use snowkite_rune::{Snowkite, app, bench};

const USAGE: &str = "usage: SNOWKITE_PAIR=<pair link> snowkite-rune [--shot <file.png>] [--tree <file.json>] [--after <seconds>] [--part <name>] [--size <W>x<H>] [--theme dark|light] [--script <file.json>]";

/// The name the windows give a Linux desktop (`WM_CLASS`, Wayland `app_id`): that of the package's `snowkite.desktop`.
const LINUX_APP_ID: &str = "snowkite";

#[derive(Debug, Default, PartialEq)]
struct Args {
    shot: Option<String>,
    tree: Option<String>,
    /// how long the server has to speak before the picture and the tree are taken
    after: Option<f64>,
    part: Option<Part>,
    /// Rune's own headless flags, given to it as they are
    passed: Vec<String>,
}

/// `tooling`: whether this build has Rune's headless tools.
fn args(mut given: impl Iterator<Item = String>, tooling: bool) -> Result<Args, String> {
    let mut args = Args::default();
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--shot" | "--tree" | "--size" | "--theme" | "--script" if !tooling => return Err(format!("{arg} needs a build with --features tooling (headless.sh makes one)")),
            "--shot" => args.shot = Some(given.next().ok_or(USAGE)?),
            "--tree" => args.tree = Some(given.next().ok_or(USAGE)?),
            "--after" => {
                let seconds = given.next().and_then(|value| value.parse().ok()).filter(|seconds: &f64| seconds.is_finite() && *seconds >= 0.0);
                args.after = Some(seconds.ok_or(USAGE)?);
            }
            "--part" => args.part = Some(Part::parse(&given.next().ok_or(USAGE)?)?),
            "--size" | "--theme" | "--script" => {
                let value = given.next().ok_or(USAGE)?;
                args.passed.extend([arg, value]);
            }
            // an AppImage's starter adds the first, the Windows installer the second after an update
            "--no-sandbox" | "--updated" => {}
            _ => return Err(USAGE.into()),
        }
    }
    if (args.after.is_some() || !args.passed.is_empty()) && args.shot.is_none() && args.tree.is_none() {
        return Err(USAGE.into());
    }
    if let Some([_, theme]) = args.passed.chunks(2).find(|pair| pair[0] == "--theme" && !["dark", "light"].contains(&pair[1].as_str())) {
        return Err(format!("no theme \"{theme}\": dark or light"));
    }
    Ok(args)
}

/// What Rune reads instead: none for a window.
fn headless_flags(args: &Args) -> Vec<String> {
    let mut flags: Vec<String> = [("--snap", &args.shot), ("--tree", &args.tree)].into_iter().filter_map(|(flag, file)| Some([flag.to_owned(), file.clone()?])).flatten().collect();
    if !flags.is_empty() {
        flags.extend(["--realtime".to_owned(), "--at".to_owned(), args.after.unwrap_or(3.0).to_string()]);
        flags.extend(args.passed.iter().cloned());
    }
    flags
}

/// Every way of quitting. A hook rather than lines after `run`: macOS ends the process from inside it on Cmd+Q. A second
/// `on_quit` would replace this one, so what else quitting has to do is added here.
fn quit(snowkite: &mut Snowkite, _: &mut Tx) {
    snowkite.flush();
    wsl::keep(snowkite);
    server::stop();
    // the sessions are closed: a new version can take this one's place
    update::after_quit();
}

fn main() -> ExitCode {
    // before any other thread, and before the window picks how it is drawn
    webview::choose_display();
    if cfg!(target_os = "linux") {
        rune::set_app_id(LINUX_APP_ID);
    }

    let tooling = cfg!(any(debug_assertions, feature = "tooling"));
    // before all the rest, which reads and starts what is this computer's own
    if tooling && std::env::args().nth(1).as_deref() == Some("--bench") {
        return bench::run();
    }
    let started = args(std::env::args().skip(1), tooling).and_then(|args| {
        // before anything is read or started: a second Snowkite leaves it all to the first one
        if background::already_running() {
            return Ok(None);
        }
        old_data::carry_over();
        Ok(Some((args, server::connect()?)))
    });
    let (args, connected) = match started {
        Ok(Some(started)) => started,
        Ok(None) => return ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    // the system's language until the settings say another
    snowkite_core::words::follow(None);
    let mut snowkite = Snowkite::new(connected.outbox, connected.news, connected.link, args.part);
    snowkite.server = connected.server;
    snowkite.wsl = connected.wsl;
    if let Some(folder) = old_data::own_folder() {
        snowkite.remember(&folder);
    }
    // never the process's own arguments: the ones above are all it takes
    window::setup(background::setup(app(snowkite))).on_quit(quit).args(headless_flags(&args)).run();
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::{Args, LINUX_APP_ID, USAGE, args, headless_flags};
    use snowkite_core::Part;

    fn read(given: &[&str], tooling: bool) -> Result<Args, String> {
        args(given.iter().map(|arg| (*arg).to_owned()), tooling)
    }

    #[test]
    fn a_picture_a_tree_and_a_part_are_asked_for() {
        assert_eq!(read(&["--shot", "a.png", "--after", "1.5"], true), Ok(Args { shot: Some("a.png".into()), after: Some(1.5), ..Args::default() }));
        assert_eq!(read(&["--tree", "a.json", "--part", "graph"], true), Ok(Args { tree: Some("a.json".into()), part: Some(Part::Graph), ..Args::default() }));
        assert_eq!(read(&[], false), Ok(Args::default()));
    }

    #[test]
    fn a_build_without_the_headless_tools_never_opens_a_window_for_a_picture() {
        for flag in ["--shot", "--tree"] {
            assert_eq!(read(&[flag, "a"], false), Err(format!("{flag} needs a build with --features tooling (headless.sh makes one)")));
        }
    }

    /// The AppImage's starter, made by the packager for a Chromium app, adds it where there are no user namespaces.
    #[test]
    fn the_flag_an_appimage_adds_is_passed_over() {
        assert_eq!(read(&["--no-sandbox"], false), Ok(Args::default()));
    }

    /// The Windows installer starts the app itself once it installed an update: what it adds must open a window.
    #[test]
    fn the_flags_the_windows_installer_adds_are_passed_over() {
        let installer = include_str!("../../package/installer.nsh");
        let started: Vec<&str> = installer.lines().filter_map(|line| line.trim().strip_prefix("Exec '\"$INSTDIR\\${APP_EXECUTABLE_FILENAME}\"")).collect();
        assert_eq!(started.len(), 2, "one launch after an update, one after a first install");
        for line in started {
            let given: Vec<&str> = line.trim_end_matches('\'').split_whitespace().collect();
            assert_eq!(read(&given, false), Ok(Args::default()), "{given:?}");
        }
    }

    /// A desktop finds the launcher and the icon of a running window by this name: the packager writes the same one.
    #[test]
    fn the_window_bears_the_name_the_linux_package_is_installed_under() {
        let packager = include_str!("../../../electron-builder.yml");
        for line in [format!("executableName: {LINUX_APP_ID}\n"), format!("StartupWMClass: {LINUX_APP_ID}\n")] {
            assert!(packager.contains(&line), "electron-builder.yml lacks {line:?}");
        }
    }

    /// Its size is in the header of the program, `SizeOfStackReserve`: build.rs asks the linker for it.
    #[cfg(target_env = "msvc")]
    #[test]
    fn the_thread_of_the_window_has_as_much_stack_on_windows_as_elsewhere() {
        let program = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let header = u32::from_le_bytes(program[0x3c..0x40].try_into().unwrap()) as usize;
        assert_eq!(u64::from_le_bytes(program[header + 96..header + 104].try_into().unwrap()), 8 << 20);
    }

    #[test]
    fn what_is_not_known_is_refused() {
        for given in [&["--shot"][..], &["--after", "2"], &["--after", "-1", "--shot", "a"], &["--snap", "a"], &["http://127.0.0.1:1/pair?secret=a"]] {
            assert_eq!(read(given, true), Err(USAGE.into()), "{given:?}");
        }
        assert_eq!(read(&["--part", "list"], true), Err("no part \"list\": graph, terminal, picture or diff".into()));
    }

    #[test]
    fn a_theme_that_is_not_one_is_refused() {
        for given in [&["--shot", "a.png", "--theme", "blue"][..], &["--tree", "a.json", "--theme", "blue", "--theme", "dark"]] {
            assert_eq!(read(given, true), Err("no theme \"blue\": dark or light".into()), "{given:?}");
        }
        for theme in ["dark", "light"] {
            assert!(read(&["--shot", "a.png", "--theme", theme], true).is_ok(), "{theme}");
        }
        assert!(read(&["--shot", "a.png", "--script", "blue"], true).is_ok());
    }

    #[test]
    fn the_size_the_theme_and_the_script_of_a_picture_are_runes_own() {
        let given = ["--shot", "a.png", "--size", "900x900", "--theme", "dark", "--script", "steps.json"];
        assert_eq!(headless_flags(&read(&given, true).unwrap())[5..], given[2..]);
        for flag in ["--size", "--theme", "--script"] {
            assert_eq!(read(&[flag, "a"], false), Err(format!("{flag} needs a build with --features tooling (headless.sh makes one)")));
            assert_eq!(read(&[flag, "a"], true), Err(USAGE.into()));
            assert_eq!(read(&["--shot", "a.png", flag], true), Err(USAGE.into()));
        }
    }

    #[test]
    fn a_picture_is_taken_by_runes_own_flags_once_the_server_had_time_to_speak() {
        let flags = |given: &[&str]| headless_flags(&read(given, true).unwrap());
        assert_eq!(flags(&["--shot", "a.png"]), ["--snap", "a.png", "--realtime", "--at", "3"]);
        assert_eq!(flags(&["--shot", "a.png", "--tree", "t.json", "--after", "1.5"]), ["--snap", "a.png", "--tree", "t.json", "--realtime", "--at", "1.5"]);
        assert!(flags(&[]).is_empty());
    }
}
