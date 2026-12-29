//! What JavaScript did with text and numbers without saying: lengths and cuts in UTF-16 units, its trim, its numbers.

/// `buffer.toString('hex')`.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `text.length`.
pub fn len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(start, end)`. A cut through an emoji leaves half of it, which a String cannot hold: U+FFFD, as node writes it
/// out. The length is the same; joining two such halves does not give the emoji back.
pub fn slice(text: &str, start: i64, end: Option<i64>) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let length = units.len() as i64;
    let at = |index: i64| if index < 0 { length.saturating_add(index).max(0) } else { index.min(length) } as usize;
    let (from, to) = (at(start), at(end.unwrap_or(length)));
    String::from_utf16_lossy(&units[from..to.max(from)])
}

/// `text.trim()`.
pub fn trim(text: &str) -> &str {
    // Rust's white space, but for U+0085, which JavaScript keeps, and U+FEFF, which it takes away
    text.trim_matches(|c: char| c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}'))
}

/// `String(number)`.
pub fn number(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "NaN"
        } else if value > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_owned();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    // Rust gives the same shortest digits as JavaScript, but never chooses the exponent form: ECMAScript's Number::toString
    let mut scientific = format!("{:e}", value.abs());
    // when two shortest writings are equally near, JavaScript takes the even one: so does a rounding to as many digits
    let precision = scientific.find('e').expect("{:e} writes an exponent").saturating_sub(2);
    let even = format!("{:.precision$e}", value.abs());
    if even.parse() == Ok(value.abs()) {
        scientific = even;
    }
    let (mantissa, exponent) = scientific.split_once('e').expect("{:e} writes an exponent");
    let digits = mantissa.replace('.', "");
    let count = digits.len() as i32;
    let point = exponent.parse::<i32>().expect("the exponent is a number") + 1;
    let sign = if value < 0.0 { "-" } else { "" };
    let body = if count <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - count) as usize))
    } else if 0 < point && point <= 21 {
        format!("{}.{}", &digits[..point as usize], &digits[point as usize..])
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat(-point as usize))
    } else {
        let dot = if count > 1 { "." } else { "" };
        format!("{}{dot}{}e{:+}", &digits[..1], &digits[1..], point - 1)
    };
    format!("{sign}{body}")
}

/// `count.toLocaleString('en-US')` of a whole number.
pub fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut said = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            said.push(',');
        }
        said.push(digit);
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    // every expected value here was printed by node 24

    #[test]
    fn counts_utf16_units() {
        assert_eq!((len(""), len("é"), len("ab😀cd"), len("é👨‍👩‍👧x")), (0, 1, 6, 10));
    }

    #[test]
    fn cuts_an_emoji_as_javascript_does() {
        // what node writes out for these slices: the half left by the cut is U+FFFD
        for (start, end, said, units) in [
            (0, Some(3), "ab\u{fffd}", 3),
            (0, Some(4), "ab😀", 4),
            (3, None, "\u{fffd}cd", 3),
            (-3, None, "\u{fffd}cd", 3),
            (0, Some(-3), "ab\u{fffd}", 3),
            (2, Some(2), "", 0),
            (5, Some(2), "", 0),
            (-99, Some(99), "ab😀cd", 6),
        ] {
            let cut = slice("ab😀cd", start, end);
            assert_eq!((cut.as_str(), len(&cut)), (said, units), "slice({start}, {end:?})");
        }
        assert_eq!(slice("é👨‍👩‍👧x", 0, Some(4)), "é👨\u{200d}");
    }

    #[test]
    fn trims_what_javascript_trims() {
        assert_eq!(trim("\u{feff} a \u{a0}"), "a");
        assert_eq!(trim("\u{85}a\u{85}"), "\u{85}a\u{85}");
        assert_eq!(trim("\u{2028}\u{3000}a\u{200b}"), "a\u{200b}");
        assert_eq!(trim(" \t\r\n\u{b}\u{c}a b "), "a b");
    }

    #[test]
    fn writes_a_number_as_javascript_does() {
        for (value, said) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-1.0, "-1"),
            (1.5, "1.5"),
            (100.0, "100"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (123456789012345680000.0, "123456789012345680000"),
            (1e-6, "0.000001"),
            (1e-7, "1e-7"),
            (1.2e-7, "1.2e-7"),
            (0.1 + 0.2, "0.30000000000000004"),
            (-2.5e25, "-2.5e+25"),
            (5e-324, "5e-324"),
            (f64::MAX, "1.7976931348623157e+308"),
            (1234.5678, "1234.5678"),
            // two shortest writings equally near the value: the even last digit
            (f64::from_bits(0x43000e686aa2245a), "564930156971147.2"),
            (f64::from_bits(0xc2e23f27769d36c4), "-160499634596278.12"),
            (f64::from_bits(0xc31c474a6f7a55c9), "-1989921092834674.2"),
            (9007199254740992.0, "9007199254740992"),
            (f64::NAN, "NaN"),
            (f64::INFINITY, "Infinity"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(number(value), said);
        }
    }

    #[test]
    fn groups_thousands_as_in_english() {
        for (count, said) in [(0, "0"), (7, "7"), (999, "999"), (1000, "1,000"), (12345, "12,345"), (1234567, "1,234,567")] {
            assert_eq!(grouped(count), said);
        }
    }
}
