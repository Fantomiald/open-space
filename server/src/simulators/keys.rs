//! What is typed on a simulator: the keys of a keyboard by their place (HID usages), for the layouts known here.

use serde::{Serialize, Serializer};
use shared::types::SimulatorKey;
use unicode_normalization::UnicodeNormalization;

const SHIFT: u16 = 0xe1;
const OPTION: u16 = 0xe2;
const COMMAND: u16 = 0xe3;
const FIRST_KEY: u16 = 0x04;
const ENTER: u16 = 0x28;

const ACUTE: char = '\u{301}';
const GRAVE: char = '\u{300}';
const CIRCUMFLEX: char = '\u{302}';
const DIAERESIS: char = '\u{308}';
const TILDE: char = '\u{303}';
const CEDILLA: char = '\u{327}';

/// A key, and the one held with it.
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Stroke {
    usage: u16,
    held: Option<u16>,
}

const fn with(usage: u16, held: u16) -> Stroke {
    Stroke { usage, held: Some(held) }
}

/// The characters of the keys from the first one on, alone and with Shift; `\0`: none that is told here.
#[derive(Debug, PartialEq)]
pub struct KeyLayout {
    plain: &'static str,
    shifted: &'static str,
    accents: &'static [(char, Stroke)],
}

static US: KeyLayout = KeyLayout {
    plain: "abcdefghijklmnopqrstuvwxyz1234567890\0\0\0\0 -=[]\\\0;'`,./",
    shifted: "ABCDEFGHIJKLMNOPQRSTUVWXYZ!@#$%^&*()\0\0\0\0\0_+{}|\0:\"~<>?",
    accents: &[(ACUTE, with(0x08, OPTION)), (GRAVE, with(0x35, OPTION)), (CIRCUMFLEX, with(0x0c, OPTION)), (DIAERESIS, with(0x18, OPTION)), (TILDE, with(0x11, OPTION))],
};
static FRENCH: KeyLayout = KeyLayout {
    plain: "qbcdefghijkl,noparstuvzxyw&é\"'(§è!çà\0\0\0\0 )-\0$\0\0mù\0;:=",
    shifted: "QBCDEFGHIJKL?NOPARSTUVZXYW1234567890\0\0\0\0\0°_\0*\0\0M%\0./+",
    accents: &[(CIRCUMFLEX, Stroke { usage: 0x2f, held: None }), (DIAERESIS, with(0x2f, SHIFT))],
};
static GERMAN: KeyLayout = KeyLayout {
    plain: "abcdefghijklmnopqrstuvwxzy1234567890\0\0\0\0 ß\0ü+\0\0öä\0,.-",
    shifted: "ABCDEFGHIJKLMNOPQRSTUVWXZY!\"§$%&/()=\0\0\0\0\0?\0Ü*\0\0ÖÄ\0;:_",
    accents: &[(ACUTE, Stroke { usage: 0x2e, held: None }), (GRAVE, with(0x2e, SHIFT))],
};

pub fn us() -> &'static KeyLayout {
    &US
}

/// The layout of the keyboard iOS names this way, None when it is none of those known.
pub fn layout_of(keyboard: &str) -> Option<&'static KeyLayout> {
    if keyboard.is_empty() {
        return Some(&US);
    }
    let named = |key: &str| keyboard.split(['@', ';']).find_map(|part| part.strip_prefix(key)).filter(|value| !value.is_empty());
    let (hardware, software) = (named("hw=").unwrap_or("Automatic"), named("sw=").unwrap_or_default());
    if hardware == "US" {
        return Some(&US);
    }
    if hardware != "Automatic" {
        return None;
    }
    let language = |codes: &[&str]| codes.iter().any(|code| keyboard.strip_prefix(code).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')));
    if language(&["en_US", "en_AU", "en_CA", "en_NZ", "en_IN"]) && ["", "QWERTY"].contains(&software) {
        Some(&US)
    } else if language(&["fr_FR"]) && ["", "AZERTY-French", "AZERTY"].contains(&software) {
        Some(&FRENCH)
    } else if language(&["de_DE", "de_AT"]) && ["", "QWERTZ-German", "QWERTZ"].contains(&software) {
        Some(&GERMAN)
    } else {
        None
    }
}

/// A key going down or up, as serve-sim takes it.
#[derive(Debug, PartialEq, Serialize)]
pub struct KeyEvent {
    #[serde(rename = "type", serialize_with = "down_or_up")]
    pub down: bool,
    pub usage: u16,
}

fn down_or_up<S: Serializer>(down: &bool, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(if *down { "down" } else { "up" })
}

fn press(Stroke { usage, held }: Stroke) -> Vec<KeyEvent> {
    let mut events = vec![KeyEvent { down: true, usage }, KeyEvent { down: false, usage }];
    if let Some(held) = held {
        events.insert(0, KeyEvent { down: true, usage: held });
        events.push(KeyEvent { down: false, usage: held });
    }
    events
}

fn stroke_of(character: char, layout: &KeyLayout) -> Option<Stroke> {
    if character == '\n' {
        return Some(Stroke { usage: ENTER, held: None });
    }
    if character == '\0' {
        return None;
    }
    let place = |keys: &str| keys.chars().position(|each| each == character).map(|at| FIRST_KEY + at as u16);
    place(layout.plain).map(|usage| Stroke { usage, held: None }).or_else(|| place(layout.shifted).map(|usage| with(usage, SHIFT)))
}

fn strokes_of(character: char, layout: &KeyLayout) -> Option<Vec<Stroke>> {
    if let Some(direct) = stroke_of(character, layout) {
        return Some(vec![direct]);
    }
    let decomposed: Vec<char> = std::iter::once(character).nfd().collect();
    let [base, mark] = decomposed[..] else { return None };
    if *layout == US && mark == CEDILLA && base == 'c' {
        return Some(vec![with(0x06, OPTION)]);
    }
    let accent = layout.accents.iter().find(|(own, _)| *own == mark)?.1;
    let letter = stroke_of(base, layout)?;
    "aeiouyAEIOUY".contains(base).then(|| vec![accent, letter])
}

/// The keys that type `text`, None when one of its characters has none.
pub fn text_events(text: &str, layout: &KeyLayout) -> Option<Vec<KeyEvent>> {
    let strokes: Option<Vec<Vec<Stroke>>> = text.nfc().map(|character| strokes_of(character, layout)).collect();
    Some(strokes?.into_iter().flatten().flat_map(press).collect())
}

pub fn named_events(key: &SimulatorKey) -> Vec<KeyEvent> {
    let usage = match key {
        SimulatorKey::Enter => ENTER,
        SimulatorKey::Escape => 0x29,
        SimulatorKey::Backspace => 0x2a,
        SimulatorKey::Tab => 0x2b,
        SimulatorKey::Delete => 0x4c,
        SimulatorKey::ArrowRight => 0x4f,
        SimulatorKey::ArrowLeft => 0x50,
        SimulatorKey::ArrowDown => 0x51,
        SimulatorKey::ArrowUp => 0x52,
        SimulatorKey::Other(_) => return Vec::new(),
    };
    press(Stroke { usage, held: None })
}

/// ⌘ and a letter: ⌘A, ⌘C, ⌘V.
pub fn shortcut_events(letter: &str, layout: &KeyLayout) -> Vec<KeyEvent> {
    let usage = letter.chars().next().and_then(|letter| stroke_of(letter, layout)).map_or(FIRST_KEY, |stroke| stroke.usage);
    press(with(usage, COMMAND))
}
