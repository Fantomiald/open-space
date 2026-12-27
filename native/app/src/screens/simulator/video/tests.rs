use rune::tooling::headless::{HeadlessStepper, HeadlessStepperConfig};
use rune::{App, AppSpec, NativeSurface, SurfaceFit, el};
use snowkite_core::net::video::{NotAVideo, Player};
use snowkite_core::state::workspace::picture::Frame;

use super::mac::Screen;

/// A device of 128 × 256 whose screen has four quarters, a red and a green over a blue and a grey, then the same once turned,
/// 256 × 128: for each, how to decode it, a whole frame and two told from the one before. Made with ffmpeg.
const RECORDED: &[u8] = include_bytes!("four_quarters_h264.bin");

/// The envelopes of the recording, their tag first.
fn recorded() -> Vec<&'static [u8]> {
    let (mut left, mut found) = (RECORDED, vec![]);
    while let Some((length, rest)) = left.split_first_chunk() {
        let one;
        (one, left) = rest.split_at(u32::from_be_bytes(*length) as usize);
        found.push(one);
    }
    found
}

fn hand(screen: &mut Screen, envelope: &[u8]) -> Result<bool, NotAVideo> {
    match envelope[0] {
        1 => screen.describe(&envelope[1..]).map(|()| false),
        _ => screen.frame(&envelope[1..]),
    }
}

const QUARTERS: [[u8; 3]; 4] = [[200, 60, 40], [40, 160, 80], [50, 110, 220], [128, 128, 128]];

/// What a window filled with the surface shows, in the middle of each of its quarters.
fn quarters(window: &mut HeadlessStepper<NativeSurface>) -> [[u8; 3]; 4] {
    let (shown, _) = window.step_and_read_rgba().unwrap();
    let at = |x: u32, y: u32| {
        let pixel = ((shown.height * y / 4 * shown.width + shown.width * x / 4) * 4) as usize;
        [shown.bytes[pixel], shown.bytes[pixel + 1], shown.bytes[pixel + 2]]
    };
    [at(1, 1), at(3, 1), at(1, 3), at(3, 3)]
}

#[track_caller]
fn close(shown: [[u8; 3]; 4], wanted: [[u8; 3]; 4]) {
    assert!(shown.iter().flatten().zip(wanted.iter().flatten()).all(|(shown, wanted)| shown.abs_diff(*wanted) <= 6), "{shown:?}, not {wanted:?}");
}

fn window(surface: &NativeSurface) -> HeadlessStepper<NativeSurface> {
    let shown = surface.clone();
    let spec = AppSpec::new("video", (100.0, 100.0), NativeSurface::new, |surface: &NativeSurface, _| el().w_full().h_full().native_surface(surface, SurfaceFit::Stretch));
    App::new(spec).init(move || shown).headless_stepper(HeadlessStepperConfig::default()).unwrap()
}

#[test]
fn the_recorded_screen_plays_with_its_colours_and_its_size_and_turns_with_the_device() {
    let surface = NativeSurface::new();
    let mut screen = Screen::new(surface.clone());
    let size = || surface.latest_transfer_and_display_size().map(|(_, size)| size);
    let recorded = recorded();
    let mut window = window(&surface);
    let shown: Vec<bool> = recorded.iter().map(|one| hand(&mut screen, one).unwrap()).take(4).collect();
    assert_eq!((shown, size()), (vec![false, true, true, true], Some([128, 256])));
    close(quarters(&mut window), QUARTERS);
    for one in &recorded[4..] {
        hand(&mut screen, one).unwrap();
    }
    assert_eq!(size(), Some([256, 128]));
    close(quarters(&mut window), QUARTERS);
}

#[test]
fn what_is_no_h264_is_said_without_a_panic() {
    let mut screen = Screen::new(NativeSurface::new());
    assert_eq!(screen.frame(&[0, 0, 0, 1, 0x65]), Err(NotAVideo), "before it is known how");
    for not in [&b""[..], b"<html>", &[1, 0x64, 0, 0x33], &[1, 0x64, 0, 0x33, 0xff, 0xe0, 0], &[1, 0x64, 0, 0x33, 0xff, 0xe1, 0, 1, 7, 1, 0, 1, 8]] {
        assert_eq!(screen.describe(not), Err(NotAVideo), "{not:?}");
    }
    let recorded = recorded();
    hand(&mut screen, recorded[0]).unwrap();
    for not in [&b""[..], b"no frame", &[0, 0, 0, 200, 0x65, 1, 2]] {
        assert_ne!(screen.frame(not), Ok(true), "{not:?}");
    }
    // the next whole frame shows
    hand(&mut screen, recorded[0]).unwrap();
    assert_eq!(hand(&mut screen, recorded[1]), Ok(true));
}

#[test]
fn a_seed_shows_before_the_video() {
    let surface = NativeSurface::new();
    let mut screen = Screen::new(surface.clone());
    let rgba = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]].concat();
    screen.seed(Frame { width: 2, height: 2, rgba });
    assert_eq!(surface.latest_transfer_and_display_size().map(|(_, size)| size), Some([2, 2]));
    hand(&mut screen, recorded()[0]).unwrap();
    hand(&mut screen, recorded()[1]).unwrap();
    close(quarters(&mut window(&surface)), QUARTERS);
}
