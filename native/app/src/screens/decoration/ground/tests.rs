use std::path::Path;
use std::process::Command;

use rune::time::LocalTime;
use rune::{Color, Env, Pixels, Runtime, el};
use serde_json::{Value, json};

use super::daylight::{DAY, Stage, daylight, hour_of};
use super::dots::{LEVELS, Moment, dots, offset, palette};
use super::{Ground, Place};

/// What the page's own code answers: `script` reads `process.argv[1]` and prints JSON.
fn page(script: &str, given: &Value) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let done = Command::new("node").current_dir(root).args(["--input-type=module", "-e", script, &given.to_string()]).output().expect("Node runs the page's code");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).expect("JSON")
}

fn near(ours: f64, theirs: &Value) -> bool {
    (ours - theirs.as_f64().expect("a number")).abs() < 1e-9
}

#[test]
fn the_light_is_the_page_s_at_every_quarter_of_an_hour() {
    let hours: Vec<f64> = (-8..=200).map(|quarter| f64::from(quarter) / 4.0 / 2.0).collect();
    let script = "import { daylight } from './src/command/daylight.ts';
        console.log(JSON.stringify(JSON.parse(process.argv[1]).flatMap((hour) => [daylight(hour), daylight(hour, true)])));";
    let theirs = page(script, &json!(hours));
    let ours = hours.iter().flat_map(|hour| [daylight(*hour, false), daylight(*hour, true)]);
    for (ours, theirs) in ours.zip(theirs.as_array().expect("a list")) {
        assert_eq!(format!("{:?}", ours.stage).to_lowercase(), theirs["stage"].as_str().unwrap());
        for c in 0..3 {
            assert!(near(ours.tint[c], &theirs["tint"][c]) && near(ours.glow[c], &theirs["glow"][c]), "{ours:?} {theirs}");
        }
        for (ours, name) in [(ours.rays, "rays"), (ours.depth, "depth"), (ours.activity, "activity"), (ours.plankton, "plankton")] {
            assert!(near(ours, &theirs[name]), "{name}: {ours} {theirs}");
        }
    }
}

/// each stage is reached exactly at its hour
#[test]
fn each_stage_is_reached_at_its_hour() {
    for moment in &DAY {
        let light = daylight(moment.hour, false);
        assert_eq!((light.stage, light.rays, light.activity), (moment.stage, moment.rays, moment.activity));
    }
}

/// the day has more than two stages, in order
#[test]
fn the_stages_are_in_order() {
    assert!(DAY.len() >= 6 && DAY.is_sorted_by(|one, next| one.hour < next.hour));
}

/// noon is brighter and livelier than deep night
#[test]
fn noon_is_brighter_than_night() {
    let (noon, night) = (daylight(13.0, false), daylight(2.0, false));
    assert!((0..3).all(|c| noon.tint[c] > night.tint[c]));
    assert!(noon.rays > night.rays && noon.activity > night.activity && night.plankton > noon.plankton);
}

/// transitions are gradual, never a jump
#[test]
fn the_light_never_jumps() {
    let mut previous = daylight(0.0, false);
    for minute in 1..=24 * 60 {
        let next = daylight(f64::from(minute) / 60.0, false);
        assert!((next.rays - previous.rays).abs() < 0.02 && (next.depth - previous.depth).abs() < 0.03, "at minute {minute}");
        assert!((0..3).all(|c| (next.tint[c] - previous.tint[c]).abs() < 0.01), "at minute {minute}");
        previous = next;
    }
}

/// the cycle wraps around midnight
#[test]
fn the_day_starts_again_at_midnight() {
    assert_eq!(daylight(24.0, false), daylight(0.0, false));
    assert_eq!(daylight(-1.0, false), daylight(23.0, false));
    assert_eq!(daylight(0.0, false).stage, Stage::Evening);
}

/// between two stages the values sit between them
#[test]
fn between_two_stages_the_light_is_between_them() {
    let [_, dawn, morning, ..] = &DAY;
    let light = daylight((dawn.hour + morning.hour) / 2.0, false);
    assert!(light.rays > dawn.rays && light.rays < morning.rays);
}

/// a light theme keeps the night readable
#[test]
fn a_light_style_lifts_the_night() {
    let (dark, light) = (daylight(2.0, false), daylight(2.0, true));
    assert!((0..3).all(|c| light.tint[c] > dark.tint[c]) && light.depth > dark.depth);
    assert_eq!(daylight(13.0, true).tint[0], 1.0);
}

/// hourOf reads the local time
#[test]
fn the_hour_is_the_local_one() {
    // 20 December 2026, 18:30 UTC, an hour east of it
    assert_eq!(hour_of(LocalTime::at_offset(1_797_791_400_000, 3600)), 19.5);
}

#[test]
fn the_dots_are_where_the_page_puts_them() {
    let cases = json!([
        { "size": [320, 320], "seed": 0, "seconds": 3, "energy": 1, "progress": 0 },
        { "size": [544, 306], "seed": 1234, "seconds": 87.4, "energy": 0.55, "progress": 0 },
        { "size": [213.5, 384], "seed": 42, "seconds": 5000.25, "energy": 0.8, "progress": 0.3 },
        { "size": [544, 306], "seed": 7, "seconds": 12, "energy": 1, "progress": 1 },
        { "size": [14, 14], "seed": 7, "seconds": 12, "energy": 1, "progress": 0 },
        { "size": [13, 300], "seed": 7, "seconds": 12, "energy": 1, "progress": 0 },
    ]);
    // a canvas that keeps what is drawn on it
    let script = "import { createDotField } from './src/command/dot-field.ts';
        const all = JSON.parse(process.argv[1]).map(({ size, seed, seconds, energy, progress }) => {
          const drawn = [];
          let arcs = [];
          const context = {
            setTransform() {}, clearRect() {}, moveTo() {}, drawImage() {}, beginPath() { arcs = []; }, arc(x, y, r) { arcs.push([x, y, r]); },
            fill() { for (const arc of arcs) drawn.push([...arc, this.globalAlpha, this.fillStyle]); },
          };
          const field = createDotField({ getContext: () => context }, seed);
          field.setColors({ rest: 'rest', glow: 'glow', crest: 'rest' });
          field.resize(size[0], size[1], 1);
          if (progress) field.reveal(seconds, energy, null, progress); else field.frame(seconds, energy);
          return drawn;
        });
        console.log(JSON.stringify(all));";
    let theirs = page(script, &cases);
    for (case, theirs) in cases.as_array().unwrap().iter().zip(theirs.as_array().unwrap()) {
        let number = |name: &str| case[name].as_f64().unwrap();
        let moment = Moment { seconds: number("seconds"), energy: number("energy"), progress: number("progress") };
        let size = [0, 1].map(|at| case["size"][at].as_f64().unwrap());
        let mut ours = dots(size, offset(case["seed"].as_u64().unwrap()), moment);
        ours.sort_by_key(|dot| dot.level);
        let theirs = theirs.as_array().unwrap();
        assert_eq!(ours.len(), theirs.len(), "{case}");
        let colors = palette(Color::srgb(0xff0000), Color::srgb(0x0000ff));
        for (ours, theirs) in ours.iter().zip(theirs) {
            assert!(near(ours.x, &theirs[0]) && near(ours.y, &theirs[1]) && near(ours.radius, &theirs[2]), "{case}: {ours:?} {theirs}");
            if moment.progress == 0.0 {
                assert!((f64::from(colors[ours.level].a) - theirs[3].as_f64().unwrap()).abs() < 1e-6, "{ours:?} {theirs}");
            }
        }
    }
}

#[test]
fn a_dot_goes_from_the_ink_to_the_glow_then_back_a_little() {
    let (ink, glow) = (Color::srgb(0xe8e8ec), Color::srgb(0x5b8cff));
    let all = palette(ink, glow);
    let near = |one: Color, other: Color| [one.r - other.r, one.g - other.g, one.b - other.b].iter().all(|gap| gap.abs() < 0.01);
    assert!(near(all[0], ink) && near(all[5], glow));
    assert!(all[LEVELS - 1].r > glow.r && all[LEVELS - 1].r < ink.r);
    assert_eq!((all[0].a, all[LEVELS - 1].a), (0.2, 1.0));
}

/// What a test shows of a picture being drawn, in the whole window.
#[derive(Default)]
struct Shown {
    drawing: bool,
    picture: Option<Pixels>,
    reduced: bool,
    /// pushed under the bottom of the window
    away: bool,
    gone: bool,
}

mod field {
    use super::*;
    use crate::screens::decoration::ground::{Reveal, picture_field};
    use crate::testing::nowhere;
    use crate::{Atrium, MAIN};
    use futures::channel::mpsc::unbounded;
    use rune::AppSpec;
    use std::cell::RefCell;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    thread_local!(static SHOWN: RefCell<Shown> = RefCell::default());

    fn window() -> Runtime<Atrium> {
        SHOWN.with(|shown| *shown.borrow_mut() = Shown::default());
        let mut spec = AppSpec::<Atrium>::without_init("Dots", (400., 300.), |app, cx| {
            SHOWN.with_borrow(|shown| {
                if shown.reduced {
                    cx.reduced_motion(true);
                }
                let field = (!shown.gone).then(|| picture_field(app, "field", 7, shown.drawing, shown.picture.as_ref(), cx)).flatten();
                let there = field.is_some();
                let frame = el().key("frame").absolute(20.0, if shown.away { 900.0 } else { 20.0 }).size(320.0, 200.0).children(field);
                el().w_full().h_full().child(frame).child(el().key(if there { "waiting" } else { "over" }).size(1.0, 1.0))
            })
        });
        spec.poll = Some(Ground::poll);
        spec.setup = Some(|app, waker| app.waker = Some(waker));
        let (_, news) = unbounded();
        let mut rt = spec.with_state(Atrium::new(nowhere().0, news, None, None)).headless_runtime((400., 300.), Env { system_dark: true, scale: 1.0 });
        rt.window_focus(true);
        run(&mut rt, 0.2);
        rt
    }

    fn run(rt: &mut Runtime<Atrium>, seconds: f64) {
        for _ in 0..(seconds * 60.0).round() as usize {
            rt.frame(1.0 / 60.0);
        }
    }

    fn change(rt: &mut Runtime<Atrium>, change: impl FnOnce(&mut Shown)) {
        SHOWN.with_borrow_mut(change);
        rt.update(|_, _| {});
    }

    /// How many images are drawn over `seconds`.
    fn images(rt: &mut Runtime<Atrium>, seconds: f64) -> u64 {
        let rev = |rt: &Runtime<Atrium>| rt.state.ground.fields.borrow().iter().filter_map(std::rc::Weak::upgrade).map(|field| field.rev.get()).sum::<u64>();
        let before = rev(rt);
        run(rt, seconds);
        rev(rt) - before
    }

    fn energy(rt: &Runtime<Atrium>) -> f64 {
        rt.state.ground.fields.borrow()[0].upgrade().expect("a field").state.borrow().moment.energy
    }

    fn picture() -> Pixels {
        Pixels::from_rgba(2, 2, [200, 40, 40, 255].repeat(4))
    }

    #[test]
    fn it_moves_thirty_times_a_second_and_changes_what_is_drawn() {
        let mut rt = window();
        assert_eq!(rt.state.ground.fields.borrow()[0].upgrade().unwrap().window.as_deref(), Some(MAIN));
        let before = format!("{:?}", rt.instances());
        assert!((28..=31).contains(&images(&mut rt, 1.0)));
        assert_ne!(before, format!("{:?}", rt.instances()));
    }

    #[test]
    fn it_is_calm_until_the_agent_draws() {
        let mut rt = window();
        assert_eq!(energy(&rt), 0.55);
        change(&mut rt, |shown| shown.drawing = true);
        run(&mut rt, 0.3);
        assert!(energy(&rt) > 0.6 && energy(&rt) < 0.95, "little by little: {}", energy(&rt));
        run(&mut rt, 5.0);
        assert!(energy(&rt) > 0.99);
    }

    #[test]
    fn nothing_moves_with_reduced_motion() {
        let mut rt = window();
        change(&mut rt, |shown| shown.reduced = true);
        run(&mut rt, 0.2);
        let posed = format!("{:?}", rt.instances());
        assert_eq!(images(&mut rt, 10.0), 0);
        assert_eq!((rt.next_wake(), rt.animating()), (None, false), "no frame is asked for");
        assert_eq!(posed, format!("{:?}", rt.instances()));
        // the picture is there at once
        change(&mut rt, |shown| shown.picture = Some(picture()));
        run(&mut rt, 0.1);
        assert!(rt.find("over").is_some());
    }

    #[test]
    fn it_rests_while_the_window_is_behind_or_it_is_out_of_sight() {
        let mut rt = window();
        rt.window_focus(false);
        run(&mut rt, 0.2);
        assert_eq!((images(&mut rt, 10.0), rt.next_wake()), (0, None));
        rt.window_focus(true);
        assert!(images(&mut rt, 1.0) > 25, "it goes on");
        change(&mut rt, |shown| shown.away = true);
        run(&mut rt, 0.2);
        assert_eq!((images(&mut rt, 10.0), rt.next_wake()), (0, None));
        change(&mut rt, |shown| shown.away = false);
        assert!(images(&mut rt, 1.0) > 25, "it goes on");
    }

    #[test]
    fn the_picture_comes_through_the_dots_then_takes_their_place() {
        let mut rt = window();
        change(&mut rt, |shown| shown.picture = Some(picture()));
        run(&mut rt, 0.6);
        assert!(rt.find("waiting").is_some());
        let field = rt.state.ground.fields.borrow()[0].upgrade().unwrap();
        assert!(matches!(field.state.borrow().reveal, Reveal::Since(_)) && field.picture.get() > 0.9);
        drop(field);
        run(&mut rt, 0.9);
        assert!(rt.find("over").is_some());
        run(&mut rt, 0.2);
        assert_eq!((rt.next_wake(), rt.animating()), (None, false));
        assert!(rt.state.ground.fields.borrow().is_empty(), "nothing is kept of it");
        // drawn again for another reason, it does not start over
        change(&mut rt, |shown| shown.drawing = true);
        run(&mut rt, 0.2);
        assert!(rt.find("over").is_some());
    }

    #[test]
    fn what_makes_it_move_again_wakes_the_window() {
        let mut rt = window();
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        rt.update(move |app, _| {
            app.waker = Some(Arc::new(move || {
                count.fetch_add(1, Ordering::Relaxed);
            }))
        });
        let mut wakes = |change: &dyn Fn(&mut Runtime<Atrium>)| {
            change(&mut rt);
            run(&mut rt, 0.1);
            woken.swap(0, Ordering::Relaxed)
        };
        assert_eq!(wakes(&|_| ()), 0, "not while it goes on by itself");
        assert_eq!(wakes(&|rt| rt.window_focus(false)), 1);
        assert_eq!(wakes(&|rt| rt.window_focus(true)), 1);
        assert_eq!(wakes(&|rt| change(rt, |shown| shown.picture = Some(picture()))), 1);
    }

    #[test]
    fn a_window_that_loses_the_keyboard_still_gets_the_picture() {
        let mut rt = window();
        rt.window_focus(false);
        run(&mut rt, 0.2);
        change(&mut rt, |shown| shown.picture = Some(picture()));
        run(&mut rt, 1.6);
        assert!(rt.find("over").is_some());
    }

    #[test]
    fn a_picture_that_was_there_first_is_shown_at_once() {
        let mut rt = window();
        change(&mut rt, |shown| shown.gone = true);
        run(&mut rt, 0.2);
        assert!(rt.state.ground.fields.borrow().is_empty());
        change(&mut rt, |shown| (shown.gone, shown.picture) = (false, Some(picture())));
        rt.frame(1.0 / 60.0);
        assert!(rt.find("over").is_some());
    }

    #[test]
    fn it_takes_the_colours_of_another_style_while_it_rests() {
        let mut rt = window();
        change(&mut rt, |shown| shown.reduced = true);
        run(&mut rt, 0.2);
        let before = format!("{:?}", rt.instances());
        rt.update(|app, tx| app.look.choose(crate::theme::Choice::read(&json!({ "windowStyle": "light" })), tx));
        run(&mut rt, 0.2);
        assert_ne!(before, format!("{:?}", rt.instances()));
    }

    #[test]
    fn it_says_nothing_in_the_accessibility_tree() {
        let rt = window();
        assert!(!rt.accessibility_json().to_string().contains("image"));
    }
}
