use std::f64::consts::TAU;
use std::sync::LazyLock;

use rune::{Area, FillRule, Path, Shape, ShapeGradient};

use super::look;

pub const LIGHT_AT: f64 = 2.1;
pub const LOGO_DONE: f64 = 2.6;

const SAILS: [&str; 2] = [
    "M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982Z",
    "M18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z",
];
const GRID: f64 = 64.0;
const MARK_HEIGHT: f64 = 52.0;
const STEP: f64 = 1.573;
const SAMPLE: f64 = 0.37;

static MARK: LazyLock<Area> = LazyLock::new(|| Area::new(&Path::from_svg(&SAILS.concat()), FillRule::NonZero));
static DOTS: LazyLock<Vec<LogoDot>> = LazyLock::new(|| logo_dots(|x, y| MARK.contains([x as f32, y as f32])));

#[derive(Clone, Copy, Debug)]
pub struct LogoDot {
    pub x: f64,
    pub y: f64,
    pub cover: f64,
    pub late: f64,
    pub far: f64,
    pub turn: f64,
}

#[derive(Clone, Copy)]
pub struct LogoPlace {
    pub x: f64,
    pub y: f64,
    pub height: f64,
}

fn smooth(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    value * value * (3.0 - 2.0 * value)
}

fn between(from: f64, to: f64, at: f64) -> f64 {
    from + (to - from) * at
}

fn noise(seed: usize) -> f64 {
    let mixed = (seed as f64 * 127.1 + 11.7).sin() * 43_758.545_3;
    mixed - mixed.floor()
}

pub fn logo_dots(covers: impl Fn(f64, f64) -> bool) -> Vec<LogoDot> {
    let side = (GRID / STEP - 0.5).ceil() as u32;
    let mut dots: Vec<LogoDot> = vec![];
    for (row, column) in (0..side).flat_map(|row| (0..side).map(move |column| (row, column))) {
        let (x, y) = ((f64::from(column) + 0.5) * STEP, (f64::from(row) + 0.5) * STEP);
        let samples = (-2..=2).flat_map(|across| (-2..=2).map(move |down| (f64::from(across) * SAMPLE, f64::from(down) * SAMPLE)));
        let inside = samples.filter(|(across, down)| covers(x + across, y + down)).count();
        let index = dots.len();
        if inside > 0 {
            dots.push(LogoDot { x, y, cover: inside as f64 / 25.0, late: noise(index), far: noise(index + 900), turn: noise(index + 1900) * TAU });
        }
    }
    dots
}

fn dot(shape: Shape, [x, y]: [f64; 2], radius: f64, light: f64, farness: f64) -> Shape {
    if light <= 0.01 || radius <= 0.05 {
        return shape;
    }
    let [x, y, radius] = [x, y, radius].map(|value| value as f32);
    let color = look::DOT[0].mix(look::DOT[1], farness as f32).alpha(light.min(1.0) as f32);
    shape.rounded_rect([x - radius, y - radius, 2.0 * radius, 2.0 * radius], radius, color)
}

pub fn draw(seconds: f64, width: f64, place: LogoPlace) -> Shape {
    let scale = place.height / MARK_HEIGHT;
    let (left, top) = (place.x - GRID / 2.0 * scale, place.y - GRID / 2.0 * scale);
    let mut shape = Shape::new();
    let rise = smooth((seconds - LIGHT_AT) / (LOGO_DONE - LIGHT_AT));
    let edge = between(65.4, -19.7, rise);
    for each in DOTS.iter() {
        let kept = 1.0 - smooth((each.y - edge - 5.0) / 13.6);
        let landed = smooth((seconds - 0.1 - each.late * 0.5) / 1.3);
        let away = (1.0 - landed) * (0.25 + 0.75 * each.far) * width * 0.55;
        let angle = each.turn + (1.0 - landed) * 1.4;
        let wave = 0.5 + 0.5 * (each.y * 0.178 + each.x * 0.113 - seconds * 2.6 + each.late * 1.6).sin();
        let glow = each.cover.powf(1.3) * (0.34 + 0.66 * wave * between(0.6, 1.0, each.far));
        let radius = between(0.8 + each.late * 0.8, (0.148 + 0.605 * glow) * scale, landed) * kept;
        let light = ((seconds - each.late * 0.3) * 2.0).clamp(0.0, 1.0) * between(0.5, between(0.25, 1.0, glow), landed) * kept;
        let at = [left + each.x * scale + angle.cos() * away, top + each.y * scale + angle.sin() * away * 0.6];
        shape = dot(shape, at, radius, light, 1.0 - smooth((landed - 0.8) / 0.2));
    }
    if rise == 0.0 {
        return shape;
    }
    let mark = MARK.transformed([scale as f32, 0.0, 0.0, scale as f32, left as f32, top as f32]);
    let color = look::MARK.color();
    if rise >= 1.0 {
        return shape.fill_area(&mark, color);
    }
    let [from, to] = [edge, edge + 21.0].map(|y| [0.0, (top + y * scale) as f32]);
    shape.fill_area_gradient(&mark, ShapeGradient::linear(from, to, [(0.0, color.alpha(0.0)), (0.5, color.alpha(0.45)), (1.0, color)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_dots_that_touch_the_shape_are_kept() {
        let dots = logo_dots(|x, y| x > 14.0 && x < 24.0 && y > 20.0 && y < 58.0);
        assert!(!dots.is_empty());
        assert!(dots.iter().all(|dot| dot.x > 13.0 && dot.x < 25.0 && dot.y > 19.0 && dot.y < 59.0));
        assert!(dots.iter().any(|dot| dot.cover == 1.0) && dots.iter().any(|dot| dot.cover < 0.5));
    }

    #[test]
    fn each_dot_comes_from_a_place_of_its_own() {
        let dots = logo_dots(|_, _| true);
        assert!(dots.iter().all(|dot| (0.0..1.0).contains(&dot.late) && (0.0..1.0).contains(&dot.far)));
        assert!(dots.windows(2).all(|pair| pair[0].turn != pair[1].turn));
    }

    #[test]
    fn the_mark_has_dots_and_ends_as_one_shape() {
        let place = LogoPlace { x: 600.0, y: 350.0, height: 168.0 };
        assert!(DOTS.len() > 300, "{}", DOTS.len());
        let whole = Shape::new().fill_area(&MARK.transformed([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), look::MARK.color());
        assert_eq!(draw(LOGO_DONE, 1200.0, place).ops.len(), whole.ops.len());
    }
}
