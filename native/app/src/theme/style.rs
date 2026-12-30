//! A window style: the six colours a person picks, those they may add, and the styles Snowkite comes with
//! (`shared/custom-style.ts` and the table of `src/design/themes.ts`).

use std::collections::BTreeMap;

use rune::Color;
use rune::theme::srgb_encode;
use serde_json::Value;

/// An opaque colour as the screen has it. The arithmetic is the page's, in 8-bit sRGB: its results are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const BLACK: Rgb = Rgb([0; 3]);
    pub const WHITE: Rgb = Rgb([255; 3]);

    /// `0xRRGGBB`
    pub const fn hex(rgb: u32) -> Self {
        let [_, r, g, b] = rgb.to_be_bytes();
        Self([r, g, b])
    }

    pub const fn packed(self) -> u32 {
        let [r, g, b] = self.0;
        u32::from_be_bytes([0, r, g, b])
    }

    /// `#rrggbb`, whatever its case, and nothing else.
    fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        // from_str_radix would take a sign
        (digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit())).then(|| u32::from_str_radix(digits, 16).ok().map(Self::hex))?
    }

    /// The three channels of a colour of the theme, however see-through.
    pub fn of(color: Color) -> Self {
        Self([color.r, color.g, color.b].map(|channel| (srgb_encode(channel) * 255.0).round() as u8))
    }

    /// `share` of the way to another one.
    pub fn mix(self, to: Self, share: f64) -> Self {
        Self(std::array::from_fn(|at| {
            let (from, to) = (f64::from(self.0[at]), f64::from(to.0[at]));
            // a cast stops at 0 and 255
            (from + (to - from) * share).round() as u8
        }))
    }

    /// Laid over `ground`, which shows through as much as it is transparent.
    pub fn over(self, opacity: f64, ground: Self) -> Self {
        ground.mix(self, opacity)
    }

    /// WCAG relative luminance, 0 (black) to 1 (white).
    pub fn luminance(self) -> f64 {
        let [r, g, b] = self.0.map(|part| {
            let channel = f64::from(part) / 255.0;
            if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
        });
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// WCAG contrast, 1 to 21.
    pub fn contrast(self, other: Self) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
}

/// The colours a style may set on top of the six; the others are worked out from them.
pub const MORE_KEYS: [&str; 17] =
    ["floor", "nav", "work", "head", "field", "canvas", "node", "secondary", "accentText", "focus", "permission", "reply", "working", "error", "idle", "peer", "compact"];

#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub bg: Rgb,
    pub surface: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub accent: Rgb,
    /// by the names of `MORE_KEYS`
    pub more: BTreeMap<&'static str, Rgb>,
}

impl Style {
    /// A style as the settings hold it. None when one of the six is not a colour; an added one that is not is left out.
    pub fn parse(raw: &Value) -> Option<Self> {
        let color = |raw: &Value, key: &str| Rgb::parse(raw.get(key)?.as_str()?);
        let six = |key| color(raw, key);
        Some(Self {
            bg: six("bg")?,
            surface: six("surface")?,
            border: six("border")?,
            text: six("text")?,
            muted: six("muted")?,
            accent: six("accent")?,
            more: raw.get("more").map(|more| MORE_KEYS.into_iter().filter_map(|key| Some((key, color(more, key)?))).collect()).unwrap_or_default(),
        })
    }

    pub fn is_light(&self) -> bool {
        self.surface.luminance() > self.text.luminance()
    }
}

/// Its name in the settings, the six colours in the order of `Style`, and those it adds.
type BuiltIn = (&'static str, [u32; 6], &'static [(&'static str, u32)]);

#[rustfmt::skip]
const BUILT_INS: &[BuiltIn] = &[
    ("classic", [0x07080b, 0x13151a, 0x1f222a, 0xeceef2, 0x8d93a0, 0xe8e9ee], &[]),
    ("light", [0xeeeef0, 0xffffff, 0xe4e4e7, 0x18181b, 0x6e6e77, 0x18181b], &[("node", 0xf7f7f8), ("canvas", 0xf9f9fa), ("nav", 0xf7f7f8)]),
    ("githublight", [0xeff2f5, 0xffffff, 0xd1d9e0, 0x1f2328, 0x59636e, 0x0969da], &[("nav", 0xf6f8fa), ("canvas", 0xf6f8fa), ("node", 0xf6f8fa), ("permission", 0x865900), ("reply", 0x177131), ("working", 0x085fc4), ("error", 0xba202a), ("idle", 0x59636e), ("peer", 0xa93279), ("compact", 0x743ddc)]),
    ("latte", [0xdce0e8, 0xeff1f5, 0xccd0da, 0x3b3e56, 0x6c6f85, 0x8839ef], &[("nav", 0xe6e9ef), ("secondary", 0x4b4e66), ("permission", 0x7e5010), ("reply", 0x29661b), ("working", 0x094cd1), ("error", 0xae0c2f), ("idle", 0x7c7f93), ("peer", 0xa0197c), ("compact", 0x6f13e6)]),
    ("dawn", [0xf2e9e1, 0xfffaf3, 0xdfdad9, 0x3f3b58, 0x797593, 0x907aa9], &[("nav", 0xfaf4ed), ("permission", 0x89550e), ("reply", 0x3c686f), ("working", 0x286881), ("error", 0xab3451), ("idle", 0x797593), ("peer", 0x93447b), ("compact", 0x6e5888), ("secondary", 0x524e6d)]),
    ("gruvboxlight", [0xebdbb2, 0xf9f5d7, 0xd5c4a1, 0x3c3836, 0x7c6f64, 0xb57614], &[("nav", 0xfbf1c7), ("secondary", 0x504945), ("permission", 0x9b3303), ("reply", 0x5e5a0b), ("working", 0x075f70), ("error", 0x9d0006), ("idle", 0x7c6f64), ("peer", 0x883c6b), ("compact", 0x346045)]),
    ("terminal", [0x0b0c0e, 0x18191c, 0x2a2c31, 0xe6e6e6, 0x9a9ca3, 0xe58f78], &[]),
    ("catppuccin", [0x11111b, 0x1e1e2e, 0x313244, 0xcdd6f4, 0x9399b2, 0xcba6f7], &[("nav", 0x181825), ("secondary", 0xbac2de), ("permission", 0xf9e2af), ("reply", 0xa6e3a1), ("working", 0x89b4fa), ("error", 0xf38ba8), ("idle", 0x9399b2), ("peer", 0xf5c2e7), ("compact", 0xb4befe)]),
    ("dracula", [0x191a21, 0x282a36, 0x3c3f52, 0xf8f8f2, 0x8f9bc8, 0xbd93f9], &[("nav", 0x21222c), ("permission", 0xf1fa8c), ("reply", 0x50fa7b), ("working", 0x8be9fd), ("error", 0xff6e6e), ("idle", 0xa4acc4), ("peer", 0xff79c6), ("compact", 0xbd93f9)]),
    ("tokyonight", [0x101014, 0x1a1b26, 0x292e42, 0xc0caf5, 0x7f87b2, 0x7aa2f7], &[("nav", 0x16161e), ("secondary", 0xa9b1d6), ("permission", 0xe0af68), ("reply", 0x9ece6a), ("working", 0x7dcfff), ("error", 0xf7768e), ("idle", 0x9aa5ce), ("peer", 0xbb9af7), ("compact", 0x7aa2f7)]),
    ("nord", [0x20242c, 0x2e3440, 0x3e4555, 0xeceff4, 0x9aa5b8, 0x88c0d0], &[("nav", 0x272c36), ("secondary", 0xd8dee9), ("permission", 0xebcb8b), ("reply", 0xa3be8c), ("working", 0x81a1c1), ("error", 0xd57780), ("idle", 0xa2acbf), ("peer", 0xb48ead), ("compact", 0x8fbcbb)]),
    ("gruvbox", [0x151718, 0x282828, 0x3c3836, 0xebdbb2, 0xa89984, 0xfabd2f], &[("nav", 0x1d2021), ("secondary", 0xd5c4a1), ("permission", 0xfe8019), ("reply", 0xb8bb26), ("working", 0x83a598), ("error", 0xfb4934), ("idle", 0xa89984), ("peer", 0xd3869b), ("compact", 0x8ec07c)]),
    ("rosepine", [0x12101b, 0x1f1d2e, 0x2f2b45, 0xe0def4, 0x908caa, 0xc4a7e7], &[("nav", 0x191724), ("secondary", 0xc3c0da), ("permission", 0xf6c177), ("reply", 0x9ccfd8), ("working", 0x7fb4ca), ("error", 0xeb6f92), ("idle", 0x908caa), ("peer", 0xebbcba), ("compact", 0xc4a7e7)]),
    ("nightowl", [0x010d18, 0x011627, 0x1d3b53, 0xd6deeb, 0x8aa2bb, 0x82aaff], &[("nav", 0x01111f), ("permission", 0xecc48d), ("reply", 0xaddb67), ("working", 0x7fdbca), ("error", 0xef5350), ("idle", 0xa2b2c4), ("peer", 0xc792ea), ("compact", 0x82aaff)]),
    ("onedark", [0x1b1d23, 0x282c34, 0x3a3f4b, 0xd7dae0, 0x8d93a0, 0x61afef], &[("nav", 0x21252b), ("secondary", 0xabb2bf), ("permission", 0xe5c07b), ("reply", 0x98c379), ("working", 0x56b6c2), ("error", 0xe06c75), ("idle", 0x9aa1ad), ("peer", 0xc678dd), ("compact", 0x61afef)]),
    ("github", [0x010409, 0x0d1117, 0x2a313c, 0xf0f6fc, 0x9198a1, 0x4493f8], &[("nav", 0x060a10), ("node", 0x151b23), ("field", 0x151b23), ("permission", 0xd29922), ("reply", 0x3fb950), ("working", 0x58a6ff), ("error", 0xf85149), ("idle", 0x9198a1), ("peer", 0xdb61a2), ("compact", 0xab7df8)]),
    ("monokai", [0x1a1b17, 0x272822, 0x3b3c33, 0xf8f8f2, 0xa8a28a, 0xa6e22e], &[("nav", 0x21221d), ("permission", 0xe6db74), ("reply", 0xa6e22e), ("working", 0x66d9ef), ("error", 0xf92672), ("idle", 0xa8a28a), ("peer", 0xae81ff), ("compact", 0xfd971f)]),
    ("hacker", [0x030504, 0x0a110d, 0x173022, 0xd6f5df, 0x7aa88c, 0x5ff08f], &[("nav", 0x060b08), ("permission", 0xe8d26a), ("reply", 0x5ff08f), ("working", 0x6fd6e8), ("error", 0xff6b6b), ("idle", 0x86a493), ("peer", 0xe59ad6), ("compact", 0xa6f0c0)]),
];

/// The names of the styles Snowkite comes with, in the order they are offered.
pub fn built_ins() -> impl Iterator<Item = &'static str> {
    BUILT_INS.iter().map(|(name, ..)| *name)
}

pub fn built_in(name: &str) -> Option<Style> {
    let (_, six, more) = BUILT_INS.iter().find(|(each, ..)| *each == name)?;
    let [bg, surface, border, text, muted, accent] = six.map(Rgb::hex);
    Some(Style { bg, surface, border, text, muted, accent, more: more.iter().map(|(key, color)| (*key, Rgb::hex(*color))).collect() })
}
