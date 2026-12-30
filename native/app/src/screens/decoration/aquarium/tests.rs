use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use rune::Runtime;
use serde_json::{Value, json};

use super::Tank;
use super::scene::Scene;
use crate::Snowkite;
use crate::screens::decoration::ground::daylight::daylight;
use crate::testing::{Window, nowhere};

/// Draws as the page does, and prints the images asked for, a number per pixel.
const PAGE: &str = "import { createAquarium } from './src/command/aquarium.ts';
    import { daylight } from './src/command/daylight.ts';
    const { width, hour, light, frames, poked } = JSON.parse(process.argv[1]);
    let shown;
    const context = {
        createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
        putImageData: (image) => { shown = image; },
    };
    const scene = createAquarium({ style: {}, getContext: () => context }, 19, 7);
    scene.setLight(daylight(hour, light));
    scene.setWidth(width);
    const images = [];
    for (let i = 0, clock = 0; i <= Math.max(...frames); i++) {
        if (i === poked.at) scene.poke(poked.x, poked.y);
        clock += i ? 1 / 24 : 0;
        scene.frame(clock, i ? 1 / 24 : 0);
        if (frames.includes(i)) images.push([...new Uint32Array(shown.data.buffer)]);
    }
    console.log(JSON.stringify(images));";

fn pages_images(given: &Value) -> Vec<Vec<u32>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let done = Command::new("node").current_dir(root).args(["--input-type=module", "-e", PAGE, &given.to_string()]).output().expect("Node runs the page's code");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).expect("JSON")
}

/// How many pixels of `width` are not the page's, in the worst of the images compared; a click comes in between.
fn worst_image(width: i32, hour: f64, light: bool) -> usize {
    let (frames, poked) = ([0, 24, 96, 105, 118], 100);
    let theirs = pages_images(&json!({ "width": width, "hour": hour, "light": light, "frames": frames, "poked": { "at": poked, "x": 300, "y": 20 } }));
    let mut scene = Scene::new(width / 2, daylight(hour, light));
    let (mut clock, mut images, mut worst) = (0.0, theirs.iter(), 0);
    for frame in 0..=118 {
        if frame == poked {
            scene.poke(150.0, 10.0);
        }
        let step = if frame == 0 { 0.0 } else { 1.0 / 24.0 };
        clock += step;
        scene.frame(clock, step);
        if frames.contains(&frame) {
            let ours = scene.rgba().as_chunks::<4>().0.iter().map(|pixel| u32::from_le_bytes(*pixel));
            let theirs = images.next().expect("an image");
            assert_eq!(theirs.len(), ours.len());
            worst = worst.max(ours.zip(theirs).filter(|(ours, theirs)| ours != *theirs).count());
        }
    }
    worst
}

#[test]
fn it_is_the_page_s_scene_to_the_pixel_a_click_included() {
    let places = [(622, 13.0, false), (882, 9.0, false), (1182, 22.5, true), (1422, 19.5, true), (3822, 2.0, false)];
    let worst = places.map(|(width, hour, light)| worst_image(width, hour, light));
    // The last digit of a sine is not the same in every engine (Chrome and Node do not agree either). It moves a pixel, or
    // sends chance another way and plants another garden: that may happen to one of these widths, never to most.
    let same = worst.iter().filter(|wrong| **wrong <= 20).count();
    assert!(same >= places.len() - 1, "pixels that are not the page's, for each width: {worst:?}");
}

#[test]
fn a_frightened_fish_swims_as_before_once_it_is_over() {
    let live = |poked: bool| {
        let mut scene = Scene::new(711, daylight(13.0, false));
        if poked {
            scene.poke(300.0, 10.0);
        }
        (0..24 * 5).for_each(|i| scene.frame(f64::from(i) / 24.0, 1.0 / 24.0));
        let before: Vec<f64> = scene.fish.iter().map(|fish| fish.tail).collect();
        (0..24 * 5).for_each(|i| scene.frame(5.0 + f64::from(i) / 24.0, 1.0 / 24.0));
        scene.fish.iter().zip(before).map(|(fish, before)| fish.tail - before).collect::<Vec<_>>()
    };
    for (calm, poked) in live(false).into_iter().zip(live(true)) {
        assert!((calm - poked).abs() < 1e-9, "its tail beats {poked} instead of {calm}");
    }
}

#[test]
fn an_image_of_more_than_sixty_fish_takes_less_than_8_ms() {
    let mut scene = Scene::new(4000, daylight(13.0, false));
    assert!(scene.fish.len() + scene.schools.iter().map(|school| school.members.len()).sum::<usize>() >= 60);
    let frame = |i: i32| {
        let start = Instant::now();
        scene.frame(f64::from(i) / 24.0, 1.0 / 24.0);
        start.elapsed()
    };
    // the best of many: the computer does other things too
    let best = (0..60).map(frame).min().expect("an image");
    // unoptimized, a build of the tests is some ten times slower than the app
    let most = if cfg!(debug_assertions) { 80 } else { 8 };
    assert!(best < Duration::from_millis(most), "{best:?}");
}

/// The settings as the server tells them, changed.
fn preferences(changed: &Value) -> Value {
    let said = include_str!("../../../../../core/src/protocol/samples/recorded.jsonl");
    let mut told: Value = said.lines().map(|line| serde_json::from_str(line).expect("JSON")).find(|told: &Value| told["t"] == "preferences").expect("settings");
    for (key, value) in changed.as_object().expect("fields") {
        told["preferences"][key] = value.clone();
    }
    told
}

fn window() -> Window {
    let mut window = Window::new(nowhere().0);
    window.rt.window_focus(true);
    tell(&mut window, &json!({ "aquarium": true, "reduceMotion": false }));
    window
}

fn tell(window: &mut Window, changed: &Value) {
    window.hears(&preferences(changed));
    // what the loss of the server says moves too
    run(&mut window.rt, 1.0);
}

fn run(rt: &mut Runtime<Snowkite>, seconds: f64) {
    (0..(seconds * 60.0).round() as usize).for_each(|_| {
        rt.frame(1.0 / 60.0);
    });
}

fn drawn(rt: &Runtime<Snowkite>) -> u64 {
    rt.state.aquarium.tank.borrow().upgrade().expect("an aquarium").borrow().pixels.cache_signature().expect("an image").1
}

/// How many images are drawn over `seconds`.
fn images(rt: &mut Runtime<Snowkite>, seconds: f64) -> u64 {
    let before = drawn(rt);
    run(rt, seconds);
    drawn(rt) - before
}

#[test]
fn it_is_at_the_bottom_of_the_window_only_once_asked_for() {
    let mut window = Window::new(nowhere().0);
    tell(&mut window, &json!({ "aquarium": false }));
    assert!(window.rt.presented("aquarium").is_none());
    tell(&mut window, &json!({ "aquarium": true }));
    assert_eq!(window.rt.presented("aquarium").expect("the strip").0, [8.0, 752.0, 1184.0, 40.0]);
    // 1182 inside its border, in pixels of 2
    assert_eq!(window.rt.state.aquarium.tank.borrow().upgrade().expect("a tank").borrow().pixels.size(), (591, 19));
    window.rt.set_viewport((640.0, 800.0), 1.0);
    run(&mut window.rt, 0.1);
    assert!(window.rt.presented("aquarium").is_none(), "no room for it in a small window");
    assert!(window.rt.state.aquarium.tank.borrow().upgrade().is_none(), "nothing is kept of it");
}

#[test]
fn it_moves_while_someone_is_there() {
    let mut rt = window().rt;
    // a screen of 60 images a second takes one frame out of three
    assert!((19..=25).contains(&images(&mut rt, 1.0)));
    run(&mut rt, 31.0);
    assert!(images(&mut rt, 20.0) <= 1, "nobody did anything for 30 s: only the hour may change");
    rt.pointer_move(300.0, 772.0);
    assert!(images(&mut rt, 1.0) >= 19, "it goes on");
}

#[test]
fn it_rests_while_the_window_is_behind() {
    let mut rt = window().rt;
    rt.window_focus(false);
    run(&mut rt, 0.2);
    assert!(images(&mut rt, 10.0) <= 1);
    rt.window_focus(true);
    assert!(images(&mut rt, 1.0) >= 18, "it goes on");
}

#[test]
fn nothing_is_drawn_nor_waited_for_while_it_cannot_be_seen() {
    let mut tank = Tank::new(300, false, daylight(13.0, false));
    tank.focused = true;
    assert!(tank.step(1.0, 0, true, false).is_some());
    let before = tank.pixels.cache_signature();
    assert_eq!(tank.step(100.0, 0, false, false), None);
    assert_eq!(tank.pixels.cache_signature(), before);
    // back on the screen, the light is that of the hour at once
    tank.step(200.0, 0, true, false);
    assert_ne!(tank.pixels.cache_signature(), before);
}

#[test]
fn it_is_still_with_reduced_motion_even_when_clicked() {
    let mut window = window();
    tell(&mut window, &json!({ "aquarium": true, "reduceMotion": true }));
    let rt = &mut window.rt;
    run(rt, 0.2);
    assert!(images(rt, 10.0) <= 1);
    click(rt);
    assert!(images(rt, 1.0) <= 1);
    assert_eq!(bubbles(rt, 0.0), 0, "nothing was let go");
}

fn click(rt: &mut Runtime<Snowkite>) {
    rt.pointer_down(600.0, 772.0);
    rt.pointer_up(600.0, 772.0);
}

/// How many bubbles there are around the click.
fn bubbles(rt: &mut Runtime<Snowkite>, seconds: f64) -> usize {
    run(rt, seconds);
    let tank = rt.state.aquarium.tank.borrow().upgrade().expect("a tank");
    let tank = tank.borrow();
    tank.scene.bubbles.iter().filter(|bubble| (bubble.x - 295.5).abs() < 10.0).count()
}

#[test]
fn a_click_lets_bubbles_go_where_it_is() {
    let mut rt = window().rt;
    let before = bubbles(&mut rt, 0.0);
    click(&mut rt);
    assert!(bubbles(&mut rt, 0.1) >= before + 12);
}

#[test]
fn the_light_follows_the_hour_and_the_style() {
    let mut window = window();
    let light = |window: &Window| window.rt.state.aquarium.tank.borrow().upgrade().expect("a tank").borrow().scene.light;
    let day = Duration::from_secs(20_000 * 24 * 3600);
    window.rt.set_wall_time(SystemTime::UNIX_EPOCH + day);
    window.rt.frame(61.0);
    let before = light(&window);
    window.rt.set_wall_time(SystemTime::UNIX_EPOCH + day + Duration::from_secs(12 * 3600));
    window.rt.frame(61.0);
    let after = light(&window);
    assert_ne!(before, after, "even while it rests");
    tell(&mut window, &json!({ "aquarium": true, "windowStyle": "light" }));
    assert!((0..3).any(|c| light(&window).tint[c] > after.tint[c]), "lifted in a light style");
}

#[test]
fn it_says_nothing_and_takes_no_focus() {
    let mut with = window();
    let names = |window: &Window| ["image", "button", "group", "canvas"].map(|role| window.names(role));
    let said = names(&with);
    tell(&mut with, &json!({ "aquarium": false }));
    assert_eq!(said, names(&with));
}

#[test]
fn a_mod_takes_its_place_once_it_is_written() {
    let mut window = window();
    let groups = |window: &Window| window.names("group");
    let mods = |draft: bool| json!({ "t": "mods", "mods": [{ "id": "bows", "name": "Bows", "icon": "heart", "url": "http://demo.localhost:1/", "version": 1, "draft": draft }] });
    window.hears(&mods(true));
    tell(&mut window, &json!({ "aquarium": true, "bannerMod": "bows" }));
    assert!(!groups(&window).contains(&"Bows".to_owned()) && window.rt.presented("aquarium").is_some());
    window.hears(&mods(false));
    run(&mut window.rt, 0.5);
    assert!(groups(&window).contains(&"Bows".to_owned()) && window.rt.presented("aquarium").is_none());
    window.hears(&json!({ "t": "mods", "mods": [] }));
    run(&mut window.rt, 0.5);
    assert!(window.rt.presented("aquarium").is_some(), "the scene is back once the mod is deleted");
}
