//! A QR code (ISO/IEC 18004), for the link that pairs a phone (`src/lib/qr.ts`): byte mode, error correction level M
//! (15 % of the code can be lost), versions 1 to 10, up to 213 bytes.

use qrcode::bits::Bits;
use qrcode::{Color, EcLevel, QrCode, Version};
use rune::{El, Shape, el};

use crate::theme::{Theme, sizes};

/// The code of `text`, row by row, true for a dark module, without the light border round it; none when it is too long.
pub fn encode(text: &str) -> Option<Vec<Vec<bool>>> {
    let code = (1..=10).find_map(|version| {
        // one segment of bytes, as the page does: `QrCode::new` would split the text into modes
        let mut bits = Bits::new(Version::Normal(version));
        bits.push_byte_data(text.as_bytes()).ok()?;
        bits.push_terminator(EcLevel::M).ok()?;
        QrCode::with_bits(bits, EcLevel::M).ok()
    })?;
    Some(code.to_colors().chunks(code.width()).map(|row| row.iter().map(|module| *module == Color::Dark).collect()).collect())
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
