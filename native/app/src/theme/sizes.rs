//! The sizes, the text styles, the fonts and the motion, the same in every style (`src/design/tokens.css` and
//! `docs/DESIGN.md`). In points: a rem of the page is 16.

use rune::tok::{Family, TextStyle};
use rune::{Anim, Curve, Easing};

macro_rules! lengths {
    ($($(#[$note:meta])* $name:ident: $($token:literal)+ = $value:literal),* $(,)?) => {
        $($(#[$note])* pub const $name: f32 = $value;)*
        /// Each by the names the page gives it.
        #[cfg(test)]
        pub(super) const LENGTHS: &[(&str, f32)] = &[$($(($token, $value)),+),*];
    };
}

lengths! {
    TEXT_2XS: "--text-2xs" = 11.0,
    TEXT_XS: "--text-xs" = 12.0,
    TEXT_SM: "--text-sm" = 13.0,
    TEXT_MD: "--text-md" = 14.0,
    TEXT_LG: "--text-lg" = 16.0,
    TEXT_XL: "--text-xl" = 20.0,
    REGULAR: "--weight-regular" = 400.0,
    MEDIUM: "--weight-medium" = 500.0,
    SEMIBOLD: "--weight-semibold" "--weight-bold" = 600.0,
    /// the height of a line, in sizes of its text
    LEADING: "--leading" = 1.5,

    SPACE_1: "--space-1" = 4.0,
    SPACE_2: "--space-2" = 8.0,
    SPACE_3: "--space-3" = 12.0,
    SPACE_4: "--space-4" = 16.0,
    SPACE_5: "--space-5" = 24.0,
    SPACE_6: "--space-6" = 40.0,
    /// the one gap between cards, and around them
    GAP: "--float-gap" = 8.0,
    GUTTER: "--gutter" = 12.0,

    RADIUS_XS: "--radius-xs" = 4.0,
    /// an item of a menu, a small button, a key
    RADIUS_SM: "--radius-sm" = 6.0,
    /// a button, a field, a tile
    RADIUS_MD: "--radius-md" = 8.0,
    /// a card, a menu, a dialog
    RADIUS_LG: "--radius-lg" "--float-radius" = 12.0,
    RADIUS_XL: "--radius-xl" = 16.0,
    BORDER: "--border-width" = 1.0,

    CONTROL: "--control-height" = 28.0,
    PILL: "--pill-height" = 40.0,
    PILL_INSET: "--pill-inset" = 6.0,
    BADGE: "--badge-height" = 24.0,
    COUNT: "--count-height" = 20.0,

    PAGE_WIDTH: "--page-width" = 1152.0,
    CONTENT_MAX: "--content-max" = 1120.0,
    MEDIA_WIDTH: "--media-width" = 384.0,
    DETAIL_WIDTH: "--detail-width" = 496.0,
    LIST_WIDTH: "--list-width" = 288.0,
    PREFS_WIDTH: "--prefs-width" = 1024.0,
    PREFS_HEIGHT: "--prefs-height" = 736.0,
    PREFS_SIDE: "--prefs-side" = 240.0,
    PALETTE_WIDTH: "--palette-width" = 672.0,

    /// in seconds
    DURATION: "--duration" = 0.14,
}

/// The heights of `docs/DESIGN.md`: a small control, the usual one, the row of a menu, the button of the rail, a tag.
pub const HEIGHT_SMALL: f32 = 24.0;
pub const HEIGHT: f32 = 28.0;
pub const HEIGHT_ROW: f32 = 32.0;
pub const HEIGHT_LARGE: f32 = 36.0;
pub const HEIGHT_TAG: f32 = 18.0;

/// The four sizes of an icon: a chevron, one beside words, one alone, one of a state.
pub const ICON_XS: f32 = 12.0;
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 16.0;
pub const ICON_LG: f32 = 20.0;

const fn words(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * LEADING)
}

pub const CAPTION: TextStyle = words(TEXT_2XS, REGULAR);
pub const SMALL: TextStyle = words(TEXT_XS, REGULAR);
pub const LABEL: TextStyle = words(TEXT_XS, MEDIUM);
pub const BODY: TextStyle = words(TEXT_SM, REGULAR);
pub const STRONG: TextStyle = words(TEXT_SM, SEMIBOLD);
pub const READING: TextStyle = words(TEXT_MD, REGULAR);
pub const HEADING: TextStyle = words(TEXT_LG, SEMIBOLD);
pub const TITLE: TextStyle = words(TEXT_XL, SEMIBOLD);
pub const CODE: TextStyle = words(TEXT_SM, REGULAR).mono();
/// a note's title on the board, as written with a marker
pub const MARKER: TextStyle = words(TEXT_LG, REGULAR).family(Family::Named("Kalam"));

/// The fonts Snowkite comes with, whole and under the OFL: `assets/fonts` has the licences.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../../assets/fonts/Geist.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono.ttf"),
    include_bytes!("../../assets/fonts/Inter.ttf"),
    include_bytes!("../../assets/fonts/PlusJakartaSans.ttf"),
    include_bytes!("../../assets/fonts/Kalam-Regular.ttf"),
];

/// What the interface and code are written in.
pub const FAMILIES: (&str, &str) = ("Geist", "JetBrains Mono");

pub const EASING: Easing = Easing::cubic(0.2, 0.7, 0.3, 1.0);

/// The page's one curve, over `seconds`: `DURATION`, unless what moves is large.
pub fn ease(seconds: f32) -> Anim {
    Curve::tween(seconds, EASING).into()
}
