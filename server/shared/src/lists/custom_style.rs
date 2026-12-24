//! The styles the user made of their own colors (shared/custom-style.ts).

use std::collections::HashSet;

use serde_json::Value;

use super::js;
use crate::types::{CustomStyle, CustomStyleKey, MoreStyleKey, Record, SavedStyle};

pub const CUSTOM_STYLE_KEYS: [CustomStyleKey; 6] = {
    use CustomStyleKey::*;
    [Bg, Surface, Border, Text, Muted, Accent]
};
pub const MORE_STYLE_KEYS: [MoreStyleKey; 17] = {
    use MoreStyleKey::*;
    [Floor, Nav, Work, Head, Field, Canvas, Node, Secondary, AccentText, Focus, Permission, Reply, Working, Error, Idle, Peer, Compact]
};

pub const MAX_SAVED_STYLES: usize = 24;
pub const MAX_STYLE_NAME: usize = 30;

/// `#rrggbb`, in lower case.
fn color(value: &Value) -> Option<String> {
    let hex = value.as_str()?;
    let digits = hex.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
}

pub fn style_name(raw: &str) -> String {
    js::head(&js::squeeze(raw), MAX_STYLE_NAME)
}

pub fn parse_custom_style(raw: &Value) -> Option<CustomStyle> {
    let given = |key: CustomStyleKey| color(&raw[key.as_str()]);
    let more: Record<String> = MORE_STYLE_KEYS.iter().filter_map(|key| color(&raw["more"][key.as_str()]).map(|value| (key.as_str().to_owned(), value))).collect();
    Some(CustomStyle {
        bg: given(CustomStyleKey::Bg)?,
        surface: given(CustomStyleKey::Surface)?,
        border: given(CustomStyleKey::Border)?,
        text: given(CustomStyleKey::Text)?,
        muted: given(CustomStyleKey::Muted)?,
        accent: given(CustomStyleKey::Accent)?,
        more: (!more.is_empty()).then_some(more),
    })
}

pub fn is_style_id(value: &str) -> bool {
    js::is_id(value, 40)
}

pub fn parse_saved_styles(raw: &Value) -> Option<Vec<SavedStyle>> {
    let mut seen = HashSet::new();
    let read = |each: &Value| {
        let colors = parse_custom_style(&each["colors"])?;
        let name = style_name(each["name"].as_str().unwrap_or_default());
        let id = each["id"].as_str().filter(|id| is_style_id(id) && !name.is_empty() && seen.insert((*id).to_owned()))?;
        Some(SavedStyle { id: id.to_owned(), name, colors })
    };
    Some(raw.as_array()?.iter().take(MAX_SAVED_STYLES).filter_map(read).collect())
}

/// The colors the user changed of a built-in style, by style; those of `styles` alone.
pub fn parse_style_overrides(raw: &Value, styles: &[&str]) -> Option<Record<CustomStyle>> {
    let changed = raw.as_object()?.iter().filter(|(style, _)| styles.contains(&style.as_str()));
    Some(changed.filter_map(|(style, colors)| parse_custom_style(colors).map(|colors| (style.clone(), colors))).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn base() -> Value {
        json!({ "bg": "#000000", "surface": "#111111", "border": "#222222", "text": "#EEEEEE", "muted": "#888888", "accent": "#ff0000" })
    }

    fn with(key: &str, value: Value) -> Value {
        let mut raw = base();
        raw[key] = value;
        raw
    }

    fn parsed(raw: &Value) -> Value {
        serde_json::to_value(parse_custom_style(raw)).expect("a style")
    }

    /// keeps the six colors and the known extra ones, drops the rest
    #[test]
    fn keeps_the_six_colors_and_the_known_extra_ones() {
        assert_eq!(parsed(&base()), with("text", json!("#eeeeee")));
        assert_eq!(parsed(&with("more", json!({ "floor": "#0A0A0A", "nope": "#123456", "head": "red" })))["more"], json!({ "floor": "#0a0a0a" }));
        assert_eq!(parse_custom_style(&with("more", json!({ "head": "red" }))).and_then(|style| style.more), None);
        assert_eq!(parse_custom_style(&with("bg", json!("red"))), None);
    }

    #[test]
    fn reads_the_saved_styles_and_the_changed_ones() {
        let saved = |id: &str, name: &str| json!({ "id": id, "name": name, "colors": base() });
        let read = parse_saved_styles(&json!([saved("a", "  My   style "), saved("a", "twice"), saved("bad id", "x"), saved("b", " "), null])).expect("styles");
        assert_eq!(read.iter().map(|style| (style.id.as_str(), style.name.as_str())).collect::<Vec<_>>(), [("a", "My style")]);
        // the first of the list are read, then what is not valid left out
        let many: Vec<Value> = (0..MAX_SAVED_STYLES + 2).map(|index| if index == 0 { json!(null) } else { saved(&format!("s{index}"), "n") }).collect();
        assert_eq!(parse_saved_styles(&many.into()).map(|styles| styles.len()), Some(MAX_SAVED_STYLES - 1));
        assert_eq!(parse_saved_styles(&json!({})), None);
        let changed = parse_style_overrides(&json!({ "nord": base(), "gone": base(), "light": 1 }), &["nord", "light"]).expect("overrides");
        assert_eq!(changed.iter().map(|(style, _)| style).collect::<Vec<_>>(), ["nord"]);
        assert!(is_style_id("a-b_1") && !is_style_id(""));
    }
}
