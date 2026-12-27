//! The shape of a picture before it comes (`src/state/picture-ratio.ts`): width over height.

use std::sync::LazyLock;

use fancy_regex::Regex;

use super::bounded;

const NARROWEST: f64 = 0.4;
const WIDEST: f64 = 4.0;

/// The pattern as a word of its own, as JavaScript reads words: only ASCII letters, digits and `_` belong to one, so
/// "16:9" is found between Chinese characters too.
fn word(inside: &str) -> Regex {
    Regex::new(&format!("(?i)(?<![A-Za-z0-9_])(?:{inside})(?![A-Za-z0-9_])")).expect("a pattern of this file")
}

static SIZED: LazyLock<Regex> = LazyLock::new(|| word(r"([0-9]{3,4})\s*(?:px)?\s*[x×]\s*([0-9]{3,4})"));
static NAMED: LazyLock<Regex> = LazyLock::new(|| word("(21:9|16:9|16:10|9:21|9:16|10:16|4:3|3:4|3:2|2:3|5:4|4:5|3:1|1:3|2:1|1:2|1:1)"));
static WORDS: LazyLock<[(Regex, f64); 3]> = LazyLock::new(|| {
    [
        (word("square|carrée?"), 1.0),
        (word("landscape format|landscape orientation|horizontal|format paysage|widescreen|banner|bannière"), 3.0 / 2.0),
        (word("portrait format|portrait orientation|vertical|format portrait"), 2.0 / 3.0),
    ]
});

fn held(ratio: f64) -> f64 {
    bounded(ratio, NARROWEST, WIDEST)
}

/// The two numbers of the first match that has some, over one another.
fn over(width: &str, height: &str) -> Option<f64> {
    Some(held(width.parse::<f64>().ok()? / height.parse::<f64>().ok()?))
}

/// What the request asks for: a size, a named ratio or a word, else a square.
pub fn asked_ratio(prompt: &str) -> f64 {
    let sized = SIZED.captures(prompt).ok().flatten().and_then(|size| over(&size[1], &size[2]));
    let named = || {
        let named = NAMED.captures(prompt).ok().flatten()?;
        let (width, height) = named[1].split_once(':')?;
        over(width, height)
    };
    let worded = || WORDS.iter().find(|(word, _)| word.is_match(prompt).unwrap_or(false)).map(|(_, ratio)| *ratio);
    sized.or_else(named).or_else(worded).unwrap_or(1.0)
}

/// The ratio of a picture whose size is known.
pub fn picture_ratio(width: Option<f64>, height: Option<f64>) -> Option<f64> {
    let (width, height) = (width.filter(|width| *width != 0.0)?, height.filter(|height| *height != 0.0)?);
    Some(held(width / height))
}
