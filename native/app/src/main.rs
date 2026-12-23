//! The Rune window on an Atrium server: how it is started.
// a browser page is not started from here, and reads none of this
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

use std::process::ExitCode;

use atrium_core::Part;
use atrium_rune::{Atrium, app, bench};

const USAGE: &str = "usage: ATRIUM_PAIR=<pair link> atrium-rune [--shot <file.png>] [--tree <file.json>] [--after <seconds>] [--part <name>] [--bench]";

#[derive(Debug, Default, PartialEq)]
struct Args {
    shot: Option<String>,
    tree: Option<String>,
    /// how long the server has to speak before the picture and the tree are taken
    after: Option<f64>,
    part: Option<Part>,
    bench: bool,
}

/// `tooling` and `bench`: whether this build has them.
fn args(mut given: impl Iterator<Item = String>, tooling: bool, bench: bool) -> Result<Args, String> {
    let mut args = Args::default();
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--shot" | "--tree" if !tooling => return Err(format!("{arg} needs a build with --features tooling (headless.sh makes one)")),
            "--bench" if !bench => return Err("--bench needs a build with --features bench".into()),
            "--shot" => args.shot = Some(given.next().ok_or(USAGE)?),
            "--tree" => args.tree = Some(given.next().ok_or(USAGE)?),
            "--after" => {
                let seconds = given.next().and_then(|value| value.parse().ok()).filter(|seconds: &f64| seconds.is_finite() && *seconds >= 0.0);
                args.after = Some(seconds.ok_or(USAGE)?);
            }
            "--part" => args.part = Some(Part::parse(&given.next().ok_or(USAGE)?)?),
            "--bench" => args.bench = true,
            _ => return Err(USAGE.into()),
        }
    }
    if (args.after.is_some() && args.shot.is_none() && args.tree.is_none()) || (args.bench && args.part.is_some()) {
        return Err(USAGE.into());
    }
    Ok(args)
}

/// What Rune reads instead: none for a window.
fn headless_flags(args: &Args) -> Vec<String> {
    let mut flags: Vec<String> = [("--snap", &args.shot), ("--tree", &args.tree)].into_iter().filter_map(|(flag, file)| Some([flag.to_owned(), file.clone()?])).flatten().collect();
    if !flags.is_empty() {
        flags.extend(["--realtime".to_owned(), "--at".to_owned(), args.after.unwrap_or(3.0).to_string()]);
    }
    flags
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> ExitCode {
    use atrium_core::link::{self, Link};

    let tooling = cfg!(any(debug_assertions, feature = "tooling"));
    let started = args(std::env::args().skip(1), tooling, cfg!(feature = "bench")).and_then(|args| Ok((args, Link::pair()?)));
    let (args, link) = match started {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let (outbox, news) = link::start(link.clone());
    let atrium = app(Atrium::new(outbox, news, Some(link), args.part));
    if args.bench {
        return bench::run(atrium);
    }
    // never the process's own arguments: the ones above are all it takes
    atrium.args(headless_flags(&args)).run();
    ExitCode::SUCCESS
}

/// A browser page starts in `web`, not here.
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(test)]
mod tests {
    use super::{Args, USAGE, args, headless_flags};
    use atrium_core::Part;

    fn read(given: &[&str], tooling: bool) -> Result<Args, String> {
        args(given.iter().map(|arg| (*arg).to_owned()), tooling, false)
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

    #[test]
    fn what_is_not_known_is_refused() {
        for given in [&["--shot"][..], &["--after", "2"], &["--after", "-1", "--shot", "a"], &["--snap", "a"], &["http://127.0.0.1:1/pair?secret=a"]] {
            assert_eq!(read(given, true), Err(USAGE.into()), "{given:?}");
        }
        assert_eq!(read(&["--part", "list"], true), Err("no part \"list\": graph, terminal, picture or diff".into()));
        assert_eq!(read(&["--bench"], true), Err("--bench needs a build with --features bench".into()));
        assert_eq!(args(["--bench", "--part", "diff"].map(str::to_owned).into_iter(), true, true), Err(USAGE.into()));
    }

    #[test]
    fn a_picture_is_taken_by_runes_own_flags_once_the_server_had_time_to_speak() {
        let flags = |given: &[&str]| headless_flags(&read(given, true).unwrap());
        assert_eq!(flags(&["--shot", "a.png"]), ["--snap", "a.png", "--realtime", "--at", "3"]);
        assert_eq!(flags(&["--shot", "a.png", "--tree", "t.json", "--after", "1.5"]), ["--snap", "a.png", "--tree", "t.json", "--realtime", "--at", "1.5"]);
        assert!(flags(&[]).is_empty());
    }
}
