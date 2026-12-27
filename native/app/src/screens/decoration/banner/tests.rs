use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use super::kite::{Kite, State};
use super::train::Train;
use super::{Moment, Scene, best_of};
use crate::testing::{Window, nowhere};

const PAGE: &str = "import { TrainScene } from './src/command/scenes/train.ts';
    import { KiteScene } from './src/command/scenes/kite.ts';
    const { kind, width, hour, month, light, far, frames, presses } = JSON.parse(process.argv[1]);
    const scene = kind === 'train' ? new TrainScene(7) : new KiteScene(7, 120);
    scene.setMoment({ hour, month });
    scene.setLight(light);
    scene.resize(width);
    if (far) scene.far = far;
    const images = [];
    for (let at = 0; at <= Math.max(...frames); at++) {
        if (presses.includes(at)) scene.press(300, 10);
        scene.frame(at ? 1 / 24 : 0);
        if (frames.includes(at)) images.push(Buffer.from(scene.grid.data.buffer).toString('hex'));
    }
    console.log(JSON.stringify(images));";

struct Look {
    kind: &'static str,
    width: i32,
    hour: f64,
    month: u32,
    light: bool,
    far: f64,
    presses: &'static [i32],
}

fn worst_image(look: &Look) -> usize {
    let Look { kind, width, hour, month, light, far, presses } = *look;
    let frames = [0, 24, 97, 240, 700];
    let given = json!({ "kind": kind, "width": width, "hour": hour, "month": month, "light": light, "far": far, "frames": frames, "presses": presses });
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let done = Command::new("node").current_dir(root).args(["--input-type=module", "-e", PAGE, &given.to_string()]).output().expect("Node runs the page's code");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    let theirs: Vec<Value> = serde_json::from_slice(&done.stdout).expect("JSON");
    let mut scene: Box<dyn Scene> = match kind {
        "train" => {
            let mut train = Train::new(7);
            if far > 0.0 {
                train.go_to(far);
            }
            Box::new(train)
        }
        _ => Box::new(Kite::new(7, 120)),
    };
    scene.set_moment(Moment { hour, month });
    scene.set_light(light);
    scene.resize(width);
    let mut worst = 0;
    for at in 0..=700 {
        if presses.contains(&at) {
            scene.press(300.0, 10.0);
        }
        scene.frame(if at == 0 { 0.0 } else { 1.0 / 24.0 });
        if let Some(image) = frames.iter().position(|frame| *frame == at) {
            let theirs = theirs[image].as_str().expect("an image").as_bytes();
            let ours: String = scene.grid().data.iter().map(|byte| format!("{byte:02x}")).collect();
            assert_eq!(ours.len(), theirs.len());
            worst = worst.max(ours.as_bytes().chunks(8).zip(theirs.chunks(8)).filter(|(ours, theirs)| ours != theirs).count());
        }
    }
    worst
}

const LOOK: Look = Look { kind: "train", width: 712, hour: 11.0, month: 4, light: false, far: 0.0, presses: &[] };

#[test]
fn the_train_is_the_pages_through_every_land_season_and_hour() {
    let looks = [
        Look { presses: &[30], ..LOOK },
        Look { far: 1700.0, month: 10, hour: 6.4, ..LOOK },
        Look { far: 2700.0, month: 7, hour: 21.5, ..LOOK },
        Look { far: 4600.0, month: 1, hour: 17.9, ..LOOK },
        Look { far: 6300.0, month: 8, hour: 18.8, width: 500, ..LOOK },
        Look { far: 7700.0, month: 12, hour: 2.0, ..LOOK },
    ];
    for look in looks {
        assert!(worst_image(&look) <= 3, "far {} at {}: {} pixels", look.far, look.hour, worst_image(&look));
    }
}

#[test]
fn the_kite_is_the_pages_on_a_dark_and_a_light_style() {
    for light in [false, true] {
        let look = Look { kind: "kite", width: 1422, light, presses: &[10, 90, 130, 300, 420], ..LOOK };
        assert!(worst_image(&look) <= 3, "{} pixels", worst_image(&look));
    }
}

#[test]
fn a_game_pauses_goes_on_and_starts_again() {
    let mut game = Kite::new(7, 0);
    game.resize(1422);
    assert_eq!(game.state, State::Ready);
    game.jump();
    game.pause();
    assert_eq!(game.state, State::Paused);
    game.jump();
    assert_eq!(game.state, State::Run);
    let mut frames = 0;
    while game.state == State::Run && frames < 60 * 60 {
        game.frame(1.0 / 60.0);
        frames += 1;
    }
    assert_eq!(game.state, State::Over, "nobody jumps");
    assert!(game.best > 0 && game.best == game.score());
    game.jump();
    assert_eq!(game.state, State::Over, "not by the press that lost");
    for _ in 0..30 {
        game.frame(1.0 / 60.0);
    }
    game.jump();
    assert_eq!((game.state, game.score()), (State::Run, 0));
}

fn window_in(folder: &Path) -> Window {
    let said = include_str!("../../../../../core/src/protocol/samples/recorded.jsonl");
    let mut told: Value = said.lines().map(|line| serde_json::from_str(line).expect("JSON")).find(|told: &Value| told["t"] == "preferences").expect("settings");
    for (key, value) in [("aquarium", json!(true)), ("banner", json!("kite")), ("bannerPlace", json!("bottom")), ("reduceMotion", json!(false))] {
        told["preferences"][key] = value;
    }
    let mut window = Window::new(nowhere().0);
    window.rt.window_focus(true);
    window.rt.update(|app, _| app.remember(folder));
    window.hears(&told);
    window
}

#[test]
fn the_best_score_is_there_at_the_next_start() {
    let folder = std::env::temp_dir().join(format!("snowkite-kite-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let mut window = window_in(&folder);
    assert_eq!(best_of(&window.rt.state), 0);
    window.rt.pointer_down(600.0, 772.0);
    window.rt.pointer_up(600.0, 772.0);
    for _ in 0..60 * 60 {
        window.rt.frame(1.0 / 60.0);
    }
    let best = best_of(&window.rt.state);
    assert!(best > 0, "nobody jumps: the game is over");
    window.rt.update(|app, _| app.flush());
    drop(window);
    assert_eq!(best_of(&window_in(&folder).rt.state), best);
    std::fs::remove_dir_all(&folder).expect("the folder");
}
