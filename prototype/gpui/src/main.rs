//! A native window on an Atrium server: the sessions, one conversation, the message box and one mod.

#[cfg(feature = "bench")]
mod bench;
mod composer;
mod feed;
mod link;
mod list;
mod modview;
#[cfg(feature = "shot")]
mod shot;
mod state;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use gpui_kit::component::Theme;
use gpui_kit::*;

use crate::link::{Link, Trouble};
use crate::window::Atrium;

actions!(atrium, [Quit]);

const USAGE: &str = "usage: ATRIUM_PAIR=<pair link> atrium-gpui [--shot <file.png> [--after <seconds>]] [--bench]";

#[derive(Debug, Default, PartialEq)]
struct Args {
    shot: Option<PathBuf>,
    after: Option<Duration>,
    bench: bool,
}

/// `shot` and `bench`: whether this build has them.
fn args(mut given: impl Iterator<Item = String>, shot: bool, bench: bool) -> Result<Args, String> {
    let mut args = Args::default();
    while let Some(arg) = given.next() {
        match arg.as_str() {
            "--shot" if !shot => return Err("--shot needs a build with --features shot".into()),
            "--bench" if !bench => return Err("--bench needs a build with --features bench".into()),
            "--shot" => args.shot = Some(given.next().ok_or(USAGE)?.into()),
            "--after" => {
                let seconds = given.next().and_then(|value| value.parse().ok()).ok_or(USAGE)?;
                args.after = Some(Duration::try_from_secs_f64(seconds).map_err(|_| USAGE)?);
            }
            "--bench" => args.bench = true,
            _ => return Err(USAGE.into()),
        }
    }
    if args.after.is_some() && args.shot.is_none() {
        return Err(USAGE.into());
    }
    Ok(args)
}

fn main() -> ExitCode {
    let started = args(std::env::args().skip(1), cfg!(feature = "shot"), cfg!(feature = "bench")).and_then(|args| Ok((args, Link::from_env()?))).and_then(|(args, link)| {
        match link.cookie() {
            // a server that is not there yet is waited for, one that says no is not
            Err(Trouble::Refused(why)) => Err(why),
            _ => Ok((args, link)),
        }
    });
    let (args, link) = match started {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let (outbox, news) = link::start(link);
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        let options = WindowOptions {
            // never in front of what is being typed elsewhere
            focus: false,
            show: args.shot.is_none() && !args.bench,
            window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(40.), px(80.)), size: size(px(1200.), px(800.)) })),
            titlebar: Some(TitlebarOptions { title: Some("Atrium (prototype)".into()), ..Default::default() }),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            Theme::sync_system_appearance(Some(window), cx);
            window.observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx)).detach();
            let atrium = cx.new(|cx| Atrium::new(outbox, news, window, cx));
            #[cfg(feature = "shot")]
            if let Some(file) = args.shot {
                shot::take(file, args.after.unwrap_or(Duration::from_secs(3)), window, cx);
            }
            #[cfg(feature = "bench")]
            if args.bench {
                bench::start(atrium.clone(), window, cx);
            }
            atrium
        })
        .detach_and_log_err(cx);
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::{Args, USAGE, args};
    use std::time::Duration;

    fn read(given: &[&str], shot: bool) -> Result<Args, String> {
        args(given.iter().map(|arg| (*arg).to_owned()), shot, false)
    }

    #[test]
    fn a_picture_is_asked_for() {
        assert_eq!(read(&["--shot", "a.png", "--after", "1.5"], true), Ok(Args { shot: Some("a.png".into()), after: Some(Duration::from_millis(1500)), bench: false }));
        assert_eq!(read(&[], true), Ok(Args::default()));
    }

    #[test]
    fn what_this_build_has_not_or_does_not_know_is_refused() {
        assert_eq!(read(&["--shot", "a.png"], false), Err("--shot needs a build with --features shot".into()));
        assert_eq!(read(&["--bench"], true), Err("--bench needs a build with --features bench".into()));
        for given in [&["--shot"][..], &["--after", "2"], &["--after", "-1", "--shot", "a"], &["http://127.0.0.1:1/pair?secret=a"]] {
            assert_eq!(read(given, true), Err(USAGE.into()), "{given:?}");
        }
    }
}
