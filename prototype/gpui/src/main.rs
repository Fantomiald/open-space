//! A native window on an Atrium server: the sessions, one conversation, the message box and one mod. What is not
//! drawing is in `atrium_core`, shared with the other prototype.

#[cfg(feature = "bench")]
mod bench;
mod composer;
mod feed;
mod list;
mod modview;
mod parts;
#[cfg(feature = "shot")]
mod shot;
mod window;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use atrium_core::Part;
use atrium_core::link::{self, Link};
use gpui_kit::component::Theme;
use gpui_kit::*;

use crate::window::Atrium;

actions!(atrium, [Quit]);

const USAGE: &str = "usage: ATRIUM_PAIR=<pair link> atrium-gpui [--shot <file.png> [--after <seconds>]] [--part <name>] [--bench]";

#[derive(Debug, Default, PartialEq)]
struct Args {
    shot: Option<PathBuf>,
    after: Option<Duration>,
    bench: bool,
    part: Option<Part>,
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
            "--part" => args.part = Some(Part::parse(&given.next().ok_or(USAGE)?)?),
            _ => return Err(USAGE.into()),
        }
    }
    if (args.after.is_some() && args.shot.is_none()) || (args.bench && args.part.is_some()) {
        return Err(USAGE.into());
    }
    Ok(args)
}

/// Opens the window on what `build` makes, and takes its picture when one is asked.
fn open<V: Render>(args: &Args, cx: &mut App, build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static) {
    let options = WindowOptions {
        // never in front of what is being typed elsewhere
        focus: false,
        show: args.shot.is_none() && !args.bench,
        window_bounds: Some(WindowBounds::Windowed(Bounds { origin: point(px(40.), px(80.)), size: size(px(1200.), px(800.)) })),
        titlebar: Some(TitlebarOptions { title: Some("Atrium (prototype)".into()), ..Default::default() }),
        ..Default::default()
    };
    #[cfg(feature = "shot")]
    let (shot, after) = (args.shot.clone(), args.after.unwrap_or(Duration::from_secs(3)));
    gpui_kit::open_window(options, cx, move |window, cx| {
        Theme::sync_system_appearance(Some(window), cx);
        window.observe_window_appearance(|window, cx| Theme::sync_system_appearance(Some(window), cx)).detach();
        let view = build(window, cx);
        #[cfg(feature = "shot")]
        if let Some(file) = shot {
            shot::take(file, after, window, cx);
        }
        view
    })
    .detach_and_log_err(cx);
}

fn main() -> ExitCode {
    let started = args(std::env::args().skip(1), cfg!(feature = "shot"), cfg!(feature = "bench")).and_then(|args| Ok((args, Link::pair()?)));
    let (args, link) = match started {
        Ok(started) => started,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let (outbox, news) = link::start(link.clone());
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        if let Some(part) = args.part {
            open(&args, cx, move |window, cx| {
                let given = parts::Given { model: window::follow(outbox.clone(), news, cx), outbox, link };
                parts::alone(part, given, window, cx)
            });
            return;
        }
        #[cfg(feature = "bench")]
        let bench = args.bench;
        open(&args, cx, move |window, cx| {
            let atrium = cx.new(|cx| Atrium::new(outbox, news, window, cx));
            #[cfg(feature = "bench")]
            if bench {
                bench::start(atrium.clone(), window, cx);
            }
            atrium
        });
    });
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    // not `super::*`: GPUI's own `test` macro is in it
    use super::{Args, Part, USAGE, args};
    use std::time::Duration;

    fn read(given: &[&str], shot: bool) -> Result<Args, String> {
        args(given.iter().map(|arg| (*arg).to_owned()), shot, false)
    }

    #[test]
    fn a_picture_is_asked_for() {
        assert_eq!(read(&["--shot", "a.png", "--after", "1.5"], true), Ok(Args { shot: Some("a.png".into()), after: Some(Duration::from_millis(1500)), ..Args::default() }));
        assert_eq!(read(&[], true), Ok(Args::default()));
    }

    #[test]
    fn a_part_is_asked_for_alone() {
        assert_eq!(read(&["--part", "terminal"], false), Ok(Args { part: Some(Part::Terminal), ..Args::default() }));
        assert_eq!(read(&["--part", "list"], false), Err("no part \"list\": graph, terminal, picture or diff".into()));
        assert_eq!(read(&["--part"], false), Err(USAGE.into()));
        // the bench types in the message box, which a part alone does not have
        assert_eq!(args(["--bench", "--part", "diff"].map(str::to_owned).into_iter(), false, true), Err(USAGE.into()));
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
