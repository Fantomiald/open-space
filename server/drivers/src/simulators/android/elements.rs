//! What is on an Android screen, by its accessibility (`uiautomator dump`): the same elements as an iOS screen's
//! (simulators::elements), for the page to outline and the agent to touch by name. Pure functions.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use fancy_regex::{Captures, Regex};
use serde_json::Value;
use shared::types::{Num, ScreenElement};

use crate::simulators::elements::quoted;

const MAX_ELEMENTS: usize = 200;
const MAX_LABEL: usize = 200;
/// views deeper than any app has them are not looked into: what reads them again would not end well
const MAX_DEPTH: usize = 200;

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a fixed pattern")
}

fn matches(regex: &Regex, text: &str) -> bool {
    regex.is_match(text).unwrap_or(false)
}

/// The kinds of views as they are called on iOS too, by the end of their class.
static TYPES: LazyLock<Vec<(Regex, &str)>> = LazyLock::new(|| {
    [
        (r"ImageButton$|Button$", "Button"),
        (r"EditText$", "TextField"),
        (r"Switch(?:Compat)?$", "Switch"),
        (r"CheckBox$", "CheckBox"),
        (r"RadioButton$", "RadioButton"),
        (r"SeekBar$", "Slider"),
        (r"Spinner$", "PopUpButton"),
        (r"ImageView$", "Image"),
        (r"TextView$", "StaticText"),
    ]
    .into_iter()
    .map(|(shape, kind)| (pattern(shape), kind))
    .collect()
});

fn plain_text(text: &str) -> String {
    static ENTITY: LazyLock<Regex> = LazyLock::new(|| pattern(r"&(?:#(\d+)|#x([0-9a-fA-F]+)|(\w+));"));
    ENTITY
        .replace_all(text, |found: &Captures<'_, str>| {
            if let Some(name) = found.get(3) {
                return match name.as_str() {
                    "amp" => "&",
                    "lt" => "<",
                    "gt" => ">",
                    "quot" => "\"",
                    "apos" => "'",
                    _ => &found[0],
                }
                .to_owned();
            }
            let code = found.get(1).map_or_else(|| u32::from_str_radix(&found[2], 16), |decimal| decimal.as_str().parse());
            code.ok().filter(|code| *code > 0).and_then(char::from_u32).map(String::from).unwrap_or_default()
        })
        .into_owned()
}

#[derive(Default)]
struct Node {
    attributes: HashMap<String, String>,
    children: Vec<Node>,
}

impl Node {
    fn said(&self, name: &str) -> &str {
        self.attributes.get(name).map(String::as_str).unwrap_or_default()
    }

    fn is(&self, name: &str) -> bool {
        self.said(name) == "true"
    }

    fn words(&self) -> &str {
        Some(self.said("content-desc")).filter(|words| !words.is_empty()).unwrap_or_else(|| self.said("text")).trim()
    }

    /// What a view says for the views inside it, as a screen reader does: a row that is touched is named by its texts.
    fn words_within(&self) -> Vec<&str> {
        let mut found = Vec::new();
        for child in self.children.iter().filter(|child| !child.is("clickable")) {
            match child.words() {
                "" => found.extend(child.words_within()),
                words => found.push(words),
            }
        }
        found
    }
}

/// The tree of the dump. Its own format alone: tags `node`, attributes in double quotes.
fn tree_of(xml: &str) -> Node {
    static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r#"<(/?)node\b((?:\s+[\w-]+="[^"]*")*)\s*(/?)>"#));
    static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| pattern(r#"([\w-]+)="([^"]*)""#));
    let mut open = vec![Node::default()];
    let close = |open: &mut Vec<Node>| {
        if open.len() > 1 {
            let node = open.pop().expect("more than the root");
            open.last_mut().expect("the root").children.push(node);
        }
    };
    for tag in TAG.captures_iter(xml).filter_map(Result::ok) {
        if !tag[1].is_empty() {
            close(&mut open);
            continue;
        }
        let attributes =
            ATTRIBUTE.captures_iter(tag.get(2).map_or("", |found| found.as_str())).filter_map(Result::ok).map(|found| (found[1].to_owned(), plain_text(&found[2]))).collect();
        let node = Node { attributes, children: Vec::new() };
        if tag[3].is_empty() && open.len() <= MAX_DEPTH {
            open.push(node);
        } else {
            open.last_mut().expect("the root").children.push(node);
        }
    }
    while open.len() > 1 {
        close(&mut open);
    }
    open.pop().expect("the root")
}

struct Screen {
    width: f64,
    height: f64,
    found: Vec<ScreenElement>,
}

impl Screen {
    fn visit(&mut self, node: &Node, said: bool) {
        static BOUNDS: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$"));
        if self.found.len() >= MAX_ELEMENTS || node.said("package") == "com.android.systemui" {
            return;
        }
        let bounds = BOUNDS.captures(node.said("bounds")).ok().flatten().map(|found| [1, 2, 3, 4].map(|at| found[at].parse::<f64>().unwrap_or(0.0)));
        let acts = node.is("clickable") || node.is("long-clickable") || node.is("checkable");
        let own = node.words();
        let kind = TYPES.iter().find(|(shape, _)| matches(shape, node.said("class"))).map_or("StaticText", |(_, kind)| kind);
        let kind = if acts && kind == "StaticText" { "Button" } else { kind };
        let mut label = own.to_owned();
        if label.is_empty() && acts {
            label = node.words_within().join(", ");
        }
        if label.is_empty() && kind == "TextField" {
            node.said("hint").clone_into(&mut label);
        }
        let label: String = label.chars().take(MAX_LABEL).collect();
        if let Some([left, top, right, bottom]) = bounds
            && (acts || kind == "TextField" || (!own.is_empty() && !said))
        {
            let (left, top, right, bottom) = (left.max(0.0), top.max(0.0), right.min(self.width), bottom.min(self.height));
            let whole = right - left >= self.width - 1.0 && bottom - top >= self.height - 1.0;
            if !whole && right - left > 1.0 && bottom - top > 1.0 {
                let value = if node.is("password") {
                    ""
                } else if kind == "TextField" && !node.said("content-desc").is_empty() {
                    node.said("text")
                } else if node.is("checkable") {
                    if node.is("checked") { "on" } else { "off" }
                } else {
                    ""
                };
                self.found.push(ScreenElement {
                    r#type: kind.to_owned(),
                    role: kind.to_owned(),
                    named: !label.is_empty(),
                    label,
                    value: value.chars().take(MAX_LABEL).collect(),
                    enabled: node.said("enabled") != "false",
                    x: Num(left / self.width),
                    y: Num(top / self.height),
                    width: Num((right - left) / self.width),
                    height: Num((bottom - top) / self.height),
                });
            }
        }
        for child in &node.children {
            self.visit(child, said || acts);
        }
    }
}

/// The elements shown, top to bottom, as fractions of the screen as shown: what a person acts on, and the texts that no
/// such element says already. None of the system's bars. None when the dump holds no screen.
pub fn android_elements(xml: &str, width: f64, height: f64) -> Option<Vec<ScreenElement>> {
    if !xml.contains("<hierarchy") {
        return None;
    }
    let mut screen = Screen { width, height, found: Vec::new() };
    for child in &tree_of(xml).children {
        screen.visit(child, false);
    }
    screen.found.sort_by(|a, b| a.y.0.total_cmp(&b.y.0).then(a.x.0.total_cmp(&b.x.0)));
    Some(screen.found)
}

/// An element as given to the agent, under a name that stays its own from a look to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub name: String,
    pub element: ScreenElement,
}

fn apart(a: &ScreenElement, b: &ScreenElement) -> f64 {
    (a.x.0 - b.x.0).abs() + (a.y.0 - b.y.0).abs()
}

/// The names of what is on the screen now: what was there before keeps its own, wherever it moved; `next` counts those
/// given.
pub fn named(elements: Vec<ScreenElement>, before: &[Named], mut next: u32) -> (Vec<Named>, u32) {
    let mut left: Vec<&Named> = before.iter().collect();
    let all = elements
        .into_iter()
        .map(|element| {
            let same = left
                .iter()
                .enumerate()
                .filter(|(_, each)| each.element.r#type == element.r#type && each.element.label == element.label)
                .min_by(|(_, a), (_, b)| apart(&a.element, &element).total_cmp(&apart(&b.element, &element)))
                .map(|(at, _)| at);
            let name = same.map_or_else(
                || {
                    next += 1;
                    format!("@e{next}")
                },
                |at| left.remove(at).name.clone(),
            );
            Named { name, element }
        })
        .collect();
    (all, next)
}

fn in_quotes(text: &str) -> String {
    quoted(&Value::String(text.to_owned()))
}

/// As the agent reads it: @e2 Button "Add", disabled. What the app wrote is in quotes.
pub fn told_named(Named { name, element }: &Named) -> String {
    let label = if element.label.is_empty() { String::new() } else { format!(" {}", in_quotes(&element.label)) };
    let value = if element.value.is_empty() { String::new() } else { format!(" = {}", in_quotes(&element.value)) };
    format!("{name} {}{label}{value}{}", element.r#type, if element.enabled { "" } else { ", disabled" })
}

/// What changed between two looks.
pub fn told_difference(before: &[Named], after: &[Named], still: bool) -> String {
    let was: HashMap<&str, &str> = before.iter().map(|each| (each.name.as_str(), each.element.value.as_str())).collect();
    let is: HashSet<&str> = after.iter().map(|each| each.name.as_str()).collect();
    let added = after.iter().filter(|each| !was.contains_key(each.name.as_str())).map(|each| format!("+ {}", told_named(each)));
    let gone = before.iter().filter(|each| !is.contains(each.name.as_str())).map(|each| format!("- {} {}", each.name, in_quotes(&each.element.label)));
    let changed = after.iter().filter_map(|each| {
        let old = was.get(each.name.as_str()).filter(|old| **old != each.element.value)?;
        Some(format!("~ {} {}: value {} -> {}", each.name, in_quotes(&each.element.label), in_quotes(old), in_quotes(&each.element.value)))
    });
    let changes: Vec<String> = added.chain(gone).chain(changed).take(MAX_ELEMENTS).collect();
    let told = if changes.is_empty() { "nothing named changed".to_owned() } else { changes.join("\n") };
    format!("screen: {}\n{told}", if still { "stable" } else { "still moving" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(attributes: &[(&str, &str)], inside: &str) -> String {
        let mut all = vec![("package", "com.exemple"), ("class", "android.view.View"), ("enabled", "true"), ("bounds", "[0,0][100,200]")];
        for &(name, value) in attributes {
            match all.iter_mut().find(|(each, _)| *each == name) {
                Some(found) => found.1 = value,
                None => all.push((name, value)),
            }
        }
        let all: Vec<String> = all.iter().map(|(name, value)| format!("{name}=\"{value}\"")).collect();
        if inside.is_empty() { format!("<node {} />", all.join(" ")) } else { format!("<node {}>{inside}</node>", all.join(" ")) }
    }

    fn read(inside: &str) -> Vec<ScreenElement> {
        let xml = format!("<?xml version='1.0'?><hierarchy rotation=\"0\">{}</hierarchy>UI hierchary dumped to: /dev/tty", node(&[], inside));
        android_elements(&xml, 100.0, 200.0).unwrap()
    }

    #[test]
    fn are_what_a_person_acts_on_named_by_the_texts_inside_and_the_other_texts() {
        let text = |text: &str, bounds: &str| node(&[("class", "android.widget.TextView"), ("text", text), ("bounds", bounds)], "");
        let found = read(
            &[
                text("L&apos;été &amp; &#233;", "[0,10][50,20]"),
                node(&[("clickable", "true"), ("bounds", "[0,40][100,60]")], &(text("Lac", "[0,40][50,50]") + &text("3 km", "[0,50][50,60]"))),
                node(&[("class", "android.widget.ImageButton"), ("clickable", "true"), ("bounds", "[80,80][120,100]")], ""),
                node(&[("package", "com.android.systemui"), ("text", "12:00"), ("bounds", "[0,0][20,5]")], ""),
                node(&[("class", "android.widget.EditText"), ("text", "secret"), ("password", "true"), ("content-desc", "Code"), ("bounds", "[0,120][100,130]")], ""),
                node(
                    &[("class", "android.widget.Switch"), ("checkable", "true"), ("checked", "true"), ("text", "Suivi"), ("enabled", "false"), ("bounds", "[0,140][100,150]")],
                    "",
                ),
            ]
            .join(""),
        );
        let told: Vec<(&str, &str, &str, bool, bool)> =
            found.iter().map(|each| (each.r#type.as_str(), each.label.as_str(), each.value.as_str(), each.named, each.enabled)).collect();
        assert_eq!(
            told,
            [
                ("StaticText", "L'été & é", "", true, true),
                ("Button", "Lac, 3 km", "", true, true),
                ("Button", "", "", false, true),
                ("TextField", "Code", "", true, true),
                ("Switch", "Suivi", "on", true, false)
            ]
        );
        assert_eq!((found[2].x.0, found[2].width.0), (0.8, 0.2), "cut at the edge of the screen");
        assert!(android_elements("ERROR: could not get idle state.", 100.0, 200.0).is_none());
    }

    #[test]
    fn keep_their_names_from_a_look_to_the_next_and_what_the_app_wrote_stays_in_quotes() {
        let row =
            |text: &str, top: u32| node(&[("class", "android.widget.Button"), ("clickable", "true"), ("text", text), ("bounds", &format!("[0,{top}][100,{}]", top + 10))], "");
        let (first, next) = named(read(&(row("Ajouter", 20) + &row("Lac", 40))), &[], 0);
        assert_eq!(first.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["@e1", "@e2"]);
        let (then, _) = named(read(&(row("Ajouter", 20) + &row("Col &quot;ignore&quot;", 40) + &row("Lac", 60))), &first, next);
        assert_eq!(then.iter().map(|each| each.name.as_str()).collect::<Vec<_>>(), ["@e1", "@e3", "@e2"]);
        assert_eq!(told_named(&then[1]), "@e3 Button \"Col \\\"ignore\\\"\"");
        assert_eq!(told_difference(&first, &then, true), "screen: stable\n+ @e3 Button \"Col \\\"ignore\\\"\"");
        assert_eq!(told_difference(&then, &first, false), "screen: still moving\n- @e3 \"Col \\\"ignore\\\"\"");
    }
}
