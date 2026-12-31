//! What is only looked at: a badge, a count, a key, a meter, what loads, what is saved or copied, a long name.

use rune::{Color, Cx, Easing, El, LiveRegion, LoopSpec, Shadow, TextStyle, col, el, row, text};

use super::autosave::Status;
use super::{Button, digits};
use crate::icons;
use crate::theme::{Theme, sizes};
use snowkite_core::words::t;

/// A state, a colour, something new: the one dot of the app. A state that goes on beats (`beat`).
pub fn dot(ink: Color) -> El {
    el().size(6.0, 6.0).shrink_by(0.0).radius(3.0).fill(ink)
}

/// The dot at the corner of an icon or of a badge, cut out of the `ground` under it.
pub fn corner_dot(ink: Color, ground: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(ink).box_shadow(Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: ground, inset: false })
}

/// A few words set apart, in the colour of what they say (`theme.colors.reply`, `error`...) or in grey.
pub fn badge(words: &str, tone: Option<Color>, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ink, ground) = tone.map_or((c.text_secondary, c.tint_2), |tone| (tone, tone.alpha(0.14)));
    let words = text(words.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink).truncate().shrink();
    row().h(sizes::HEIGHT_TAG).px(6.0).items_center().radius(sizes::RADIUS_SM).fill(ground).shrink().child(words)
}

/// A number in its little box, in amber when it asks for attention.
pub fn count(number: &str, warns: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ink, ground) = if warns { (c.permission, c.permission.alpha(0.16)) } else { (c.text_secondary, c.tint_2) };
    let number = digits(text(number.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::SEMIBOLD)).color(ink));
    row().h(sizes::HEIGHT_TAG).min_w(sizes::HEIGHT_TAG).px(5.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(ground).child(number)
}

/// A key of the keyboard. `on_primary`: inside a main button.
pub fn kbd(key: &str, on_primary: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let (ink, ground, edge) = if on_primary { (c.accent_text, c.shade_1, c.shade_1) } else { (c.text_secondary, c.tint_1, c.tint_3) };
    let key = text(key.to_owned()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(ink);
    let inset = |y, spread, color| Shadow { x: 0.0, y, blur: 0.0, spread, color, inset: true };
    let cap = row().h(sizes::HEIGHT_TAG).min_w(sizes::HEIGHT_TAG).px(4.0).items_center().justify_center().radius(sizes::RADIUS_SM).fill(ground).child(key);
    let cap = cap.box_shadow(inset(0.0, 1.0, edge));
    if on_primary { cap } else { cap.box_shadow(inset(-1.0, 0.0, c.tint_2)) }
}

fn gauge(key: &str, part: f32, ink: Color, theme: &Theme) -> El {
    let part = el().key(format!("{key}-part")).h_full().w_frac(part).radius(3.0).fill(ink);
    el().key(key.to_owned()).w_full().h(6.0).radius(3.0).clip_rounded(3.0).fill(theme.colors.canvas).child(part)
}

/// How much of a limit is used, out of 1, as wide as its parent: blue, then amber, then red
/// (`usage_level`).
pub fn meter(key: &str, name: &str, used: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let used = if used.is_finite() { used.clamp(0.0, 1.0) } else { 0.0 };
    let ink = match snowkite_core::help::format::usage_level(f64::from(used)) {
        "high" => c.error,
        "rising" => c.permission,
        _ => c.working,
    };
    gauge(key, used, ink, theme).role("meter").label(name.to_owned()).range_value(f64::from((used * 100.0).round()), 0.0, 100.0)
}

/// How far something is, out of 1, or that it goes on when nobody knows how far.
pub fn progress(key: &str, name: &str, done: Option<f32>, theme: &Theme) -> El {
    let c = &theme.colors;
    let bar = match done {
        Some(done) => {
            let done = if done.is_finite() { done.clamp(0.0, 1.0) } else { 0.0 };
            gauge(key, done, c.working, theme).range_value(f64::from((done * 100.0).round()), 0.0, 100.0)
        }
        None => {
            let run = el().h_full().w_frac(0.4).radius(3.0).fill(c.working).looping(LoopSpec::slide(1.4, [-1.0, 0.0], [2.5, 0.0]));
            el().key(key.to_owned()).w_full().h(6.0).radius(3.0).clip_rounded(3.0).fill(c.canvas).busy(true).child(run)
        }
    };
    bar.role("progressbar").label(name.to_owned())
}

/// What is alive beats like this, wherever it is; `late` is the part of a second it starts after the others.
pub fn beat(late: f64) -> LoopSpec {
    LoopSpec { delay: late, ..LoopSpec::opacity(1.4, 0.0, 0.35, 1.0) }
}

/// Something under way whose end nobody knows, in a few words.
pub fn waiting(said: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let mark = icons::sized(icons::starting(), sizes::ICON_SM).color(c.text_muted);
    let words = text(said.to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().a11y_hidden();
    row().gap(6.0).items_center().shrink().role("status").label(said.to_owned()).busy(true).child(mark).child(words)
}

/// A line of text that is to come, `width` of its room.
pub fn skeleton_line(width: f32, theme: &Theme) -> El {
    skeleton(width, 9.0, sizes::RADIUS_XS, theme)
}

/// A line of what is to come: a light goes over it.
pub fn skeleton(width: f32, height: f32, radius: f32, theme: &Theme) -> El {
    let c = &theme.colors;
    let light = [(0.0, c.tint_1.alpha(0.0)), (0.5, c.tint_1), (1.0, c.tint_1.alpha(0.0))];
    let light = el().absolute(0.0, 0.0).w_full().h_full().linear_gradient(std::f32::consts::FRAC_PI_2, light).looping(LoopSpec::slide(1.6, [-1.0, 0.0], [1.0, 0.0]));
    el().w_frac(width).h(height).radius(radius).clip_rounded(radius).fill(c.tint_1).child(light)
}

/// Rows of what is to come, each two lines after a square of `tile` points if any. Read out as `name`, and nothing else.
pub fn skeleton_rows(key: &str, name: &str, rows: usize, tile: Option<f32>, theme: &Theme) -> El {
    let line = |at: usize| {
        let (wide, narrow) = (if at.is_multiple_of(2) { 0.58 } else { 0.72 }, if at % 3 == 2 { 0.28 } else { 0.4 });
        let words = col().grow(1.0).min_w(0.0).gap(8.0).child(skeleton_line(wide, theme)).child(skeleton(narrow, 7.0, sizes::RADIUS_XS, theme));
        let tile = tile.map(|side| el().size(side, side).child(skeleton(1.0, side, sizes::RADIUS_MD, theme)));
        row().w_full().px(8.0).py(7.0).gap(10.0).items_center().children(tile).child(words).a11y_hidden()
    };
    col().key(key.to_owned()).w_full().gap(2.0).role("status").label(name.to_owned()).busy(true).children((0..rows).map(line))
}

/// Where an editor that saves by itself stands: an icon, and words only for what is wrong. `ticked`:
/// `Autosave::just_saved`.
pub fn save_note(key: &str, status: &Status, ticked: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let words = &t().common.save;
    let (icon, ink, said) = match status {
        Status::Pending => (icons::starting(), c.text_muted, words.pending),
        Status::Saved => (icons::check(), c.reply, words.saved),
        Status::Blocked(why) => (icons::failed(), c.error, why.as_str()),
    };
    let note = row().key(key.to_owned()).gap(4.0).items_center().shrink().role("status").label(said.to_owned()).live_region(LiveRegion::Polite).help(said.to_owned());
    let note = note.child(icons::sized(icon, sizes::ICON_SM).color(ink));
    let note = match status {
        Status::Blocked(why) => note.child(text(why.clone()).font(sizes::BODY).color(ink).truncate().shrink().a11y_hidden()),
        _ => note,
    };
    let seen = *status != Status::Saved || ticked;
    note.opacity(if seen { 1.0 } else { 0.0 }).opacity_motion(sizes::ease(0.3))
}

/// Whether a copy button says that it is done: a field of the screen that draws it, whose `poll` calls
/// `copied.poll(now)` and draws again when it is true.
pub type Copied = rune_kit::CopyButtonState;

/// Copies `words`, and says so for a moment once the clipboard has them. `kept` is where `copied` lives.
pub fn copy_button<S: 'static>(key: &str, words: &str, copied: &Copied, kept: impl for<'a> Fn(&'a mut S) -> &'a mut Copied + Clone + 'static) -> Button {
    let said = &t().automata.triggers;
    let (words, done) = (words.to_owned(), copied.is_copied());
    let icon = if done { icons::check() } else { icons::copy() };
    Button::new(key, if done { said.copied } else { said.copy }).icon(icon).on_press(move |_: &mut S, tx: &mut rune::Tx| {
        let kept = kept.clone();
        tx.copy_then(words.clone(), move |state: &mut S, copied, tx| {
            if copied.is_ok() {
                kept(state).trigger_tx(1.5, tx);
                tx.announce(t().automata.triggers.copied, LiveRegion::Polite);
            }
        });
    })
}

/// A value to copy whole (an address, a configuration), set apart in the font of code.
pub fn copyable(words: &str, block: bool, button: Button, theme: &Theme) -> El {
    let line = row().w_full().gap(8.0).child(value(words, block, theme).grow(1.0)).child(button.build(theme));
    if block { line.items_start() } else { line.items_center() }
}

/// The same for a line of a list: whole under it, or `beside` it and no wider than its words.
pub fn copyable_line(words: &str, beside: bool, button: Button, theme: &Theme) -> El {
    let value = value(words, !beside, theme);
    let line = row().gap(8.0).items_center();
    let line = if beside { line.shrink().min_w(0.0).child(value.shrink()) } else { line.w_full().child(value.grow(1.0).flex_basis(0.0)) };
    line.child(button.build(theme))
}

fn value(words: &str, block: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let value = text(words.to_owned()).font(sizes::SMALL.mono()).color(c.text);
    let value = if block { value.wrap_anywhere() } else { value.truncate() };
    // of one line, as high as its button
    col().min_w(0.0).min_h(sizes::HEIGHT).justify_center().px(10.0).py(4.0).radius(sizes::RADIUS_MD).border(1.0, c.border).fill(c.canvas).child(value.selectable(true))
}

/// There and back, with a rest at the end, over one run.
pub(super) static THERE_AND_BACK: [[f32; 2]; 16] = [
    [0.0, 0.0],
    [0.05, 0.03],
    [0.1, 0.13],
    [0.15, 0.36],
    [0.2, 0.64],
    [0.25, 0.87],
    [0.3, 0.97],
    [0.35, 1.0],
    [0.65, 1.0],
    [0.7, 0.97],
    [0.75, 0.87],
    [0.8, 0.64],
    [0.85, 0.36],
    [0.9, 0.13],
    [0.95, 0.03],
    [1.0, 0.0],
];

/// How much of a name too long fades at its end, at rest and while it runs.
const FADE: f32 = 24.0;
const FADE_LIT: f32 = 6.0;

/// A name on one line. Too long for its room, it fades at its end, and while `lit` (its row is pointed at) it runs to
/// its end and back once, each time.
pub fn scrolling_name<S>(key: &str, name: &str, font: TextStyle, color: Color, lit: bool, cx: &Cx<S>) -> El {
    let inner = format!("{key}-words");
    let width = |key: &str| cx.layout_size(key).map_or(0.0, |[width, _]| width);
    let (room, whole) = (width(key), width(&inner));
    let over = (whole - room).ceil().max(0.0);
    let runs = lit && !cx.is_reduced_motion();
    let mut words = text(name.to_owned()).key(inner).font(font).color(color).nowrap();
    let mut line = row().key(key.to_owned()).w_full().shrink();
    if over > 0.0 && room > 0.0 {
        // its last letter stops before what fades, at the edge of its room
        let far = over + FADE_LIT;
        if !cx.is_reduced_motion() {
            // a loop that ended starts again only for another one: at rest it has one that goes nowhere
            let run = if lit {
                // as long as it takes to read it, both ways and the rest at the end
                let period = f64::from(far * 0.022).max(0.6) / 0.35;
                LoopSpec { delay: 0.35, ..LoopSpec::slide(period, [0.0, 0.0], [-far / whole, 0.0]).easing(Easing::Piecewise(&THERE_AND_BACK)) }
            } else {
                LoopSpec::slide(0.01, [0.0, 0.0], [0.0, 0.0])
            };
            words = words.looping(run).loop_times(1);
        }
        line = line.clip_fade_x_edges(0.0, if runs { FADE_LIT } else { FADE });
    }
    line.child(words)
}
