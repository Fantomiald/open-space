//! A QR code (ISO/IEC 18004), for the link that pairs a phone (`src/lib/qr.ts`): byte mode, error correction level M
//! (15 % of the code can be lost), versions 1 to 10, up to 213 bytes.
//!
//! The steps are the standard's: the data bits, Reed-Solomon codewords for each block, interleaved, laid out in zigzag
//! round the function patterns, then the mask with the lowest penalty and its format bits.

use rune::{El, Shape, el};

use crate::theme::{Theme, sizes};

const MAX_VERSION: usize = 10;
/// Error correction codewords in a block, and blocks, at level M, by version.
const EC_PER_BLOCK: [usize; MAX_VERSION + 1] = [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26];
const BLOCKS: [usize; MAX_VERSION + 1] = [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5];
/// The format bits of level M (L is 01, M 00, Q 11, H 10).
const LEVEL_M: u32 = 0b00;

/// The modules of a version that carry data or error correction: all but the function patterns and their bits.
fn raw_modules(version: usize) -> usize {
    let mut modules = (16 * version + 128) * version + 64;
    if version >= 2 {
        let align = version / 7 + 2;
        modules -= (25 * align - 10) * align - 55;
        if version >= 7 {
            modules -= 36;
        }
    }
    modules
}

fn data_codewords(version: usize) -> usize {
    raw_modules(version) / 8 - EC_PER_BLOCK[version] * BLOCKS[version]
}

/// Multiplication in GF(2^8) modulo x^8 + x^4 + x^3 + x^2 + 1.
fn multiply(x: u8, y: u8) -> u8 {
    (0..8).rev().fold(0u8, |z, bit| {
        let doubled = (z << 1) ^ if z & 0x80 == 0 { 0 } else { 0x1d };
        doubled ^ if y >> bit & 1 == 1 { x } else { 0 }
    })
}

/// The generator polynomial of `degree` error correction codewords, its highest coefficient left out.
fn generator(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root = 1;
    for _ in 0..degree {
        for at in 0..degree {
            result[at] = multiply(result[at], root) ^ result.get(at + 1).copied().unwrap_or(0);
        }
        root = multiply(root, 2);
    }
    result
}

fn remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
    let mut result = vec![0u8; divisor.len()];
    for byte in data {
        let factor = byte ^ result.remove(0);
        result.push(0);
        for (left, coefficient) in result.iter_mut().zip(divisor) {
            *left ^= multiply(*coefficient, factor);
        }
    }
    result
}

/// The data in blocks, each with its error correction, then interleaved column by column.
fn with_error_correction(data: &[u8], version: usize) -> Vec<u8> {
    let (blocks, ec) = (BLOCKS[version], EC_PER_BLOCK[version]);
    let raw = raw_modules(version) / 8;
    let short_blocks = blocks - raw % blocks;
    let short = raw / blocks - ec;
    let divisor = generator(ec);
    let mut rest = data;
    let filled: Vec<(&[u8], Vec<u8>)> = (0..blocks)
        .map(|block| {
            let (part, after) = rest.split_at(short + usize::from(block >= short_blocks));
            rest = after;
            (part, remainder(part, &divisor))
        })
        .collect();
    // the long blocks have one more data codeword, which comes after all the others
    let data = (0..=short).flat_map(|at| filled.iter().filter_map(move |(part, _)| part.get(at).copied()));
    let correction = (0..ec).flat_map(|at| filled.iter().map(move |(_, correction)| correction[at]));
    data.chain(correction).collect()
}

/// The codewords of `bytes` at the smallest version that holds them.
fn encode_data(bytes: &[u8]) -> Option<(usize, Vec<u8>)> {
    let version = (1..=MAX_VERSION).find(|version| 4 + count_bits(*version) + bytes.len() * 8 <= data_codewords(*version) * 8)?;
    let capacity = data_codewords(version) * 8;
    let mut bits: Vec<bool> = vec![];
    let mut append = |value: usize, length: usize| bits.extend((0..length).rev().map(|at| value >> at & 1 == 1));
    append(0b0100, 4);
    append(bytes.len(), count_bits(version));
    for byte in bytes {
        append(usize::from(*byte), 8);
    }
    bits.resize((bits.len() + 4).min(capacity).next_multiple_of(8), false);
    let mut codewords: Vec<u8> = bits.chunks(8).map(|byte| byte.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit))).collect();
    let padding = [0xec, 0x11].into_iter().cycle().take(capacity / 8 - codewords.len());
    codewords.extend(padding);
    Some((version, codewords))
}

fn count_bits(version: usize) -> usize {
    if version < 10 { 8 } else { 16 }
}

/// Whether a mask flips the module at column `x`, row `y`.
fn masked(mask: u32, x: usize, y: usize) -> bool {
    0 == match mask {
        0 => (x + y) % 2,
        1 => y % 2,
        2 => x % 3,
        3 => (x + y) % 3,
        4 => (x / 3 + y / 2) % 2,
        5 => x * y % 2 + x * y % 3,
        6 => (x * y % 2 + x * y % 3) % 2,
        _ => ((x + y) % 2 + x * y % 3) % 2,
    }
}

struct Grid {
    size: usize,
    dark: Vec<Vec<bool>>,
    reserved: Vec<Vec<bool>>,
}

impl Grid {
    fn new(version: usize) -> Self {
        let size = version * 4 + 17;
        let mut grid = Self { size, dark: vec![vec![false; size]; size], reserved: vec![vec![false; size]; size] };
        for at in 0..size {
            grid.fixed(6, at, at % 2 == 0);
            grid.fixed(at, 6, at % 2 == 0);
        }
        for (x, y) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            grid.square(x, y, 4, |distance| distance != 2 && distance != 4);
        }
        let centres = alignment_centres(version, size);
        let last = centres.len().saturating_sub(1);
        for (i, x) in centres.iter().enumerate() {
            for (j, y) in centres.iter().enumerate() {
                // none over the three finder patterns
                if ![(0, 0), (0, last), (last, 0)].contains(&(i, j)) {
                    grid.square(*x, *y, 2, |distance| distance != 1);
                }
            }
        }
        grid.format(0);
        if version >= 7 {
            let version = version as u32;
            let rest = (0..12).fold(version, |rest, _| (rest << 1) ^ ((rest >> 11) * 0x1f25));
            let bits = version << 12 | rest;
            for at in 0..18 {
                let (a, b, on) = (size - 11 + at % 3, at / 3, bits >> at & 1 == 1);
                grid.fixed(a, b, on);
                grid.fixed(b, a, on);
            }
        }
        grid
    }

    fn fixed(&mut self, x: usize, y: usize, on: bool) {
        self.dark[y][x] = on;
        self.reserved[y][x] = true;
    }

    /// A pattern of squares one in the other round a centre, what falls outside left out.
    fn square(&mut self, x: usize, y: usize, reach: isize, on: impl Fn(isize) -> bool) {
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let place = (x.checked_add_signed(dx), y.checked_add_signed(dy));
                if let (Some(x), Some(y)) = place
                    && x < self.size
                    && y < self.size
                {
                    self.fixed(x, y, on(dx.abs().max(dy.abs())));
                }
            }
        }
    }

    /// The 15 format bits (level and mask, protected by BCH), in both copies, and the dark module.
    fn format(&mut self, mask: u32) {
        let data = LEVEL_M << 3 | mask;
        let rest = (0..10).fold(data, |rest, _| (rest << 1) ^ ((rest >> 9) * 0x537));
        let bits = (data << 10 | rest) ^ 0x5412;
        let bit = |at: usize| bits >> at & 1 == 1;
        for at in 0..=5 {
            self.fixed(8, at, bit(at));
        }
        self.fixed(8, 7, bit(6));
        self.fixed(8, 8, bit(7));
        self.fixed(7, 8, bit(8));
        for at in 9..15 {
            self.fixed(14 - at, 8, bit(at));
        }
        for at in 0..8 {
            self.fixed(self.size - 1 - at, 8, bit(at));
        }
        for at in 8..15 {
            self.fixed(8, self.size - 15 + at, bit(at));
        }
        self.fixed(8, self.size - 8, true);
    }

    /// The codewords, up and down two columns at a time from the right, past column 6.
    fn place(&mut self, codewords: &[u8]) {
        let mut bits = codewords.iter().flat_map(|byte| (0..8).rev().map(move |at| byte >> at & 1 == 1));
        let columns = (1..self.size).rev().step_by(2).map(|right| if right <= 6 { right - 1 } else { right });
        for (turn, right) in columns.enumerate() {
            for step in 0..self.size {
                let y = if turn % 2 == 0 { self.size - 1 - step } else { step };
                for x in [right, right - 1] {
                    if !self.reserved[y][x]
                        && let Some(bit) = bits.next()
                    {
                        self.dark[y][x] = bit;
                    }
                }
            }
        }
    }

    fn apply(&mut self, mask: u32) {
        for y in 0..self.size {
            for x in 0..self.size {
                self.dark[y][x] ^= !self.reserved[y][x] && masked(mask, x, y);
            }
        }
    }

    /// The standard's penalty: runs of 5 or more, blocks of 2 by 2, what looks like a finder pattern, and dark modules
    /// away from half.
    fn penalty(&self) -> usize {
        let size = self.size;
        let mut result = 0;
        for a in 0..size {
            result += line_penalty(size, |b| self.dark[a][b]) + line_penalty(size, |b| self.dark[b][a]);
        }
        for y in 1..size {
            for x in 1..size {
                let on = self.dark[y][x];
                if on == self.dark[y - 1][x] && on == self.dark[y][x - 1] && on == self.dark[y - 1][x - 1] {
                    result += 3;
                }
            }
        }
        let dark = self.dark.iter().flatten().filter(|on| **on).count();
        let total = size * size;
        result + ((dark * 20).abs_diff(total * 10).div_ceil(total) - 1) * 10
    }
}

fn line_penalty(size: usize, at: impl Fn(usize) -> bool) -> usize {
    let (mut result, mut colour, mut run) = (0, false, 0);
    let mut history = [0; 7];
    // the light border round the code counts in the first run and in the last
    let add = |run: usize, history: &mut [usize; 7]| {
        history.rotate_right(1);
        history[0] = if history[1] == 0 { run + size } else { run };
    };
    for b in 0..size {
        if at(b) == colour {
            run += 1;
            result += match run {
                5 => 3,
                6.. => 1,
                _ => 0,
            };
            continue;
        }
        add(run, &mut history);
        if !colour {
            result += finder_like(&history) * 40;
        }
        (colour, run) = (at(b), 1);
    }
    if colour {
        add(run, &mut history);
        run = 0;
    }
    add(run + size, &mut history);
    result + finder_like(&history) * 40
}

/// Runs of 1:1:3:1:1 with 4 light modules on a side: how many of them end here.
fn finder_like(history: &[usize; 7]) -> usize {
    let n = history[1];
    let core = n > 0 && history[2] == n && history[3] == n * 3 && history[4] == n && history[5] == n;
    usize::from(core && history[0] >= n * 4 && history[6] >= n) + usize::from(core && history[6] >= n * 4 && history[0] >= n)
}

/// The rows and columns of the alignment patterns' centres.
fn alignment_centres(version: usize, size: usize) -> Vec<usize> {
    if version == 1 {
        return vec![];
    }
    let count = version / 7 + 2;
    let step = (version * 4 + 4).div_ceil(count * 2 - 2) * 2;
    let mut centres: Vec<usize> = (0..count - 1).map(|at| size - 7 - at * step).collect();
    centres.push(6);
    centres.reverse();
    centres
}

/// The code of `text`, row by row, true for a dark module, without the light border round it; none when it is too long.
pub fn encode(text: &str) -> Option<Vec<Vec<bool>>> {
    let (version, codewords) = encode_data(text.as_bytes())?;
    let mut grid = Grid::new(version);
    grid.place(&with_error_correction(&codewords, version));
    let best = (0..8).min_by_key(|mask| {
        grid.apply(*mask);
        grid.format(*mask);
        let penalty = grid.penalty();
        grid.apply(*mask);
        penalty
    })?;
    grid.apply(best);
    grid.format(best);
    Some(grid.dark)
}

/// The light border the readers need.
const QUIET: usize = 4;

/// The code of `text`, `size` points wide, read out as `name`. Dark on light in every style: a camera reads that best.
/// None when the text is too long for a code.
pub fn qr_code(text: &str, name: &str, size: f32, theme: &Theme) -> Option<El> {
    let c = &theme.colors;
    let modules = encode(text)?;
    let module = size / (modules.len() + 2 * QUIET) as f32;
    let mut shape = Shape::new();
    for (y, row) in modules.iter().enumerate() {
        // one box for each run of dark modules: between two boxes a light hair would show
        let mut x = 0;
        while x < row.len() {
            let run = row[x..].iter().take_while(|on| **on).count();
            if run > 0 {
                shape = shape.rect([(x + QUIET) as f32 * module, (y + QUIET) as f32 * module, run as f32 * module, module], c.qr_dark);
            }
            x += run.max(1);
        }
    }
    Some(el().size(size, size).radius(sizes::RADIUS_SM).fill(c.qr_light).shape(shape).role("img").label(name.to_owned()))
}
