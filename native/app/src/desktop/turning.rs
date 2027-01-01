//! A loading circle that the system turns by itself (Core Animation), over a window of Snowkite: nothing is drawn again
//! here while it goes round.

use rune::Color;

/// Where it is, from the top left corner of its window, and how wide, in points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub at: [f32; 2],
    pub size: f32,
    pub color: Color,
}

#[derive(Default)]
pub struct Turning {
    shown: Option<Circle>,
    #[cfg(target_os = "macos")]
    view: Option<objc2::rc::Retained<objc2_app_kit::NSView>>,
}

impl Turning {
    /// Shows it there, or nothing, in the window at this level. False when that window is not there yet.
    pub fn show(&mut self, circle: Option<Circle>, level: isize) -> bool {
        if self.shown == circle {
            return true;
        }
        let done = self.draw(circle, level);
        if done {
            self.shown = circle;
        }
        done
    }

    #[cfg(not(target_os = "macos"))]
    fn draw(&mut self, _: Option<Circle>, _: isize) -> bool {
        true
    }

    #[cfg(target_os = "macos")]
    fn draw(&mut self, circle: Option<Circle>, level: isize) -> bool {
        use objc2::{MainThreadMarker, MainThreadOnly};
        use objc2_app_kit::{NSApplication, NSView};
        use objc2_foundation::{NSPoint, NSRect, NSSize};

        let Some(main) = MainThreadMarker::new().filter(|_| !super::background::headless() && !cfg!(test)) else { return true };
        if let Some(view) = self.view.take() {
            view.removeFromSuperview();
        }
        let Some(Circle { at: [x, y], size, color }) = circle else { return true };
        let windows = NSApplication::sharedApplication(main).windows();
        let Some((window, content)) = windows.iter().find(|window| window.level() == level).and_then(|window| Some((window.clone(), window.contentView()?))) else { return false };
        let (x, y, side) = (f64::from(x), f64::from(y), f64::from(size));
        let top = if content.isFlipped() { y } else { content.bounds().size.height - y - side };
        let view = NSView::initWithFrame(NSView::alloc(main), NSRect::new(NSPoint::new(x, top), NSSize::new(side, side)));
        view.setLayer(Some(&arc(side, window.backingScaleFactor(), color)));
        view.setWantsLayer(true);
        content.addSubview(&view);
        self.view = Some(view);
        true
    }
}

/// A part of a colour as the system takes it: Rune keeps them linear.
#[cfg(any(target_os = "macos", test))]
fn encoded(part: f64) -> f64 {
    if part <= 0.003_130_8 { part * 12.92 } else { 1.055 * part.powf(1.0 / 2.4) - 0.055 }
}

/// The circle of `assets/icons/loader-circle.svg`, which goes round for ever.
#[cfg(target_os = "macos")]
fn arc(side: f64, scale: f64, color: Color) -> objc2::rc::Retained<objc2_quartz_core::CALayer> {
    use objc2_app_kit::NSColor;
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};
    use objc2_core_graphics::CGMutablePath;
    use objc2_foundation::{NSNumber, NSString};
    use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming, CAShapeLayer, kCALineCapRound};

    /// of the 24 by 24 drawing
    const ROUND: f64 = 9.0;
    const LINE: f64 = 1.875;
    const LONG: f64 = 288.0;

    let part = side / 24.0;
    let path = CGMutablePath::new();
    // SAFETY: a null transform is the identity
    unsafe { CGMutablePath::add_arc(Some(&path), std::ptr::null(), side / 2.0, side / 2.0, ROUND * part, 0.0, -LONG.to_radians(), true) };
    let layer = CAShapeLayer::new();
    layer.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(side, side)));
    layer.setContentsScale(scale);
    layer.setPath(Some(&path));
    layer.setFillColor(None);
    let [r, g, b] = [color.r, color.g, color.b].map(|part| encoded(f64::from(part)));
    layer.setStrokeColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, f64::from(color.a)).CGColor()));
    layer.setLineWidth(LINE * part);
    // SAFETY: a constant of the system
    layer.setLineCap(unsafe { kCALineCapRound });
    let turn = CABasicAnimation::animationWithKeyPath(Some(&NSString::from_str("transform.rotation.z")));
    // SAFETY: an angle is a number
    unsafe { turn.setToValue(Some(&NSNumber::new_f64(-std::f64::consts::TAU))) };
    turn.setDuration(0.9);
    turn.setRepeatCount(f32::INFINITY);
    // it goes on after the window was out of sight
    turn.setRemovedOnCompletion(false);
    let holder = CALayer::new();
    layer.addAnimation_forKey(&turn, Some(&NSString::from_str("turn")));
    holder.addSublayer(&layer);
    // over what the window draws, whose layer comes after
    holder.setZPosition(1.0);
    holder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_goes_to_the_system_as_it_was_written() {
        let blue = Color::srgb(0x008c_c2ff);
        let parts = [blue.r, blue.g, blue.b].map(|part| (encoded(f64::from(part)) * 255.0).round() as u32);
        assert_eq!(parts, [0x8c, 0xc2, 0xff]);
    }
}
