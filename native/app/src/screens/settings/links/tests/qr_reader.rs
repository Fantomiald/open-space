//! A reader of QR codes, for the tests: level M, byte mode, versions 1 to 10, a code with no fault. It knows nothing of
//! how `kit::qr` writes one: what it needs it reads in the modules, as the standard (ISO/IEC 18004) lays them out.

/// Error correction codewords in a block, and blocks, at level M, by version.
const BLOCKS: [(usize, usize); 10] = [(10, 1), (16, 1), (26, 1), (18, 2), (24, 2), (16, 4), (18, 4), (22, 4), (22, 5), (26, 5)];
/// Where the alignment patterns are centred.
const CENTRES: [&[usize]; 10] = [&[], &[6, 18], &[6, 22], &[6, 26], &[6, 30], &[6, 34], &[6, 22, 38], &[6, 24, 42], &[6, 26, 46], &[6, 28, 50]];

/// Whether a module is of a pattern, not of what is written.
fn is_pattern(version: usize, size: usize, x: usize, y: usize) -> bool {
    let corner = |x: usize, y: usize| x < 9 && y < 9;
    let finder = corner(x, y) || corner(size - 1 - x + usize::from(x > size / 2), y) && x > size / 2 || corner(x, size - 1 - y + usize::from(y > size / 2)) && y > size / 2;
    let centres = CENTRES[version - 1];
    let near = |at: usize| centres.iter().copied().find(|centre| centre.abs_diff(at) <= 2);
    let aligned = match (near(x), near(y)) {
        (Some(cx), Some(cy)) => ![(6, 6), (6, size - 7), (size - 7, 6)].contains(&(cx, cy)),
        _ => false,
    };
    let versioned = version >= 7 && (x < 6 && y >= size - 11 && y < size - 8 || y < 6 && x >= size - 11 && x < size - 8);
    finder || x == 6 || y == 6 || aligned || versioned
}

pub fn read(modules: &[Vec<bool>]) -> Option<String> {
    let size = modules.len();
    let version = (size - 17) / 4;
    // the five bits of the level and the mask, by the top left corner, under their own mask
    let format = (0..5).fold(0u32, |bits, at| bits << 1 | u32::from(modules[8][at])) ^ 0b10101;
    if format >> 3 != 0b00 {
        return None;
    }
    let flips = |x: usize, y: usize| match format & 0b111 {
        0 => (x + y).is_multiple_of(2),
        1 => y.is_multiple_of(2),
        2 => x.is_multiple_of(3),
        3 => (x + y).is_multiple_of(3),
        4 => (x / 3 + y / 2).is_multiple_of(2),
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3).is_multiple_of(2),
        _ => ((x + y) % 2 + (x * y) % 3).is_multiple_of(2),
    };
    let mut bits = vec![];
    let mut right = size - 1;
    let mut up = true;
    loop {
        for step in 0..size {
            let y = if up { size - 1 - step } else { step };
            for x in [right, right - 1] {
                if !is_pattern(version, size, x, y) {
                    bits.push(modules[y][x] ^ flips(x, y));
                }
            }
        }
        up = !up;
        match right {
            1 => break,
            // the column of the timing pattern is stepped over
            8 => right = 5,
            _ => right -= 2,
        }
    }
    let codewords: Vec<u8> = bits.as_chunks::<8>().0.iter().map(|byte| byte.iter().fold(0, |byte, bit| byte << 1 | u8::from(*bit))).collect();
    let (correction, blocks) = BLOCKS[version - 1];
    let written = codewords.len() - correction * blocks;
    let (short, longer) = (written / blocks, written % blocks);
    let length = |block: usize| short + usize::from(block >= blocks - longer);
    let mut parts = vec![vec![]; blocks];
    let mut next = codewords.into_iter();
    for at in 0..=short {
        for (block, part) in parts.iter_mut().enumerate() {
            if at < length(block) {
                part.push(next.next()?);
            }
        }
    }
    let data = parts.concat();
    let bits: Vec<bool> = data.iter().flat_map(|byte| (0..8).rev().map(move |at| byte >> at & 1 == 1)).collect();
    let number = |from: usize, many: usize| bits[from..from + many].iter().fold(0usize, |all, bit| all << 1 | usize::from(*bit));
    if number(0, 4) != 0b0100 {
        return None;
    }
    let counted = if version < 10 { 8 } else { 16 };
    let bytes = (0..number(4, counted)).map(|at| number(4 + counted + at * 8, 8) as u8).collect();
    String::from_utf8(bytes).ok()
}
