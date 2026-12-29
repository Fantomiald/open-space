//! The order of `localeCompare`: without accents and case first, then accents, then lowercase before uppercase; numbers
//! by value when asked. Right for the Latin letters (up to U+024F, and U+1E00 to U+1EFF), ASCII signs and digits a file or a
//! name is made of; the tables are node's own answers.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// `a.localeCompare(b)`.
pub fn compare(a: &str, b: &str) -> Ordering {
    Key::of(a, false).cmp(&Key::of(b, false))
}

/// `a.localeCompare(b, undefined, { numeric: true })`: "file2" before "file10".
pub fn compare_numeric(a: &str, b: &str) -> Ordering {
    Key::of(a, true).cmp(&Key::of(b, true))
}

/// `a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' })`: accents and case make no difference.
pub fn compare_numeric_base(a: &str, b: &str) -> Ordering {
    Key::of(a, true).letters.cmp(&Key::of(b, true).letters)
}

/// What a text is compared by, one after the other: its letters, then its accents, then its capitals.
#[derive(PartialEq, Eq, PartialOrd, Ord, Default)]
struct Key {
    letters: Vec<Letter>,
    accents: Vec<Vec<u32>>,
    /// lowercase, then titlecase, then uppercase; a joined or raised letter after the plain one
    capitals: Vec<u8>,
}

/// The variants are in the order they sort in.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Letter {
    Space(char),
    /// its rank among the signs of ASCII, then its code point for another one
    Sign(u32, u32),
    /// how many digits, then the digits: by value once the leading zeros are gone
    Number(usize, String),
    /// the code point times 64, which leaves room for the letters that sort between two others
    Other(u32),
}

/// The ASCII signs as `localeCompare` orders them.
const SIGNS: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
/// The accents in the order `localeCompare` weighs them.
const ACCENTS: &str = "\u{301}\u{300}\u{306}\u{302}\u{30c}\u{30a}\u{308}\u{30b}\u{303}\u{307}\u{327}\u{328}\u{304}\u{309}\u{30f}\u{311}\u{31b}\u{323}\u{324}\u{325}\u{326}\u{32d}\u{32e}\u{330}\u{331}";

/// What is compared as another letter or as two: what it is written as, the accent it counts as having (just after this
/// one), and how far after the plain writing it sorts when only the capitals are left to tell them apart.
#[rustfmt::skip]
const WRITTEN_AS: &[(char, &str, Option<char>, u8)] = &[
    ('ø', "o", Some('\u{307}'), 0), ('đ', "d", Some('\u{304}'), 0), ('ħ', "h", Some('\u{304}'), 0), ('ł', "l", Some('\u{304}'), 0),
    ('ð', "d", Some('\u{331}'), 0), ('ŀ', "l", Some('\u{331}'), 0), ('ſ', "s", Some('\u{331}'), 0),
    ('œ', "oe", Some('\u{331}'), 0), ('æ', "ae", Some('\u{331}'), 0), ('ß', "ss", Some('\u{331}'), 0),
    ('…', "...", Some('\u{331}'), 0), ('‘', "'", Some('\u{331}'), 0), ('’', "'", Some('\u{331}'), 0), ('“', "\"", Some('\u{331}'), 0), ('”', "\"", Some('\u{331}'), 0),
    ('ĳ', "ij", None, 1), ('ǳ', "dz", None, 1), ('ǆ', "dz\u{30c}", None, 1), ('ǉ', "lj", None, 1), ('ǌ', "nj", None, 1),
    ('ƍ', "zw", None, 1), ('ƾ', "ts", None, 1), ('ȸ', "db", None, 1), ('ȹ', "qp", None, 1), ('ỻ', "ll", None, 1),
    ('ª', "a", None, 4), ('º', "o", None, 4),
];

/// The Latin letters that are no other one with an accent, each row sorting right after its letter of A to Z.
#[rustfmt::skip]
const BETWEEN: &[(char, &str)] = &[
    ('a', "ẚⱥ"), ('b', "ƀɓƃ"), ('c', "ȼƈ"), ('d', "ɖɗƌȡẟ"), ('e', "ɇǝəɛ"), ('f', "ƒ"), ('g', "ǥɠɣƣ"), ('h', "ƕ"), ('i', "ıɨɩ"),
    ('j', "ȷɉ"), ('k', "ƙ"), ('l', "ƚȴƛ"), ('n', "ɲƞȵŋ"), ('o', "ɔɵȣ"), ('p', "ƥ"), ('q', "ɋĸ"), ('r', "ʀɍ"), ('s', "ȿẜẝʃƪ"),
    ('t', "ŧⱦƫƭʈȶ"), ('u', "ʉɯʊ"), ('v', "ʋỽʌ"), ('y', "ɏƴỿȝ"), ('z', "ƶȥɀʒƹƺþƿƻƨƽƅɂŉǀǁǂǃ"),
];

fn primary(letter: char) -> Letter {
    let between = BETWEEN.iter().find_map(|(after, row)| row.chars().position(|own| own == letter).map(|at| u32::from(*after) * 64 + 1 + at as u32));
    Letter::Other(between.unwrap_or_else(|| u32::from(letter) * 64))
}

fn accent(mark: char) -> u32 {
    ACCENTS.chars().position(|known| known == mark).map_or_else(|| 0x1000 + u32::from(mark), |at| at as u32 * 2)
}

fn sign(c: char) -> Option<u32> {
    SIGNS.find(c).map(|at| at as u32 * 4)
}

/// Where a sign sorts: the dashes beside the hyphen, the currencies after `$`, any other sign or an emoji just before it.
fn other_sign(c: char) -> Letter {
    let beside = |ascii, offset: i32| sign(ascii).expect("a sign of ASCII").saturating_add_signed(offset);
    match c {
        '–' => Letter::Sign(beside('-', 1), 0),
        '\u{2014}' => Letter::Sign(beside('-', 2), 0),
        '¢'..='¥' | '\u{20a0}'..='\u{20c0}' => Letter::Sign(beside('$', 1), u32::from(c)),
        _ => sign(c).map_or(Letter::Sign(beside('$', -1), u32::from(c)), |rank| Letter::Sign(rank, 0)),
    }
}

impl Key {
    fn push(&mut self, letter: Letter, accent: Option<u32>, capital: u8) {
        self.letters.push(letter);
        self.accents.push(accent.into_iter().collect());
        self.capitals.push(capital);
    }

    /// An accent on the letter before it.
    fn mark(&mut self, mark: char) {
        if let Some(accents) = self.accents.last_mut() {
            accents.push(accent(mark));
        }
    }

    fn of(text: &str, numeric: bool) -> Self {
        let mut key = Self::default();
        let mut characters = text.nfd().peekable();
        while let Some(c) = characters.next() {
            let lower = c.to_lowercase().next().unwrap_or(c);
            let capital = if c.is_uppercase() { 2 } else { u8::from(c != lower) };
            if let Some(&(_, written, counts_as, later)) = WRITTEN_AS.iter().find(|row| row.0 == lower) {
                let mut with_accent = counts_as.map(|after| accent(after) + 1);
                for other in written.chars() {
                    if is_combining_mark(other) {
                        key.mark(other);
                    } else {
                        let letter = if other.is_alphabetic() { primary(other) } else { other_sign(other) };
                        key.push(letter, with_accent.take(), capital + later);
                    }
                }
            } else if is_combining_mark(c) {
                key.mark(c);
            } else if c.is_whitespace() {
                key.push(Letter::Space(c), None, 0);
            } else if c.is_ascii_digit() {
                let mut digits = String::from(c);
                while let Some(next) = characters.next_if(|next| numeric && next.is_ascii_digit()) {
                    digits.push(next);
                }
                let digits = if numeric { digits.trim_start_matches('0') } else { &digits };
                key.push(Letter::Number(digits.len(), digits.to_owned()), None, 0);
            } else if c.is_alphanumeric() {
                key.push(primary(lower), None, capital);
            } else {
                key.push(other_sign(c), None, 0);
            }
        }
        key
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the words, then node 24's own `[...words].sort(...)` for each way of comparing
    #[rustfmt::skip]
    const WORDS: &[&str] = &[
        "b", "a", "A", "á", "Á", "ab", "a b", "a-b", "a_b", "a.b", "a1", "a2", "a10", "a01", "a001", "1", "10", "2", ".env", "_x", "-x", "(x)", "[x]", "@x", "#x", "~x", "$x",
        "+x", " x", "x", "é", "e", "f", "E", "zèbre", "zebre", "Zebra", "œuvre", "oeuvre", "of", "ø", "o", "p", "ß", "ss", "st", "æ", "ae", "af", "ça", "ca", "cb", "côte",
        "cote", "coté", "côté", "file.ts", "file.test.ts", "file-2.ts", "file10.ts", "file2.ts", "README.md", "readme.md", "v1.9.0", "v1.10.0", "α", "я", "漢", "Ω", "€", "£",
        "\u{2014}", "…", "’", "'", "\"", "naïve", "naive", "Naive", "!", "?", ",", ";", ":", "{", "}", "*", "/", "\\", "&", "%", "`", "^", "<", "=", ">", "|", "è", "ê", "ë",
        "Đ", "đ", "d", "e2", "Œ", "Æ", "ẞ", "📁", "A1", "a 1", "“x", "–x", "%20", "[1]", "a (2)", "Ł", "l",
    ];
    #[rustfmt::skip]
    const PLAIN: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "'", "’", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "10", "2", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a001", "a01",
        "a1", "A1", "a10", "a2", "ab", "ae", "æ", "Æ", "af", "b", "ca", "ça", "cb", "cote", "coté", "côte", "côté", "d", "đ", "Đ", "e", "E", "é", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file10.ts", "file2.ts", "l", "Ł", "naive", "Naive", "naïve", "o", "ø", "Œ", "oeuvre", "œuvre", "of", "p", "readme.md",
        "README.md", "ss", "ß", "ẞ", "st", "v1.10.0", "v1.9.0", "x", "Zebra", "zebre", "zèbre", "α", "Ω", "я", "漢",
    ];
    #[rustfmt::skip]
    const NUMERIC: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "'", "’", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "2", "10", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a1", "a01",
        "a001", "A1", "a2", "a10", "ab", "ae", "æ", "Æ", "af", "b", "ca", "ça", "cb", "cote", "coté", "côte", "côté", "d", "đ", "Đ", "e", "E", "é", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file2.ts", "file10.ts", "l", "Ł", "naive", "Naive", "naïve", "o", "ø", "Œ", "oeuvre", "œuvre", "of", "p", "readme.md",
        "README.md", "ss", "ß", "ẞ", "st", "v1.9.0", "v1.10.0", "x", "Zebra", "zebre", "zèbre", "α", "Ω", "я", "漢",
    ];
    #[rustfmt::skip]
    const BASE: &[&str] = &[
        " x", "_x", "-x", "–x", "\u{2014}", ",", ";", ":", "!", "?", "…", ".env", "’", "'", "\"", "“x", "(x)", "[1]", "[x]", "{", "}", "@x", "*", "/", "\\", "&", "#x", "%",
        "%20", "`", "^", "+x", "<", "=", ">", "|", "~x", "📁", "$x", "£", "€", "1", "2", "10", "a", "A", "á", "Á", "a (2)", "a 1", "a b", "a_b", "a-b", "a.b", "a1", "a01",
        "a001", "A1", "a2", "a10", "ab", "æ", "ae", "Æ", "af", "b", "ça", "ca", "cb", "côte", "cote", "coté", "côté", "Đ", "đ", "d", "é", "e", "E", "è", "ê", "ë", "e2", "f",
        "file-2.ts", "file.test.ts", "file.ts", "file2.ts", "file10.ts", "Ł", "l", "naïve", "naive", "Naive", "ø", "o", "Œ", "œuvre", "oeuvre", "of", "p", "README.md",
        "readme.md", "ß", "ss", "ẞ", "st", "v1.9.0", "v1.10.0", "x", "Zebra", "zèbre", "zebre", "α", "Ω", "я", "漢",
    ];

    fn sorted(by: fn(&str, &str) -> Ordering) -> Vec<&'static str> {
        let mut words = WORDS.to_vec();
        words.sort_by(|a, b| by(a, b));
        words
    }

    #[test]
    fn sorts_as_locale_compare_does() {
        assert_eq!(sorted(compare), PLAIN);
    }

    #[test]
    fn sorts_numbers_by_value_when_asked() {
        assert_eq!(sorted(compare_numeric), NUMERIC);
    }

    #[test]
    fn sorts_files_without_minding_accents_and_case() {
        assert_eq!(sorted(compare_numeric_base), BASE);
    }

    // every letter of U+00C0 to U+024F and U+1E00 to U+1EFF with A to Z, as node 24 sorts them
    #[rustfmt::skip]
    const LATIN: &[&str] = &[
        "aAªáÁàÀăĂắẮằẰẵẴẳẲâÂấẤầẦẫẪẩẨǎǍåÅǻǺäÄǟǞãÃȧȦǡǠąĄāĀảẢȁȀȃȂạẠặẶậẬḁḀæÆǽǼǣǢẚȺbBḃḂḅḄḇḆƀɃƁƃƂcCćĆĉĈčČċĊçÇḉḈȼȻƈƇ",
        "dDďĎḋḊḑḐđĐḍḌḓḒḏḎðÐȸǳǲǱǆǅǄƉƊƌƋȡẟeEéÉèÈĕĔêÊếẾềỀễỄểỂěĚëËẽẼėĖȩȨḝḜęĘēĒḗḖḕḔẻẺȅȄȇȆẹẸệỆḙḘḛḚɇɆǝƎƏƐfFḟḞƒƑgGǵǴğ",
        "ĞĝĜǧǦġĠģĢḡḠǥǤƓƔƣƢhHĥĤȟȞḧḦḣḢḩḨħĦḥḤḫḪẖƕǶiIíÍìÌĭĬîÎǐǏïÏḯḮĩĨİįĮīĪỉỈȉȈȋȊịỊḭḬĳĲıƗƖjJĵĴǰȷɉɈkKḱḰǩǨķĶḳḲḵḴƙƘlL",
        "ĺĹľĽļĻłŁḷḶḹḸḽḼḻḺŀĿǉǈǇỻỺƚȽȴƛmMḿḾṁṀṃṂnNńŃǹǸňŇñÑṅṄņŅṇṆṋṊṉṈǌǋǊƝƞȠȵŋŊoOºóÓòÒŏŎôÔốỐồỒỗỖổỔǒǑöÖȫȪőŐõÕṍṌṏṎȭȬȯ",
        "ȮȱȰøØǿǾǫǪǭǬōŌṓṒṑṐỏỎȍȌȏȎơƠớỚờỜỡỠởỞợỢọỌộỘœŒƆƟȣȢpPṕṔṗṖƥƤqQȹɋɊĸrRŕŔřŘṙṘŗŖȑȐȓȒṛṚṝṜṟṞƦɍɌsSśŚṥṤŝŜšŠṧṦṡṠşŞṣṢ",
        "ṩṨșȘſẛßẞȿẜẝƩƪtTťŤẗṫṪţŢṭṬțȚṱṰṯṮƾŧŦȾƫƭƬƮȶuUúÚùÙŭŬûÛǔǓůŮüÜǘǗǜǛǚǙǖǕűŰũŨṹṸųŲūŪṻṺủỦȕȔȗȖưƯứỨừỪữỮửỬựỰụỤṳṲṷṶṵ",
        "ṴɄƜƱvVṽṼṿṾƲỽỼɅwWẃẂẁẀŵŴẘẅẄẇẆẉẈxXẍẌẋẊyYýÝỳỲŷŶẙÿŸỹỸẏẎȳȲỷỶỵỴɏɎƴƳỿỾȝȜzZźŹẑẐžŽżŻẓẒẕẔƍƶƵȥȤɀƷǯǮƹƸƺþÞƿǷƻƨƧƽƼƅ",
        "ƄɂɁŉǀǁǂǃ",
    ];

    #[test]
    fn sorts_every_latin_letter_as_node_does() {
        let expected: Vec<String> = LATIN.concat().chars().map(String::from).collect();
        let mut letters: Vec<String> = expected.iter().rev().cloned().collect();
        letters.sort_by(|a, b| compare(a, b));
        assert_eq!(letters.concat(), expected.concat());
    }

    #[test]
    fn sorts_words_with_accents_and_joined_letters_as_node_does() {
        let expected: Vec<&str> = "ae aé áe æ ǽ ake Ake Åke Äke de ðe df Dorde Ďorde Đorđe dz ǳ dź dž ǆ eth ij ĳ ij́ íj Laetitia Laétitia Lætitia Lukasz Ĺukasz Łukasz ö ő õ ø ǫ Ol Öl Øl oz soeur soéur sóeur sœur Strasse Strasśe Straße Thor zebra Þór".split(' ').collect();
        let mut words: Vec<&str> = expected.iter().rev().copied().collect();
        words.sort_by(|a, b| compare(a, b));
        assert_eq!(words, expected);
    }

    #[test]
    fn says_which_are_the_same() {
        use Ordering::{Equal, Greater, Less};
        for (a, b, plain, numeric, base) in [
            ("a", "A", Less, Less, Equal),
            ("a", "á", Less, Less, Equal),
            ("a1", "a01", Greater, Equal, Equal),
            ("e\u{301}", "é", Equal, Equal, Equal),
            ("", "a", Less, Less, Less),
            ("A", "á", Less, Less, Equal),
            ("ab", "Aa", Greater, Greater, Greater),
            ("cote", "côte", Less, Less, Equal),
            ("côte", "coté", Greater, Greater, Equal),
            ("a b", "ab", Less, Less, Less),
            ("10.2", "10.10", Greater, Less, Less),
            ("2.1.9", "2.1.10", Greater, Less, Less),
            ("œ", "oe", Greater, Greater, Equal),
            ("ß", "ss", Greater, Greater, Equal),
            ("æ", "ae", Greater, Greater, Equal),
        ] {
            assert_eq!((compare(a, b), compare_numeric(a, b), compare_numeric_base(a, b)), (plain, numeric, base), "{a:?} {b:?}");
            assert_eq!(compare(b, a), plain.reverse(), "{b:?} {a:?}");
        }
    }
}
