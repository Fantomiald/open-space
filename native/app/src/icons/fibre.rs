//! The fibre: a light that runs round the edge of what works, or along its bottom.

use rune::{BlendMode, Color, Easing, El, LoopSpec, el};

fn over() -> El {
    el().absolute(0.0, 0.0).w_full().h_full()
}

/// The light round the edge of its parent, whose corners have `radius`: a ring `width` points thick. `stops` are its
/// colours along a turn (from 0 to 1), which takes `pace` seconds. It rests when the user reduces motion.
pub fn fibre(stops: &[(f32, Color)], width: f32, radius: f32, pace: f64) -> El {
    let ring = over().radius(radius).border(width, Color::WHITE);
    let light = over().conic_gradient([0.5, 0.5], 0.0, stops).looping(LoopSpec::conic_angle(pace)).blend_mode(BlendMode::SrcIn);
    // the opacity makes a layer of the two, so that the light keeps to the ring: neither a clip nor a mask does it
    over().opacity(0.99).child(ring).child(light).inert().a11y_hidden()
}

/// The fibre's straight form: a short line of light under the bottom edge of its parent. `None` when the user reduces
/// motion (`Cx::is_reduced_motion`): at rest it is out of sight.
pub fn fibre_line(color: Color, reduced: bool) -> Option<El> {
    if reduced {
        return None;
    }
    let beam = [(0.0, color.alpha(0.0)), (0.5, color), (1.0, color.alpha(0.0))];
    // a slide counts in widths of what slides
    let run = LoopSpec::slide(2.6, [-0.234 / 0.22, 0.0], [1.014 / 0.22, 0.0]).easing(Easing::cubic(0.45, 0.0, 0.55, 1.0));
    let beam = el().absolute(0.0, 0.0).w_frac(0.22).h(1.0).linear_gradient(std::f32::consts::FRAC_PI_2, beam).looping(run);
    Some(el().absolute_frac(0.0, 1.0).w_full().h(1.0).clip_x().opacity(0.85).child(beam).inert().a11y_hidden())
}
