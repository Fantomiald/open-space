//! How Snowkite looks, as an agent changes it: the window styles the user made, the pictures behind the panels, and what
//! the settings of the look take.

use serde_json::{Value, json};
use shared::lists::custom_style::{MAX_SAVED_STYLES, parse_custom_style, style_name};
use shared::lists::js;
use shared::lists::wallpapers::{MAX_WALLPAPER_NAME, MAX_WALLPAPERS, WALLPAPERS, is_own_wallpaper};
use shared::types::{Preferences, SavedStyle, SavedWallpaper, WindowStyle};

use crate::base::json::{Json, as_json};
use crate::base::random_hex;
use crate::i18n::st;
use crate::mcp::server::{ToolCall, ToolResult, failure, json_text, text};
use crate::settings::preferences::{parse_preferences, window_styles};

/// The settings of the look, whose value is refused with a word rather than left aside.
const LOOK: [&str; 10] = ["windowStyle", "customStyleId", "wallpaper", "wallpaperVersion", "panelOpacity", "aquarium", "banner", "bannerPlace", "bannerMod", "appIcon"];
/// What the panels let through once a first picture is behind them, as in the settings.
const FIRST_OPACITY: u32 = 60;

fn built_ins() -> Vec<String> {
    window_styles().iter().filter(|style| **style != WindowStyle::Custom).map(|style| style.as_str().to_owned()).collect()
}

fn own_styles(now: &Preferences) -> Vec<SavedStyle> {
    now.custom_styles.clone().unwrap_or_default()
}

fn own_wallpapers(now: &Preferences) -> Vec<SavedWallpaper> {
    now.wallpapers.clone().unwrap_or_default()
}

fn wallpaper_ids(now: &Preferences) -> Vec<String> {
    WALLPAPERS.iter().map(|id| (*id).to_owned()).chain(own_wallpapers(now).into_iter().map(|each| each.id)).collect()
}

/// What get_settings adds to the settings: the styles and the pictures there are.
pub(super) fn shown(now: &Preferences) -> Json {
    let mut shown = Json::new();
    let mut add = |key: &str, value: Value| shown.insert(key.to_owned(), value);
    if !own_styles(now).is_empty() {
        add("customStyles", json!(now.custom_styles));
    }
    if now.style_overrides.as_ref().is_some_and(|changed| changed.iter().next().is_some()) {
        add("styleOverrides", json!(now.style_overrides));
    }
    if !own_wallpapers(now).is_empty() {
        add("wallpapers", json!(now.wallpapers));
    }
    shown
}

/// Why a setting of the look cannot take the value asked.
pub(super) fn refusal(call: &ToolCall<'_>, asked: &Json) -> Option<String> {
    let mcp = &st().triggers.mcp;
    let now = call.api.settings();
    let taken = json!(parse_preferences(&Value::Object(asked.clone()), ""));
    if let Some(key) = LOOK.iter().find(|key| asked.contains_key(**key) && taken.get(**key).is_none()) {
        return Some((mcp.bad_look)(key));
    }
    let word = |key: &str| asked.get(key).and_then(Value::as_str);
    let styles = own_styles(&now);
    let named = word("customStyleId").or(now.custom_style_id.as_deref());
    let wants_own = asked.contains_key("customStyleId") || word("windowStyle") == Some("custom");
    if wants_own && !styles.iter().any(|style| Some(style.id.as_str()) == named) {
        return Some((mcp.unknown_style)(&styles.into_iter().map(|style| style.id).collect::<Vec<_>>()));
    }
    let known = wallpaper_ids(&now);
    if word("wallpaper").is_some_and(|id| !id.is_empty() && !known.iter().any(|each| each == id)) {
        return Some((mcp.unknown_wallpaper)(&known));
    }
    let mods: Vec<String> = call.api.mods().into_iter().map(|each| each.id).collect();
    let banner = word("bannerMod").filter(|id| !id.is_empty() && !mods.iter().any(|each| each == id))?;
    Some((mcp.rail_unknown)(&[banner.to_owned()], &mods))
}

/// What goes with the settings asked: a style of the user's is shown once it is named, a banner once it is chosen, and
/// the first picture behind the panels lets itself be seen.
pub(super) fn completed(now: &Preferences, mut asked: Json) -> Json {
    let named = |key: &str| asked.get(key).and_then(Value::as_str).is_some_and(|value| !value.is_empty());
    let opaque = now.panel_opacity.is_none_or(|percent| percent.0 >= 100.0);
    let mut with = Vec::new();
    if named("customStyleId") {
        with.push(("windowStyle", json!("custom")));
    }
    if named("wallpaper") && opaque {
        with.push(("panelOpacity", json!(FIRST_OPACITY)));
    }
    if named("banner") {
        with.push(("bannerMod", json!("")));
    }
    if named("banner") || named("bannerMod") {
        with.push(("aquarium", json!(true)));
    }
    for (key, value) in with {
        asked.entry(key).or_insert(value);
    }
    asked
}

fn merged_colors(before: Option<Value>, asked: &Value) -> Value {
    let mut colors = before.unwrap_or_else(|| json!({}));
    for (key, value) in as_json(asked) {
        if key == "more" {
            let mut more = as_json(&colors["more"]).clone();
            more.extend(as_json(value).clone());
            colors["more"] = Value::Object(more);
        } else {
            colors[key] = value.clone();
        }
    }
    colors
}

/// A colour that is not one is refused, never left out.
fn odd_color(colors: &Value) -> Option<String> {
    let taken = parse_custom_style(colors).map_or(Value::Null, |taken| json!(taken));
    let odd = |asked: &Value, taken: &Value, within: &str| {
        let lower = |value: &Value| value.as_str().map(str::to_ascii_lowercase);
        as_json(asked).iter().find(|(key, value)| *key != "more" && lower(value).is_none_or(|value| taken[key.as_str()] != value)).map(|(key, _)| format!("{within}{key}"))
    };
    odd(colors, &taken, "").or_else(|| odd(&colors["more"], &taken["more"], "more."))
}

pub(super) async fn save_style(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let now = call.api.settings();
    let (id, mut styles) = (call.string("id"), own_styles(&now));
    let shipped = built_ins().iter().any(|style| style == id);
    let at = styles.iter().position(|style| style.id == id);
    if !id.is_empty() && !shipped && at.is_none() {
        return Ok(failure((mcp.unknown_style)(&styles.into_iter().map(|style| style.id).chain(built_ins()).collect::<Vec<_>>())));
    }
    let changed = now.style_overrides.clone().unwrap_or_default();
    let before = if shipped { changed.get(id).map(|colors| json!(colors)) } else { at.map(|at| json!(styles[at].colors)) };
    let colors = merged_colors(before, call.arg("colors"));
    let Some(kept) = parse_custom_style(&colors) else { return Ok(failure(mcp.bad_colors)) };
    if let Some(key) = odd_color(&colors) {
        return Ok(failure((mcp.bad_look)(&key)));
    }
    let mut asked = Json::new();
    let id = if shipped {
        let mut changed = changed;
        changed.insert(id.to_owned(), kept);
        asked.insert("styleOverrides".into(), json!(changed));
        asked.insert("windowStyle".into(), json!(id));
        id.to_owned()
    } else {
        let name = style_name(call.string("name"));
        let id = if let Some(at) = at {
            styles[at].colors = kept;
            if !name.is_empty() {
                styles[at].name = name;
            }
            id.to_owned()
        } else {
            if name.is_empty() {
                return Ok(failure(mcp.no_name));
            }
            if styles.len() >= MAX_SAVED_STYLES {
                return Ok(failure((mcp.too_many_styles)(MAX_SAVED_STYLES as f64)));
            }
            let id = random_hex(4);
            styles.push(SavedStyle { id: id.clone(), name, colors: kept });
            id
        };
        asked.insert("customStyles".into(), json!(styles));
        asked.insert("customStyleId".into(), json!(id));
        asked.insert("windowStyle".into(), json!("custom"));
        id
    };
    let show = call.args.get("show").and_then(Value::as_bool).unwrap_or(true);
    if !show {
        asked.remove("windowStyle");
        asked.remove("customStyleId");
    }
    call.api.change_look(asked).await?;
    Ok(json_text(&json!({ "id": id, "shown": show })))
}

pub(super) async fn delete_style(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let now = call.api.settings();
    let (id, mut styles) = (call.string("id"), own_styles(&now));
    let mut changed = now.style_overrides.clone().unwrap_or_default();
    let mut asked = Json::new();
    if let Some(at) = styles.iter().position(|style| style.id == id) {
        styles.remove(at);
        asked.insert("customStyles".into(), json!(styles));
        if now.window_style == WindowStyle::Custom && now.custom_style_id.as_deref() == Some(id) {
            asked.insert("windowStyle".into(), json!(WindowStyle::Classic));
        }
    } else if changed.remove(id).is_some() {
        asked.insert("styleOverrides".into(), json!(changed));
    } else {
        let there = styles.into_iter().map(|style| style.id).chain(changed.iter().map(|(style, _)| style.to_owned()));
        return Ok(failure((mcp.unknown_style)(&there.collect::<Vec<_>>())));
    }
    call.api.change_look(asked).await?;
    Ok(text(mcp.look_removed))
}

pub(super) async fn add_wallpaper(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let path = call.string("path");
    let mut kept = own_wallpapers(&call.api.settings());
    if kept.len() >= MAX_WALLPAPERS {
        return Ok(failure((mcp.too_many_wallpapers)(MAX_WALLPAPERS as f64)));
    }
    let Some(id) = call.api.keep_wallpaper(path).await? else { return Ok(failure(mcp.bad_picture)) };
    let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
    let given = js::squeeze(call.string("name"));
    let name = if given.is_empty() { file.rsplit_once('.').map_or(file, |(name, _)| name).to_owned() } else { given };
    if !kept.iter().any(|each| each.id == id) {
        kept.push(SavedWallpaper { id: id.clone(), name: js::head(&name, MAX_WALLPAPER_NAME) });
    }
    let now = call.api.settings();
    let mut asked = Json::new();
    asked.insert("wallpapers".into(), json!(kept));
    let show = call.args.get("show").and_then(Value::as_bool).unwrap_or(true);
    if show {
        asked.insert("wallpaper".into(), json!(id));
        asked = completed(&now, asked);
    }
    call.api.change_look(asked).await?;
    Ok(json_text(&json!({ "id": id, "shown": show })))
}

pub(super) async fn delete_wallpaper(call: ToolCall<'_>) -> ToolResult {
    let mcp = &st().triggers.mcp;
    let now = call.api.settings();
    let (id, mut kept) = (call.string("id"), own_wallpapers(&now));
    let Some(at) = kept.iter().position(|each| each.id == id && is_own_wallpaper(id)) else {
        return Ok(failure((mcp.unknown_wallpaper)(&kept.into_iter().map(|each| each.id).collect::<Vec<_>>())));
    };
    kept.remove(at);
    let mut asked = Json::new();
    asked.insert("wallpapers".into(), json!(kept));
    if now.wallpaper.as_deref() == Some(id) {
        asked.insert("wallpaper".into(), json!(""));
    }
    call.api.change_look(asked).await?;
    Ok(text(mcp.look_removed))
}
