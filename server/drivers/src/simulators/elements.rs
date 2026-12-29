//! What is on a simulator's screen, by iOS's accessibility: the elements the page outlines, and the lines the agent reads
//! to touch by name rather than by pixel. Pure functions, on what serve-sim answers.

use std::collections::HashSet;

use serde_json::Value;
use shared::types::{Num, ScreenElement, SimulatorFamily};

const MAX_ELEMENTS: usize = 200;
const MAX_LABEL: usize = 200;
/// what a person acts on: without a name, VoiceOver cannot tell what it does
const NEEDS_NAME: [&str; 14] =
    ["Button", "Image", "Link", "Cell", "TextField", "SecureTextField", "TextArea", "SearchField", "Switch", "CheckBox", "Slider", "PopUpButton", "Tab", "RadioButton"];

fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// x, y, width and height.
fn frame_of(value: &Value) -> Option<[f64; 4]> {
    Some([value["x"].as_f64()?, value["y"].as_f64()?, value["width"].as_f64()?, value["height"].as_f64()?])
}

fn short(value: &Value) -> String {
    string(value).trim().chars().take(MAX_LABEL).collect()
}

struct Screen {
    width: f64,
    height: f64,
    /// the tallest line of iOS's own status bar, in points (the time, the network, the battery), 0 where it has none
    status: f64,
}

fn visit(node: &Value, screen: &Screen, found: &mut Vec<ScreenElement>) {
    if found.len() >= MAX_ELEMENTS {
        return;
    }
    let kind = string(&node["type"]);
    let (label, text) = (short(&node["AXLabel"]), short(&node["AXValue"]));
    if let Some([x, y, width, height]) = frame_of(&node["frame"]) {
        let (left, top) = (x.max(0.0), y.max(0.0));
        let (right, bottom) = (screen.width.min(x + width), screen.height.min(y + height));
        let whole = width >= screen.width - 1.0 && height >= screen.height - 1.0;
        let status = bottom <= screen.status && !["Button", "Link"].contains(&kind);
        let named = !label.is_empty() || !text.is_empty();
        let needs_name = NEEDS_NAME.contains(&kind);
        if !whole && !status && right - left > 1.0 && bottom - top > 1.0 && (named || needs_name) {
            let role = string(&node["role_description"]);
            found.push(ScreenElement {
                r#type: kind.to_owned(),
                role: if role.is_empty() { kind } else { role }.to_owned(),
                label,
                value: text,
                named: named || !needs_name,
                enabled: node["enabled"] != false,
                x: Num(left / screen.width),
                y: Num(top / screen.height),
                width: Num((right - left) / screen.width),
                height: Num((bottom - top) / screen.height),
            });
        }
    }
    for child in node["children"].as_array().into_iter().flatten() {
        visit(child, screen, found);
    }
}

/// The elements of a tree of serve-sim's /ax, top to bottom, as fractions of the screen as shown: named, or needing a
/// name, and none of iOS's status bar. None when the tree holds no screen.
pub fn screen_elements(json: &str, family: &SimulatorFamily) -> Option<Vec<ScreenElement>> {
    let tree: Value = serde_json::from_str(json).ok()?;
    let root = &tree[0];
    let [_, _, width, height] = frame_of(&root["frame"]).filter(|[_, _, width, height]| *width > 1.0 && *height > 1.0)?;
    let status = match family {
        SimulatorFamily::Ipad => 34.0,
        _ if height > width => 60.0,
        _ => 0.0,
    };
    let mut found = Vec::new();
    for child in root["children"].as_array().into_iter().flatten() {
        visit(child, &Screen { width, height, status }, &mut found);
    }
    let mut seen = HashSet::new();
    found.retain(|each| seen.insert((each.r#type.clone(), [each.x.0, each.y.0, each.width.0, each.height.0].map(f64::to_bits))));
    found.sort_by(|a, b| a.y.0.total_cmp(&b.y.0).then(a.x.0.total_cmp(&b.x.0)));
    Some(found)
}

/// What the app wrote, for the agent to read as a name and never as anything else: in quotes, on one line, short.
pub fn quoted(value: &Value) -> String {
    let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    Value::String(text.chars().take(MAX_LABEL).collect()).to_string()
}

/// serve-sim's own words: a kind of element, a ref
fn plain(value: &Value) -> String {
    string(value).chars().filter(|c| c.is_ascii_alphanumeric() || "_@ .-".contains(*c)).take(40).collect()
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// An element as the agent reads it: @e2 Button "Add a hike", disabled.
fn told_node(node: &Value) -> String {
    let kind = Some(plain(&node["type"])).filter(|kind| !kind.is_empty()).unwrap_or_else(|| plain(&node["role"]));
    let mut told = format!("{} {kind}", plain(&node["ref"]));
    for (field, before) in [("label", " "), ("value", " = "), ("id", " id ")] {
        if !string(&node[field]).is_empty() {
            told += before;
            told += &quoted(&node[field]);
        }
    }
    if node["enabled"] == false {
        told += ", disabled";
    }
    told
}

pub fn told_elements(nodes: &Value) -> String {
    list(nodes).take(MAX_ELEMENTS).map(told_node).collect::<Vec<_>>().join("\n")
}

/// The name of what an element's label says, empty when it says none.
fn label(node: &Value) -> String {
    quoted(&Value::from(string(&node["label"])))
}

/// What was touched: button "Add".
pub fn told_target(target: &Value) -> String {
    format!("{} {}", plain(&target["role"]), label(target))
}

/// What changed on the screen since the agent last looked, once it stopped moving or not.
pub fn told_change(answer: &Value) -> String {
    let diff = &answer["diff"];
    let added = list(&diff["added"]).map(|node| format!("+ {}", told_node(node)));
    let removed = list(&diff["removed"]).map(|node| format!("- {} {}", plain(&node["ref"]), label(node)));
    let changed = list(&diff["changed"]).map(|node| {
        let fields = node["fields"].as_object().into_iter().flatten();
        let fields: Vec<String> = fields.map(|(field, both)| format!("{} {} -> {}", plain(&Value::from(field.as_str())), quoted(&both[0]), quoted(&both[1]))).collect();
        format!("~ {} {}: {}", plain(&node["ref"]), label(node), fields.join(", "))
    });
    let changes: Vec<String> = added.chain(removed).chain(changed).take(MAX_ELEMENTS).collect();
    let still = if answer["settle"]["settled"] == false { "still moving" } else { "stable" };
    let changes = if changes.is_empty() { "nothing named changed".to_owned() } else { changes.join("\n") };
    format!("screen: {still}\n{changes}")
}
