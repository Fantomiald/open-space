//! The colours and the creatures of the aquarium: `src/design/aquarium-palette.ts`. The angel fish and the yellow one of
//! the page are not here: a strip this low has no room for them, and the page shows none.

/// As a pixel is kept: its bytes are red, green, blue and opaque. 0 is no pixel.
pub const fn ink(rgb: u32) -> u32 {
    let [_, r, g, b] = rgb.to_be_bytes();
    u32::from_le_bytes([r, g, b, 255])
}

const fn inks<const N: usize>(mut colors: [u32; N]) -> [u32; N] {
    let mut at = 0;
    while at < N {
        colors[at] = ink(colors[at]);
        at += 1;
    }
    colors
}

pub const WATER: [u32; 14] = inks([0x08080a, 0x090c13, 0x0a111d, 0x0c1727, 0x0e1d31, 0x11243c, 0x142c48, 0x173454, 0x1b3d60, 0x20476c, 0x275379, 0x2f6087, 0x3a6f96, 0x4a82a8]);
/// what shows of the strip before its first image, as the page's stylesheet has it
pub const BEHIND: u32 = 0x142c48;
pub const SAND: [u32; 7] = inks([0x241c16, 0x3d3127, 0x5a4936, 0x7a6449, 0x9d8260, 0xbea27a, 0xd8c196]);
pub const SLATE: [u32; 6] = inks([0x10141c, 0x1e2532, 0x2f3a4c, 0x455468, 0x617488, 0x8698ad]);
pub const STONE: [u32; 6] = inks([0x17120f, 0x2e241d, 0x4a3b30, 0x6a5645, 0x8d755d, 0xb09679]);
pub const PEBBLE: [u32; 6] = inks([0x1a0e0e, 0x3c2220, 0x5e3530, 0x83504a, 0xa8726a, 0xc99a90]);
pub const GREEN: [u32; 8] = inks([0x0a1f17, 0x113324, 0x194a2f, 0x22633a, 0x2f7d42, 0x46984a, 0x6db457, 0xa2d36a]);
pub const DEEP_GREEN: [u32; 4] = inks([0x0b2124, 0x0f3030, 0x14403a, 0x1b5043]);
pub const RED_PLANT: [u32; 5] = inks([0x3a1018, 0x6e1f28, 0xa8343a, 0xd6584a, 0xf08c6a]);
pub const CORAL_RED: [u32; 5] = inks([0x2e0a12, 0x6e1824, 0xa82a34, 0xdc4a44, 0xf5806a]);
pub const CORAL_SUN: [u32; 5] = inks([0x2e180a, 0x7a3a12, 0xc0621e, 0xec9038, 0xffc56a]);
pub const BRAIN: [u32; 5] = inks([0x1a1a0e, 0x45431f, 0x6d6a32, 0x958f45, 0xbcb466]);
pub const SPONGE_PURPLE: [u32; 5] = inks([0x1e0c2a, 0x4a2066, 0x7a3a9a, 0xa85ec4, 0xd89cee]);
pub const ANEMONE_PINK: [u32; 5] = inks([0x4a1430, 0x8a2a5a, 0xc84a86, 0xec7ab0, 0xffc4de]);
pub const ANEMONE_ORANGE: [u32; 5] = inks([0x4a1a0a, 0x9a3a14, 0xd8662a, 0xf4964a, 0xffd09a]);
pub const PLANKTON: [u32; 3] = inks([0x1d7f8a, 0x3cc8c0, 0xa6fff0]);

/// A drawing in letters, a colour each. A letter without one is empty.
pub struct Sprite {
    pub rows: &'static [&'static str],
    pub colors: &'static [(char, u32)],
}

const CRAB_COLORS: &[(char, u32)] = &[('L', 0xf29062), ('R', 0xd24c36), ('D', 0x7e231d), ('E', 0x140a0a)];
/// Its two steps, then its claws up.
pub const CRAB: [Sprite; 3] = [
    Sprite { rows: &[".LR.......RL.", ".RD.E...E.DR.", "..DDLLLRRDD..", "..DLRRRRRRD..", "..DDDDDDDDD..", ".D.D.....D.D."], colors: CRAB_COLORS },
    Sprite { rows: &[".LR.......RL.", ".RD.E...E.DR.", "..DDLLLRRDD..", "..DLRRRRRRD..", "..DDDDDDDDD..", "..D.D...D.D.."], colors: CRAB_COLORS },
    Sprite { rows: &["L.R.......R.L", ".RD.E...E.DR.", "..DDLLLRRDD..", "..DLRRRRRRD..", "..DDDDDDDDD..", ".D.D.....D.D."], colors: CRAB_COLORS },
];

const SNAIL_COLORS: &[(char, u32)] = &[('s', 0x3e2210), ('S', 0x8a4f22), ('L', 0xc98a3e), ('H', 0xf2c472), ('b', 0x9a8c70), ('B', 0xd2c8a8), ('d', 0x4e4636), ('e', 0x1a1612)];
pub const SNAIL: [Sprite; 2] = [
    Sprite { rows: &["..sss......", ".sLHLs.....", "sLSssLs.e..", "sSsLsSs.B..", "sSLLSs.BBb.", "dbbbbbbbbBd"], colors: SNAIL_COLORS },
    Sprite { rows: &["..sss......", ".sLHLs.....", "sLSssLs..e.", "sSsLsSs..B.", "sSLLSs..BBb", "dbbbbbbbbbB"], colors: SNAIL_COLORS },
];

/// From the smallest to the largest.
pub const BUBBLES: [Sprite; 4] = [
    Sprite { rows: &["a"], colors: &[('a', 0x8cc0e4)] },
    Sprite { rows: &["hm", "md"], colors: &[('h', 0xe2f4ff), ('m', 0x86bce2), ('d', 0x5a92c0)] },
    Sprite { rows: &[".h.", "h.m", ".m."], colors: &[('h', 0xcdeaff), ('m', 0x6aa2cf)] },
    Sprite { rows: &[".hh.", "hw.m", "m..m", ".mm."], colors: &[('h', 0xcdeaff), ('w', 0xf4fbff), ('m', 0x6aa2cf)] },
];

pub const SHELL: Sprite = Sprite { rows: &[".ab.", "abcb", "dddd"], colors: &[('a', 0xf2e2d2), ('b', 0xd8b4a0), ('c', 0xb88a78), ('d', 0x8a6458)] };

pub struct Species {
    pub sprite: Sprite,
    pub outline: u32,
    /// how many columns of its tail beat
    pub wag: usize,
    pub speed: f64,
}

pub const CLOWN: Species = Species {
    sprite: Sprite {
        rows: &["g....bw3bw...", "gg.w2bw3bwe3.", "2g2w2bw2bw221", "11.x1bx1bx11.", "1....bx1bx..."],
        colors: &[('1', 0xb8461a), ('2', 0xec7a2a), ('3', 0xffa64c), ('w', 0xffffff), ('x', 0xcdd6e0), ('b', 0x16100e), ('e', 0x07090c), ('g', 0xffb464)],
    },
    outline: 0x3e1406,
    wag: 1,
    speed: 3.5,
};
pub const NEON: Species = Species {
    sprite: Sprite {
        rows: &["f..ssse.", ".fBBBBCC", "f..RRww."],
        colors: &[('s', 0x8a9cab), ('B', 0x25b4f0), ('C', 0x9af2ff), ('R', 0xe2343e), ('w', 0xe6ecf0), ('f', 0xa8b8c4), ('e', 0x04060a)],
    },
    outline: 0x101c24,
    wag: 1,
    speed: 8.0,
};
pub const TANG: Species = Species {
    sprite: Sprite {
        rows: &["Y.....24432....", "Yy..2bbbbb32e..", ".yy2b2222bb222.", "..ybb22bb222221", ".yy1bb11111111.", "yy..111111111..", "y.....11111...."],
        colors: &[('1', 0x2048a8), ('2', 0x2f66d4), ('3', 0x4c8ef0), ('4', 0xa8d4ff), ('b', 0x0a1024), ('y', 0xe2ac1c), ('Y', 0xffe066), ('e', 0x04060a)],
    },
    outline: 0x0a1440,
    wag: 2,
    speed: 6.5,
};
pub const GOLD: Species = Species {
    sprite: Sprite {
        rows: &["T.....gGg....", "TT....34332..", "ttT.233333e3.", ".tt2222222221", "ttT.12222222.", "TT....11111..", "T............"],
        colors: &[('1', 0xc4501a), ('2', 0xee8226), ('3', 0xffaa48), ('4', 0xffe2a6), ('t', 0xf59a48), ('T', 0xffd08a), ('g', 0xffbc6a), ('G', 0xffe4b0), ('e', 0x120804)],
    },
    outline: 0x4a1a06,
    wag: 2,
    speed: 3.2,
};
pub const BARB: Species = Species {
    sprite: Sprite {
        rows: &["T..2332..", "TT2333e3.", "tt1222221", "t..1111.."],
        colors: &[('1', 0x9c1f26), ('2', 0xd6343a), ('3', 0xf2625a), ('e', 0x120406), ('t', 0xc03038), ('T', 0xff8a70)],
    },
    outline: 0x3a0a0c,
    wag: 1,
    speed: 5.5,
};
