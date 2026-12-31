//! A theme of VS Code read as a window style (`src/state/theme-file.ts`): the page's arithmetic, so the same colours.

use serde_json::Value;
use snowkite_core::protocol::CustomStyle;
use snowkite_core::rules::custom_style::style_name;

use super::style::Rgb;

pub const MAX_BYTES: u64 = 1_000_000;

const LIGHT_FROM: f64 = 0.4;
const READABLE_MUTED: f64 = 3.0;
const VISIBLE_ACCENT: f64 = 1.6;
const CLEAR_ACCENT: f64 = 3.0;
const QUIET_MUTED: u8 = 64;
const FUNCTIONS: &str = "entity.name.function";

/// What is left once the comments and the commas before a closing bracket are gone.
fn plain_json(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut comma = None;
    while let Some(next) = rest.next() {
        match (next, rest.peek()) {
            ('/', Some('/')) => while rest.next_if(|each| *each != '\n').is_some() {},
            ('/', Some('*')) => {
                rest.next();
                let mut before = ' ';
                for each in rest.by_ref() {
                    if (before, each) == ('*', '/') {
                        break;
                    }
                    before = each;
                }
            }
            ('"', _) => {
                comma = None;
                plain.push('"');
                while let Some(each) = rest.next() {
                    plain.push(each);
                    match each {
                        '\\' => plain.extend(rest.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            _ => {
                match next {
                    ',' => comma = Some(plain.len()),
                    '}' | ']' => {
                        if let Some(at) = comma.take() {
                            plain.remove(at);
                        }
                    }
                    each if !each.is_whitespace() => comma = None,
                    _ => {}
                }
                plain.push(next);
            }
        }
    }
    plain
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`, laid over `ground`. None for one that cannot be seen at all.
fn color_of(raw: &Value, ground: Rgb) -> Option<Rgb> {
    let digits = raw.as_str()?.strip_prefix('#')?;
    if !matches!(digits.len(), 3 | 4 | 6 | 8) || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let long: String = if digits.len() < 6 { digits.chars().flat_map(|digit| [digit, digit]).collect() } else { digits.to_owned() };
    let opacity = long.get(6..).filter(|part| !part.is_empty()).and_then(|part| u8::from_str_radix(part, 16).ok()).unwrap_or(255);
    let color = Rgb::hex(u32::from_str_radix(&long[..6], 16).ok()?);
    (opacity > 0).then(|| color.over(f64::from(opacity) / 255.0, ground))
}

/// The colour a theme gives the functions of the code: its best known one, when its buttons are too dark to be an accent.
fn function_color(rules: &Value) -> Option<&Value> {
    let named = |scope: &Value| match scope {
        Value::Array(all) => all.iter().filter_map(Value::as_str).any(|each| each.trim() == FUNCTIONS),
        Value::String(all) => all.split(',').any(|each| each.trim() == FUNCTIONS),
        _ => false,
    };
    let color = |rule: &Value| rule["settings"]["foreground"].as_str().is_some_and(|color| !color.is_empty());
    // as VS Code: the last rule of a scope wins
    rules.as_array()?.iter().rev().find(|rule| named(&rule["scope"]) && color(rule)).map(|rule| &rule["settings"]["foreground"])
}

fn vividness(color: Rgb) -> u8 {
    let [_, parts @ ..] = color.packed().to_be_bytes();
    parts.iter().max().unwrap_or(&0) - parts.iter().min().unwrap_or(&0)
}

fn named_after(file: &str) -> &str {
    let cut = |text: &str, end: &str| text.len().checked_sub(end.len()).filter(|at| text.get(*at..).is_some_and(|last| last.eq_ignore_ascii_case(end)));
    let Some(at) = cut(file, ".json").or_else(|| cut(file, ".jsonc")) else { return file };
    let name = &file[..at];
    cut(name, "-color-theme").map_or(name, |at| &name[..at])
}

/// The style a theme gives, and its name. None when `text` is no theme of VS Code.
pub fn read(text: &str, file: &str) -> Option<(String, CustomStyle)> {
    let raw: Value = serde_json::from_str(&plain_json(text)).ok()?;
    let colors = raw.get("colors")?.as_object()?;
    let surface = color_of(colors.get("editor.background")?, Rgb::BLACK)?;
    let light = surface.luminance() > LIGHT_FROM;
    let first = |keys: &[&str], fits: &dyn Fn(Rgb) -> bool| keys.iter().filter_map(|key| color_of(colors.get(*key)?, surface)).find(|color| fits(*color));
    let readable = |color: Rgb| color.contrast(surface) >= READABLE_MUTED;
    let ink = first(&["editor.foreground", "foreground"], &readable).unwrap_or(Rgb::hex(if light { 0x18_18_1b } else { 0xec_ee_f2 }));
    let bg = first(&["activityBar.background", "sideBar.background", "titleBar.activeBackground"], &|color| color != surface);
    let accents = ["button.background", "activityBarBadge.background", "focusBorder", "textLink.foreground"];
    let clear = |color: Rgb| color.contrast(surface) >= CLEAR_ACCENT;
    let signature = function_color(&raw["tokenColors"]).and_then(|color| color_of(color, surface)).filter(|color| clear(*color));
    let accent = first(&accents, &clear).or(signature).or_else(|| first(&accents, &|color| color.contrast(surface) >= VISIBLE_ACCENT));
    let grey = ink.mix(surface, 0.4);
    let muted = first(&["descriptionForeground", "tab.inactiveForeground"], &readable).unwrap_or(grey);
    let muted = if vividness(muted) > QUIET_MUTED { muted.mix(grey, 0.5) } else { muted };
    let said = |color: Rgb| format!("#{:06x}", color.packed());
    let given = raw["name"].as_str().filter(|name| !name.is_empty()).unwrap_or_else(|| named_after(file));
    let name = Some(style_name(given)).filter(|name| !name.is_empty()).unwrap_or_else(|| file.chars().take(30).collect());
    let style = CustomStyle {
        bg: said(bg.unwrap_or_else(|| surface.mix(Rgb::BLACK, if light { 0.05 } else { 0.35 }))),
        surface: said(surface),
        border: said(surface.mix(ink, 0.12)),
        text: said(ink),
        muted: said(muted),
        accent: said(accent.unwrap_or(ink)),
        ..CustomStyle::default()
    };
    Some((name, style))
}
