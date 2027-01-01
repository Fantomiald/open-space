//! The theme against the page: its style sheets are read, and its own code (run by Node) says what each style gives.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::process::Command;

use rune::tok::Family;
use rune::{AppSpec, Color, Cx, El, Env, Runtime, Shadow, col, el, text};
use serde_json::{Value, json};
use snowkite_core::net::link::News;

use super::style::{Rgb, Style, built_in, built_ins};
use snowkite_core::protocol::SavedTag;

use super::{Choice, Colors, Look, Theme, sizes, tags, terminal};
use crate::Snowkite;
use crate::testing::{Window, nowhere};

fn root() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(path: &str) -> String {
    std::fs::read_to_string(root().join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// What the page's own code answers: `script` prints JSON, with `given` as its argument.
fn page(script: &str, given: &Value) -> Value {
    let done = Command::new("node").current_dir(root()).args(["--input-type=module", "-e", script, &given.to_string()]).output().expect("Node runs the page's code");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).expect("JSON")
}

/// Styles nobody should make, but can.
fn odd_styles() -> [(&'static str, Value); 3] {
    [
        ("unreadable", json!({ "bg": "#101014", "surface": "#1a1b26", "border": "#20212c", "text": "#3a3b46", "muted": "#24252f", "accent": "#30314a" })),
        ("paper", json!({ "bg": "#f3efe6", "surface": "#fbf8f1", "border": "#e3dccb", "text": "#5a5246", "muted": "#d8d0bf", "accent": "#b4532a" })),
        (
            "neon",
            json!({ "bg": "#000000", "surface": "#05000a", "border": "#ff00ff", "text": "#00ffcc", "muted": "#002233", "accent": "#ff00ff", "more": { "permission": "#331100", "reply": "#003300" } }),
        ),
    ]
}

/// Every built-in style, then the odd ones.
fn every_theme() -> Vec<(String, Theme)> {
    let odd = odd_styles().map(|(name, raw)| (name.to_owned(), Theme::of("custom", &Style::parse(&raw).expect(name))));
    built_ins().map(|name| (name.to_owned(), Theme::of(name, &built_in(name).expect(name)))).chain(odd).collect()
}

// ---- reading CSS

/// The custom properties a style sheet gives in the first block opened by `selector`.
fn declared(css: &str, selector: &str) -> BTreeMap<String, String> {
    let mut plain = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        plain.push_str(&rest[..at]);
        rest = rest[at..].split_once("*/").expect("a closed comment").1;
    }
    plain.push_str(rest);
    let block = plain.split_once(selector).unwrap_or_else(|| panic!("no {selector}")).1.split_once('}').expect("a closed block").0;
    // the only semicolons inside a value are in data: addresses, whose lines hold one declaration
    block
        .lines()
        .filter_map(|line| line.trim().strip_suffix(';')?.split_once(':'))
        .filter(|(name, _)| name.starts_with("--"))
        .map(|(name, value)| (name.to_owned(), value.trim().to_owned()))
        .collect()
}

/// Puts the values in the place of every `var(--name, what else)`.
fn resolved(value: &str, tokens: &BTreeMap<String, String>) -> String {
    let Some(at) = value.find("var(") else { return value.to_owned() };
    let mut depth = 0;
    let end = value[at + 3..]
        .char_indices()
        .find_map(|(index, letter)| {
            depth += i32::from(letter == '(') - i32::from(letter == ')');
            (depth == 0).then_some(at + 3 + index)
        })
        .expect("a closed var()");
    let inside = &value[at + 4..end];
    let (name, other) = inside.split_once(',').map_or((inside, None), |(name, other)| (name, Some(other)));
    let found = tokens.get(name.trim()).cloned().or_else(|| other.map(|other| other.trim().to_owned())).unwrap_or_else(|| panic!("{name} is not declared"));
    resolved(&format!("{}{found}{}", &value[..at], &value[end + 1..]), tokens)
}

/// The three channels, and how opaque.
type Seen = ([f64; 3], f64);

fn channels(value: &str) -> [f64; 3] {
    let found: Vec<f64> = value.split_whitespace().map(|part| part.parse().unwrap_or_else(|_| panic!("{value}"))).collect();
    found.try_into().unwrap_or_else(|_| panic!("{value}"))
}

/// A resolved colour, in the forms the page's sheets use.
fn colour(value: &str) -> Seen {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix("color-mix(in srgb, ").and_then(|rest| rest.strip_suffix(')')) {
        let cut = inner.match_indices(", ").map(|(at, _)| at).find(|at| inner[..*at].matches('(').count() == inner[..*at].matches(')').count()).expect(value);
        let part = |part: &str| match part.rsplit_once(' ') {
            Some((what, share)) if share.ends_with('%') => (colour(what), share[..share.len() - 1].parse::<f64>().ok()),
            _ => (colour(part), None),
        };
        let ((from, first), (to, second)) = (part(&inner[..cut]), part(&inner[cut + 2..]));
        let share = second.unwrap_or_else(|| 100.0 - first.expect("a share")) / 100.0;
        return (std::array::from_fn(|at| from.0[at] + (to.0[at] - from.0[at]) * share), 1.0);
    }
    if let Some(inner) = value.strip_prefix("rgb(").and_then(|rest| rest.strip_suffix(')')) {
        let (rgb, alpha) = inner.split_once('/').unwrap_or((inner, "1"));
        return (channels(rgb), number(alpha));
    }
    if value == "black" {
        return ([0.0; 3], 1.0);
    }
    match value.strip_prefix('#') {
        Some(hex) => (std::array::from_fn(|at| f64::from(u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).expect(value))), 1.0),
        None => (channels(value), 1.0),
    }
}

/// A number, or the one sum the sheets make: `calc(a + b * c)`.
fn number(value: &str) -> f64 {
    let value = value.trim();
    let Some(sum) = value.strip_prefix("calc(").and_then(|rest| rest.strip_suffix(')')) else { return value.parse().unwrap_or_else(|_| panic!("{value}")) };
    let (first, product) = sum.split_once('+').expect(value);
    first.trim().parse::<f64>().expect(value) + product.split('*').map(|part| part.trim().parse::<f64>().expect(value)).product::<f64>()
}

/// A length in points (a rem is 16), or a bare number.
fn length(value: &str) -> Option<f32> {
    let (value, unit) = [("rem", 16.0), ("px", 1.0), ("ms", 0.001)].iter().find_map(|(unit, size)| Some((value.strip_suffix(unit)?, *size))).unwrap_or((value, 1.0));
    Some(value.parse::<f32>().ok()? * unit)
}

fn shadows(value: &str) -> Vec<Shadow> {
    let mut found = Vec::new();
    for one in value.split("), ") {
        let (lengths, colour_of) = one.split_once("rgb(").expect(one);
        let inset = lengths.trim_start().starts_with("inset");
        let sizes: Vec<f32> = lengths.trim_start().trim_start_matches("inset").split_whitespace().map(|size| length(size).expect(one)).collect();
        found.push(Shadow { x: sizes[0], y: sizes[1], blur: sizes[2], spread: 0.0, color: paint(colour(&format!("rgb({})", colour_of.trim_end_matches(')')))), inset });
    }
    found
}

fn paint((rgb, alpha): Seen) -> Color {
    let [r, g, b] = rgb.map(|part| part.round() as u8);
    Color::srgb_u8(r, g, b).alpha(alpha as f32)
}

fn on_screen(color: Color) -> (u32, f32) {
    (Rgb::of(color).packed(), color.a)
}

// ---- the tokens

/// Tokens with no value of their own here, each with its reason.
const LEFT_OUT: &[(&str, &str)] = &[
    ("--glass-opacity", "1 in every style: the panes are opaque, and `nav` is their colour"),
    ("--glass-surface", "--glass over --frost, which the page sets to none"),
    ("--stage-light", "nothing on the page uses it"),
    ("--piece-light", "nothing on the page uses it"),
    ("--breakpoint-narrow", "documentation of the page's media queries"),
    ("--font-ui", "a list of names: `sizes::FAMILIES`, compared below"),
    ("--font-mono", "JetBrains Mono, shipped, so that code looks the same on every system"),
    ("--float-work-fill", "a gradient: `Theme::work_fill`, compared below"),
    ("--float-nav-fill", "a gradient: `Theme::nav_fill`, compared below"),
    ("--float-side", "the floor: `Theme::side`"),
    ("--float-side-fill", "clear, but over a picture: `Look::side`"),
    ("--float-side-edge", "clear, but over a picture: `Look::side`"),
    ("--float-page-fill", "clear, but over a picture: `Look::page`"),
    ("--float-page-edge", "clear, but over a picture: `Look::page`"),
    ("--float-block", "a working card: `Theme::block`"),
    ("--easing", "a curve: `sizes::EASING`, compared below"),
];

/// Every token of the page in every style: what the style sets, else what tokens.css says.
fn tokens() -> Vec<(String, Theme, BTreeMap<String, String>)> {
    let script = "
        const { THEMES, themeVariables } = await import('./src/design/themes.ts');
        const odd = JSON.parse(process.argv[1]);
        console.log(JSON.stringify(Object.fromEntries(Object.entries({ ...THEMES, ...odd }).map(([name, style]) => [name, themeVariables(style)]))));";
    let said = page(script, &Value::Object(odd_styles().into_iter().map(|(name, raw)| (name.to_owned(), raw)).collect()));
    let mut declared_everywhere = declared(&read("src/design/tokens.css"), ":root {");
    // the shades of the panels, and the floating cards
    for (sheet, selector) in [("components.css", ".cp-app {\n  --panel: "), ("redesign-focus.css", "{\n  --float-floor: "), ("redesign-focus.css", "{\n  --float-canvas: ")] {
        let css = read(&format!("src/design/{sheet}"));
        // from its brace on, so that the first line is read too
        let at = css.find(selector).unwrap_or_else(|| panic!("no {selector}")) + selector.find('{').expect("a brace");
        declared_everywhere.extend(declared(&css[at..], "{").into_iter().filter(|(name, _)| name.starts_with("--panel") || name.starts_with("--float")));
    }
    let themes = every_theme();
    assert_eq!(said.as_object().map(serde_json::Map::len), Some(themes.len()), "the page has the same styles");
    themes
        .into_iter()
        .map(|(name, theme)| {
            let mut tokens = declared_everywhere.clone();
            for (token, value) in said[&name].as_object().unwrap_or_else(|| panic!("the page has no {name}")) {
                tokens.insert(token.clone(), value.as_str().expect("text").to_owned());
            }
            (name, theme, tokens)
        })
        .collect()
}

#[test]
fn every_token_of_the_page_has_its_value_in_every_style() {
    for (name, theme, tokens) in tokens() {
        let colours: HashMap<&str, Color> = theme.colors.named().into_iter().collect();
        let lengths: HashMap<&str, f32> = sizes::LENGTHS.iter().copied().collect();
        let shadowed: HashMap<&str, &Vec<Shadow>> = [("--shadow-raised", &theme.raised), ("--shadow-overlay", &theme.overlay), ("--glass-shadow", &theme.glass)].into();
        for (token, value) in &tokens {
            let value = resolved(value, &tokens);
            let token = token.as_str();
            if let Some(found) = colours.get(token) {
                // the chevron is a picture: the colour of its stroke
                let wanted = value.split_once("stroke='%23").map_or(value.clone(), |(_, rest)| format!("#{}", &rest[..6]));
                assert_eq!(on_screen(*found), on_screen(paint(colour(&wanted))), "{name} {token}: {value}");
            } else if let Some(found) = lengths.get(token) {
                assert_eq!(Some(*found), length(&value), "{name} {token}");
            } else if let Some(found) = shadowed.get(token) {
                assert_eq!(**found, shadows(&value), "{name} {token}");
            } else if token == "color-scheme" {
                assert_eq!(theme.light, value == "light", "{name}");
            } else if token == "--tag-depth" {
                assert_eq!(theme.light, value == "30%", "{name}");
            } else {
                assert!(LEFT_OUT.iter().any(|(left, _)| *left == token), "{name}: {token} ({value}) is nowhere in Rust");
            }
        }
        for token in colours.keys().chain(lengths.keys()) {
            assert!(tokens.contains_key(*token), "{token} is no longer a token of the page");
        }
    }
}

#[test]
fn the_fonts_and_the_curve_are_those_of_the_page() {
    let tokens = declared(&read("src/design/tokens.css"), ":root {");
    assert!(tokens["--font-ui"].starts_with("'Geist Variable'"), "{}", tokens["--font-ui"]);
    assert_eq!(sizes::FAMILIES, ("Geist", "JetBrains Mono"));
    assert_eq!(tokens["--easing"], "cubic-bezier(0.2, 0.7, 0.3, 1)");
    assert_eq!(sizes::EASING, rune::Easing::cubic(0.2, 0.7, 0.3, 1.0));
}

#[test]
fn the_cards_go_down_towards_the_floor() {
    let css = read("src/design/redesign-focus.css");
    assert!(css.contains("--float-work-fill: linear-gradient(180deg, var(--float-work), var(--theme-work-low, var(--float-work)) 70%)"));
    assert!(css.contains("--float-nav-fill: linear-gradient(180deg, var(--float-nav), var(--theme-nav-low, var(--float-nav)) 70%)"));
    let theme = Theme::default();
    let c = &theme.colors;
    assert_eq!(theme.work_fill(), [(0.0, c.work), (0.7, c.work_low)]);
    assert_eq!(theme.nav_fill(), [(0.0, c.nav), (0.7, c.nav_low)]);
    assert!(css.contains("--float-side: var(--float-floor)") && css.contains("--float-block: var(--float-work)"));
    assert_eq!((theme.side, theme.block), (c.floor, c.work));
}

#[test]
fn what_nothing_uses_is_still_unused() {
    fn walk(folder: PathBuf, all: &mut String) {
        for entry in std::fs::read_dir(folder).expect("a folder").flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                walk(path, all);
            } else if (name.ends_with(".css") || name.ends_with(".tsx") || name.ends_with(".ts")) && name != "tokens.css" {
                all.push_str(&std::fs::read_to_string(path).expect("text"));
            }
        }
    }
    let mut all = String::new();
    walk(root().join("src"), &mut all);
    for (token, _) in LEFT_OUT.iter().filter(|(_, why)| why.starts_with("nothing")) {
        assert!(!all.contains(token), "{token} is used now: give it a value");
    }
    assert!(all.contains("--frost: none"), "the panes are see-through again");
}

#[test]
fn the_second_series_of_the_github_style_is_orange() {
    assert!(read("src/design/redesign-settings.css").contains(":root[data-window-style='github'] .cp-usage { --series-1: #db6d28; }"));
    let series = |name: &str| Theme::of(name, &built_in(name).unwrap()).series()[1];
    assert_eq!((series("github"), series("nord")), (Color::srgb(0xdb6d28), Color::srgb(0xcf7428)));
}

// ---- themes.test.ts

/// Linear channels are what a relative luminance is made of.
fn contrast(a: Color, b: Color) -> f32 {
    let light = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b + 0.05;
    light(a).max(light(b)) / light(a).min(light(b))
}

fn worst(color: Color, grounds: &[Color]) -> f32 {
    grounds.iter().map(|ground| contrast(color, *ground)).fold(f32::MAX, f32::min)
}

fn paint_rgb(color: Rgb) -> Color {
    Color::srgb(color.packed())
}

/// What is laid on every surface of a style, and how much it must stand out at least.
fn readable_everywhere(name: &str) {
    let (_, Theme { colors: c, .. }) = every_theme().into_iter().find(|(each, _)| each == name).unwrap_or_else(|| panic!("no style {name}"));
    let all = [c.floor, c.nav, c.work, c.head, c.field, c.canvas, c.node];
    // a hair under the page's own floors: these luminances are 32 bits
    for (what, color, least) in [("text", c.text, 4.499), ("secondary", c.text_secondary, 4.499), ("muted", c.text_muted, 4.499), ("faint", c.text_faint, 4.499)] {
        assert!(worst(color, &all) >= least, "{name} {what}: {}", worst(color, &all));
    }
    // a row pointed at or chosen, and a badge: the colour laid over a surface, rounded as the page does
    let laid = |color: Color, share: f64, on: &[Color]| on.iter().map(|ground| paint_rgb(Rgb::of(*ground).mix(Rgb::of(color), share))).collect::<Vec<_>>();
    assert!(worst(c.text_muted, &laid(c.text, 0.11, &all)) >= 4.499, "{name} muted on a tint");
    let tones = [
        (c.permission, c.permission_soft),
        (c.reply, c.reply_soft),
        (c.working, c.working_soft),
        (c.error, c.error_soft),
        (c.idle, c.idle_soft),
        (c.peer, c.peer_soft),
        (c.compact, c.compact_soft),
    ];
    for (tone, soft) in tones {
        assert!(worst(tone, &[c.work, c.nav, c.field, soft]) >= 4.499, "{name} {tone:?}");
        assert!(worst(tone, &laid(tone, 0.16, &[c.work, c.nav, c.field, c.node])) >= 4.499, "{name} {tone:?} in a badge");
    }
    assert!(contrast(c.accent_text, c.accent) >= 3.0, "{name} accent");
    for agent in [c.codex, c.gemini, c.kimi, c.opencode, c.custom_agent, c.account_orange, c.account_green, c.account_violet, c.account_pink, c.account_teal, c.account_sand] {
        assert!(worst(agent, &[c.work, c.nav, c.field, c.node]) >= 4.499, "{name} {agent:?}");
    }
}

#[test]
fn every_style_stays_readable() {
    for (name, _) in every_theme() {
        readable_everywhere(&name);
    }
}

/// cover every agent of the registry, apart from the state tones
#[test]
fn the_agents_have_colours_of_their_own() {
    let agents = page("const { BUILT_IN_CLIS } = await import('./shared/providers.ts'); console.log(JSON.stringify(BUILT_IN_CLIS));", &json!(null));
    assert_eq!(agents, json!(["codex", "gemini", "kimi", "opencode"]), "an agent was added: give it a colour in Colors");
    let c = Theme::default().colors;
    let tones = [c.permission, c.reply, c.working, c.error, c.idle, c.peer, c.compact];
    assert!([c.codex, c.gemini, c.kimi, c.opencode, c.custom_agent].iter().all(|agent| !tones.contains(agent)));
}

/// is light, with dark ink and soft shadows
#[test]
fn the_light_style_is_light() {
    let theme = Theme::of("light", &built_in("light").unwrap());
    assert!(theme.light);
    assert_eq!(theme.colors.text, Color::srgb(0x18181b));
    assert_ne!(theme.colors.floor, Color::WHITE);
    assert!(theme.raised.iter().all(|shadow| shadow.color.a < 0.1));
}

fn surfaces(c: &Colors) -> [Color; 8] {
    [c.floor, c.nav, c.work, c.head, c.field, c.canvas, c.node, c.border]
}

/// moves every surface with its fields
#[test]
fn a_custom_style_moves_every_surface() {
    let before = Theme::default().colors;
    let mut style = built_in("classic").unwrap();
    (style.bg, style.surface, style.border) = (Rgb::hex(0x202040), Rgb::hex(0x303060), Rgb::hex(0x505090));
    let after = Theme::of("custom", &style).colors;
    for (at, (before, after)) in surfaces(&before).iter().zip(surfaces(&after)).enumerate() {
        assert_ne!(*before, after, "{at}");
    }
}

/// keeps the theme it was made from for the colours it does not set
#[test]
fn a_changed_style_keeps_the_rest_of_its_theme() {
    let mut raw = json!({ "bg": "#000000", "surface": "#2e3440", "border": "#3e4555", "text": "#eceff4", "muted": "#9aa5b8", "accent": "#88c0d0" });
    let said = |raw: &Value| Choice::read(&json!({ "windowStyle": "nord", "styleOverrides": { "nord": raw } })).theme().colors;
    let nord = Theme::of("nord", &built_in("nord").unwrap()).colors;
    assert_eq!(said(&raw).permission, nord.permission);
    assert_eq!(said(&raw).floor, Color::BLACK);
    raw["more"] = json!({ "permission": "#ffffff" });
    assert_eq!((said(&raw).permission, said(&raw).reply), (Color::WHITE, nord.reply));
}

// ---- custom-style.test.ts

/// keeps the six colors and the known extra ones, drops the rest
#[test]
fn a_style_is_read_with_what_is_known_of_it() {
    let base = json!({ "bg": "#000000", "surface": "#111111", "border": "#222222", "text": "#EEEEEE", "muted": "#888888", "accent": "#ff0000" });
    let with = |key: &str, value: Value| {
        let mut raw = base.clone();
        raw[key] = value;
        Style::parse(&raw)
    };
    let style = Style::parse(&base).unwrap();
    assert_eq!((style.text, style.accent, style.more.len()), (Rgb::hex(0xeeeeee), Rgb::hex(0xff0000), 0));
    let more = with("more", json!({ "floor": "#0A0A0A", "nope": "#123456", "head": "red" })).unwrap().more;
    assert_eq!(more.into_iter().collect::<Vec<_>>(), [("floor", Rgb::hex(0x0a0a0a))]);
    assert!(with("more", json!({ "head": "red" })).unwrap().more.is_empty());
    for wrong in ["red", "#12345", "#1234567", "#12345g", "#+12345", "é12345", ""] {
        assert_eq!(with("bg", json!(wrong)), None, "{wrong}");
    }
    assert_eq!(with("bg", json!(12)), None);
    assert_eq!(Style::parse(&json!([])), None);
}

// ---- window-palettes.test.ts

/// give every built-in style, each color as the page computes it, in a form any client reads
#[test]
fn the_palettes_of_the_phone_are_the_same_colours() {
    let said = page(
        "const { WINDOW_PALETTES, PALETTE_VARIABLES } = await import('./src/design/window-palettes.ts'); console.log(JSON.stringify([WINDOW_PALETTES, PALETTE_VARIABLES]));",
        &json!(null),
    );
    let palettes = said[0].as_object().unwrap();
    assert_eq!(palettes.len(), built_ins().count());
    for (name, palette) in palettes {
        let colours: HashMap<&str, Color> = Theme::of(name, &built_in(name).unwrap()).colors.named().into_iter().collect();
        for (key, color) in palette.as_object().unwrap() {
            let color = color.as_str().unwrap();
            let seen = match color.strip_prefix("rgba(").and_then(|rest| rest.strip_suffix(')')) {
                Some(inner) => {
                    let (rgb, alpha) = inner.rsplit_once(", ").unwrap();
                    (channels(&rgb.replace(',', " ")), alpha.parse().unwrap())
                }
                None => colour(color),
            };
            assert_eq!(colours[said[1][key].as_str().unwrap()], paint(seen), "{name} {key}");
        }
    }
}

/// shows a retouched style, the saved style picked, and the classic one for anything unknown
#[test]
fn what_the_user_chose_is_what_is_shown() {
    let colors = json!({ "bg": "#101010", "surface": "#202020", "border": "#303030", "text": "#f0f0f0", "muted": "#909090", "accent": "#ff8800" });
    let shown = |preferences: Value| Choice::read(&preferences).theme();
    let retouched = shown(json!({ "windowStyle": "terminal", "styleOverrides": { "terminal": colors } })).colors;
    assert_eq!((retouched.floor, retouched.accent_soft), (Color::srgb(0x101010), Color::srgb(0xff8800).alpha(0.16)));
    let saved = json!([{ "id": "other", "name": "Other", "colors": {} }, { "id": "mine", "name": "Mine", "colors": colors }]);
    assert_eq!(shown(json!({ "windowStyle": "custom", "customStyles": saved, "customStyleId": "mine" })).colors.accent, Color::srgb(0xff8800));
    assert_eq!(shown(json!({ "windowStyle": "dracula" })).colors.accent, Color::srgb(0xbd93f9));
    for lost in [
        json!({ "windowStyle": "custom", "customStyles": [], "customStyleId": "gone" }),
        json!({ "windowStyle": "custom", "customStyles": saved, "customStyleId": "other" }),
        json!({ "windowStyle": "hologram" }),
        json!({ "windowStyle": "hologram", "styleOverrides": { "hologram": colors } }),
        json!({}),
        json!(null),
    ] {
        assert_eq!(shown(lost.clone()), Theme::default(), "{lost}");
    }
    // colours that cannot be read leave the style as it is
    assert_eq!(shown(json!({ "windowStyle": "nord", "styleOverrides": { "nord": { "bg": "red" } } })), Theme::of("nord", &built_in("nord").unwrap()));
}

// ---- tag-colors.test.ts

/// a tag keeps its colour, whatever its case or spaces
#[test]
fn a_tag_keeps_its_colour() {
    assert_eq!(tags::name_hue("Pro"), tags::name_hue("pro"));
    assert_eq!(tags::name_hue(" Pro "), tags::name_hue("Pro"));
    assert_eq!(tags::color("Pro"), tags::color("PRO"));
}

/// the tags of one session never share a colour: one falling on a colour taken takes the next free one
#[test]
fn the_tags_of_a_session_are_told_apart() {
    assert_eq!(tags::name_hue("PDF"), tags::name_hue("Facturation"), "two names that fall on the same colour");
    let hues = tags::session_hues(&["Pro", "PDF", "Facturation"], &[]);
    assert_eq!(hues[..2], [tags::name_hue("Pro"), tags::name_hue("PDF")], "the first ones keep their own");
    assert_ne!(hues[2], hues[1]);
    let five: std::collections::HashSet<_> = tags::session_hues(&["Pro", "PDF", "Facturation", "urgent", "paywall"], &[]).into_iter().collect();
    assert_eq!(five.len(), 5);
    assert_eq!(tags::session_hues(&["Facturation"], &[]), [tags::name_hue("Facturation")], "alone, a tag has its own colour");
    // more tags than colours: they come back, and it ends
    let many: Vec<String> = (0..30).map(|n| format!("tag {n}")).collect();
    assert_eq!(tags::session_hues(&many, &[]).len(), 30);
}

/// a colour chosen for a saved tag wins, and the others stay away from it
#[test]
fn a_chosen_colour_wins() {
    let chosen = tags::name_hue("api");
    let saved = [SavedTag { name: "Checkout".into(), hint: String::new(), hue: u8::try_from(chosen).ok() }];
    assert_eq!(tags::hue("checkout", &saved), chosen);
    let hues = tags::session_hues(&["api", "Checkout"], &saved);
    assert_eq!(hues[1], chosen);
    assert_ne!(hues[0], hues[1]);
}

/// `tagColors` off, every tag is grey, the chosen colours too
#[test]
fn tags_are_grey_when_their_colours_are_off() {
    assert!(Theme::default().tag_colors);
    let theme = Choice::read(&json!({ "tagColors": false })).theme();
    assert_eq!(theme.tag_dot(0), theme.colors.text_faint);
    assert_eq!(theme.tag_ink(0), (theme.colors.text_secondary, theme.colors.tint_3));
    assert_eq!(theme.tag_ink(0), theme.tag_ink(6));
    assert_ne!(Theme::default().tag_ink(0), Theme::default().tag_ink(6));
}

/// tags spread over the colours
#[test]
fn tags_spread() {
    let names = ["pro", "api", "blog", "docs", "game", "hero", "levels", "checkout", "dark mode", "backups", "migration", "paywall"];
    assert!(names.map(tags::name_hue).into_iter().collect::<std::collections::HashSet<_>>().len() >= 6);
}

/// a colour under white text is darkened just enough to read, its hue kept
#[test]
fn a_colour_is_darkened_under_white() {
    let lightness = |color: Rgb| u16::from(*color.0.iter().max().unwrap()) + u16::from(*color.0.iter().min().unwrap());
    for name in ["Emma", "Sofia", "Léa", "Tom", "Inès"] {
        assert!(lightness(tags::dark_enough_for_white(tags::color(name))) < lightness(tags::color(name)), "{name}");
    }
    // already dark enough: left as it is
    assert_eq!(tags::dark_enough_for_white(Rgb::hex(0x1b1b22)), Rgb::hex(0x1b1b22));
}

#[test]
fn tags_have_the_colours_of_the_page() {
    let names = ["Pro", "PDF", "Facturation", "urgent", "Léa", "ÉTÉ", "日本語", "👩‍💻 dev", "", "  Straße ", "İstanbul"];
    let script = "
        const { tagHue, tagColor, sessionTagHues, darkEnoughForWhite } = await import('./src/design/tag-colors.ts');
        const names = JSON.parse(process.argv[1]);
        const saved = [{ name: 'pdf', hint: '', hue: 9 }, { name: 'ete', hint: '', hue: 0 }];
        console.log(JSON.stringify([names.map((name) => tagHue(name, saved)), names.map(tagColor), sessionTagHues(names, saved), names.map((name) => darkEnoughForWhite(tagColor(name)))]));";
    let hex = |color: Rgb| format!("#{:02x}{:02x}{:02x}", color.0[0], color.0[1], color.0[2]);
    let saved = [("pdf", 9), ("ete", 0)].map(|(name, hue)| SavedTag { name: name.into(), hint: String::new(), hue: Some(hue) });
    let ours = json!([
        names.map(|name| tags::hue(name, &saved)),
        names.map(|name| hex(tags::color(name))),
        tags::session_hues(&names, &saved),
        names.map(|name| hex(tags::dark_enough_for_white(tags::color(name)))),
    ]);
    assert_eq!(ours, page(script, &json!(names)));
}

#[test]
fn a_tag_dot_goes_towards_the_ink_on_a_light_style() {
    let dot = |name: &str| Theme::of(name, &built_in(name).unwrap()).tag_dot(0);
    assert_eq!(dot("nord"), Color::srgb(0xff8f8a));
    // 70 % of the tag, 30 % of #18181b
    assert_eq!(dot("light"), Color::srgb(0xba6b69));
}

// ---- terminal-palette.test.ts

/// is a translucent token laid over what is behind it
#[test]
fn a_see_through_colour_is_laid_over_another() {
    assert_eq!(Rgb::hex(0xffffff).over(0.5, Rgb::hex(0)), Rgb::hex(0x808080));
    assert_eq!(Rgb::hex(0xffffff).over(0.0, Rgb::hex(0x080b12)), Rgb::hex(0x080b12));
}

/// has the WCAG luminance, from black to white
#[test]
fn luminance_goes_from_black_to_white() {
    assert_eq!(Rgb::hex(0).luminance(), 0.0);
    assert_eq!(Rgb::hex(0xffffff).luminance(), 1.0);
    assert_eq!((Rgb::hex(0x808080).luminance() * 1000.0).round(), 216.0);
}

/// is light when dark text reads better on it, whatever shows through
#[test]
fn a_terminal_is_light_when_dark_text_reads_better_on_it() {
    let night = Rgb::hex(0x080b12);
    assert_eq!([0xffffff, 0xf0ece2, 0x080b12, 0x3c3c3c].map(|ground| terminal::is_light(Rgb::hex(ground))), [true, true, false, false]);
    assert!(terminal::is_light(Rgb::hex(0xffffff).over(0.9, night)));
    assert!(!terminal::is_light(Rgb::hex(0xffffff).over(0.1, night)));
}

fn ansi_stands_out(ground: u32, other: u32) {
    let ground = Rgb::hex(ground);
    let (made, not) = (terminal::ansi_for(ground), terminal::ansi_for(Rgb::hex(other)));
    // black is the same in both
    for hue in 1..16 {
        assert!(Rgb::hex(made[hue]).contrast(ground) > Rgb::hex(not[hue]).contrast(ground), "{hue}");
    }
}

/// on a light background stand out from it more than those made for a dark one
#[test]
fn ansi_colours_on_light() {
    ansi_stands_out(0xffffff, 0x080b12);
}

/// on a dark background stand out from it more than those made for a light one
#[test]
fn ansi_colours_on_dark() {
    ansi_stands_out(0x080b12, 0xffffff);
}

#[test]
fn a_terminal_wears_the_style() {
    let script = "
        const { ansiFor } = await import('./src/design/terminal-palette.ts');
        console.log(JSON.stringify([0, 255].map((all) => Object.values(ansiFor({ r: all, g: all, b: all, a: 1 })).map((hex) => Number.parseInt(hex.slice(1), 16)))));";
    let said = page(script, &json!(null));
    let ansi = |ground: u32| json!(terminal::ansi_for(Rgb::hex(ground)));
    assert_eq!(json!([ansi(0), ansi(0xffffff)]), said, "the same sixteen as the page");

    let nord = Theme::of("nord", &built_in("nord").unwrap());
    let (palette, c) = (&nord.terminal, &nord.colors);
    assert_eq!([palette.background, palette.foreground, palette.cursor].map(Color::srgb), [c.canvas, c.text, c.accent]);
    assert_eq!([1, 2, 3, 4, 5].map(|hue| Color::srgb(palette.ansi[hue])), [c.error, c.reply, c.permission, c.working, c.peer], "a dark style's tones");
    assert_ne!(palette.selection, palette.background);
    let light = Theme::of("light", &built_in("light").unwrap());
    assert_eq!(light.terminal.ansi, terminal::ansi_for(Rgb::hex(0xffffff)), "a light style keeps the deep ones");
}

// ---- in the windows

/// What the server sends when a setting changed.
fn settings(preferences: &Value) -> News {
    let message = json!({ "t": "preferences", "preferences": preferences, "roots": [], "onboarded": true });
    News::Message(Box::new(snowkite_core::protocol::parse(&message.to_string()).expect("a message")))
}

#[test]
fn a_saved_style_is_there_from_the_first_words_of_the_server() {
    let mut window = Window::new(nowhere().0);
    window.hears(&json!({ "t": "hello", "sessions": [], "preferences": { "windowStyle": "light" } }));
    assert_eq!(ground(&window.rt), Color::srgb(0xeeeef0));
    // a machine's settings are its own
    window.hears(&json!({ "t": "preferences", "machine": "abcd1234", "preferences": { "windowStyle": "nord" } }));
    assert_eq!(ground(&window.rt), Color::srgb(0xeeeef0));
}

fn ground(rt: &Runtime<Snowkite>) -> Color {
    rt.elements()[0].fill
}

#[test]
fn a_style_changes_in_every_window_at_once() {
    let mut window = Window::new(nowhere().0);
    window.hears(&json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A", "title": null, "state": "wait" }] }));
    window.rt.update(|_, tx| crate::screens::window::out::open("a", tx));
    window.frame();
    let grounds = |window: &mut Window| {
        // one frame each, nothing left to settle
        window.rt.frame(1.0 / 60.0);
        let main = ground(&window.rt);
        let other = window
            .rt
            .with_window("session:a", |other| {
                other.frame(1.0 / 60.0);
                ground(other)
            })
            .expect("the second window");
        (main, other)
    };
    let classic = Color::srgb(0x07080b);
    assert_eq!(grounds(&mut window), (classic, classic));

    window.rt.update(|app, tx| app.hear(settings(&json!({ "windowStyle": "light" })), tx));
    let light = Color::srgb(0xeeeef0);
    assert_eq!(grounds(&mut window), (light, light));

    // tried in the settings, before it is kept
    window.rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "windowStyle": "nord" })), tx));
    let nord = Color::srgb(0x20242c);
    assert_eq!(grounds(&mut window), (nord, nord));
}

/// The computer is dark and stays so: only the style says what is light.
#[test]
fn what_the_screens_write_stands_out_whatever_the_system_is() {
    let mut window = Window::new(nowhere().0);
    let hello = json!({ "t": "hello", "sessions": [{ "id": "a", "name": "A name", "title": null, "state": "wait" }] });
    let hello = snowkite_core::protocol::parse(&hello.to_string()).expect("a message");
    // the server stays: the line that says it is gone has a ground of its own
    window.rt.update(|app, tx| app.hear(News::Message(Box::new(hello)), tx));
    for name in ["light", "nord"] {
        window.rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "windowStyle": name })), tx));
        window.frame();
        let words: Vec<_> = window.rt.elements().into_iter().filter_map(|element| Some((element.text.filter(|text| !text.is_empty())?, element.text_color?))).collect();
        assert!(words.len() > 2, "{words:?}");
        for (words, color) in words {
            assert!(contrast(color, ground(&window.rt)) >= 3.0, "{name}: {words:?} in {color:?}");
        }
    }
}

#[test]
fn only_the_settings_change_the_look() {
    let mut window = Window::new(nowhere().0);
    let nord = Choice::read(&json!({ "windowStyle": "nord" }));
    window.rt.update(|app, tx| app.look.choose(nord.clone(), tx));
    for said in [r#"{"t":"toast","text":"\"preferences\" {\"windowStyle\":\"light\"}"}"#, r#"{"t":"preferences","#, "", r#"["preferences"]"#] {
        window.rt.update(|app, tx| snowkite_core::net::link::news(said).for_each(|one| app.hear(one, tx)));
        assert_eq!(*window.rt.state.look.choice(), nord, "{said}");
    }
    // the server gone, what is shown stays
    window.rt.update(|app, tx| app.hear(News::Gone, tx));
    window.frame();
    assert_eq!(ground(&window.rt), Color::srgb(0x20242c));
}

#[test]
fn everything_grows_by_the_steps_of_the_page() {
    let mut window = Window::new(nowhere().0);
    // what the window measures in the points it is drawn in
    let mut wide = |change: fn(&mut Look)| {
        window.rt.update(|app, _| change(&mut app.look));
        window.frame();
        window.rt.elements()[0].rect[2].round()
    };
    assert_eq!(wide(|_| ()), 1200.0);
    assert_eq!(wide(|look| look.zoom_by(2)), 1000.0);
    assert_eq!(wide(|look| look.zoom_by(-4)), 1440.0);
    assert_eq!(wide(Look::zoom_reset), 1200.0);

    let mut look = Look::default();
    look.zoom_by(i32::MAX);
    assert!((4.5..=5.0).contains(&look.zoom()), "{}", look.zoom());
    look.zoom_by(i32::MIN);
    assert!((0.25..0.3).contains(&look.zoom()), "{}", look.zoom());
}

#[test]
fn less_motion_is_asked_for_in_the_settings() {
    fn says(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        super::dress(app, cx);
        el().key(if cx.is_reduced_motion() { "still" } else { "moving" }).size(10.0, 10.0)
    }
    let (_, news) = futures::channel::mpsc::unbounded();
    let snowkite = Snowkite::new(nowhere().0, news, None, None);
    let mut rt = AppSpec::<Snowkite>::without_init("Motion", (100.0, 100.0), says).with_state(snowkite).headless_runtime((100.0, 100.0), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    assert!(rt.find("moving").is_some());
    rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "reduceMotion": true })), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("still").is_some());
}

#[test]
fn every_font_has_its_licence_beside_it() {
    let licence = include_str!("../../assets/fonts/OFL.txt");
    let (owners, terms) = licence.split_once("\n\n").expect("the owners, then the licence");
    assert_eq!(owners.lines().filter(|line| line.starts_with("Copyright")).count(), sizes::FONTS.len());
    assert!(terms.contains("SIL OPEN FONT LICENSE Version 1.1"));
}

#[test]
fn a_conversation_is_written_in_the_font_chosen() {
    let written = |font: &str| Choice::read(&json!({ "threadFont": font })).thread_text();
    assert_eq!((written("ui").family, written("ui").size, written("ui").line_height), (Family::Sans, 14.0, 21.0));
    assert_eq!((written("mono").family, written("mono").size), (Family::Mono, 13.125));
    assert_eq!([written("inter").family, written("jakarta").family], [Family::Named("Inter"), Family::Named("Plus Jakarta Sans")]);
    assert_eq!(written("comic").family, Family::Sans);
    // every choice of the page is known
    let said = page("const { THREAD_FONTS } = await import('./shared/protocol.ts'); console.log(JSON.stringify(THREAD_FONTS));", &json!(null));
    assert_eq!(said, json!(["ui", "system", "inter", "jakarta", "mono"]));
}

#[test]
fn the_font_chosen_is_the_one_drawn() {
    fn says(app: &Snowkite, _: &mut Cx<Snowkite>) -> El {
        col().child(text("Où va l’été ?").font(app.look.choice().thread_text())).child(text("Où va l’été ?").font(sizes::MARKER))
    }
    let mut spec = AppSpec::<Snowkite>::without_init("Font", (300.0, 100.0), says);
    (spec.fonts, spec.families) = (sizes::FONTS, sizes::FAMILIES);
    let (_, news) = futures::channel::mpsc::unbounded();
    let mut rt = spec.with_state(Snowkite::new(nowhere().0, news, None, None)).headless_runtime((300.0, 100.0), Env { system_dark: true, scale: 1.0 });
    let mut drawn = |font: &str| {
        rt.update(|app, tx| app.look.choose(Choice::read(&json!({ "threadFont": font })), tx));
        rt.frame(1.0 / 60.0);
        let fonts: Vec<String> = rt.elements().into_iter().filter_map(|element| element.text_style?.family).collect();
        assert_eq!((fonts.len(), fonts[1].as_str()), (2, "Kalam"));
        fonts[0].clone()
    };
    assert_eq!(["ui", "inter", "jakarta", "mono"].map(&mut drawn), ["Geist", "Inter", "Plus Jakarta Sans", "JetBrains Mono"]);
    // on Linux, one of the usual ones when it is installed
    if cfg!(any(target_os = "macos", windows)) {
        assert_ne!(drawn("system"), "Geist");
    }
}

#[test]
fn a_theme_of_vs_code_gives_the_colours_the_page_gives_it() {
    let given = json!([
        [
            "ink.json",
            "{\"name\":\"Encre du soir\",\"colors\":{\"editor.background\":\"#1b1d2a\",\"editor.foreground\":\"#d8dcec\",\"sideBar.background\":\"#12141d\",\"button.background\":\"#e0a458\"}}"
        ],
        [
            "My Paper-color-theme.json",
            "\u{feff}// by hand\n{ \"$schema\": \"vscode://x\", /* two\nlines */ \"colors\": { \"editor.background\": \"#fff\", \"editor.foreground\": \"#222\", // ink, }\n },\n}"
        ],
        ["glass.jsonc", "{\"colors\":{\"editor.background\":\"#1b1d2a\",\"focusBorder\":\"#ffffff80\",\"button.background\":\"#1b1d2b\",\"descriptionForeground\":\"#d8dcec10\"}}"],
        ["quotes.json", "{\"name\":\"A \\\"b\\\" // c, }\",\"colors\":{\"editor.background\":\"#000\"}}"],
        ["long.json", "{\"name\":\"  a   very very very very very very very long name\",\"colors\":{\"editor.background\":\"#fdf6e3\",\"foreground\":\"#657b83\"}}"],
        [
            "owl.json",
            "{\"colors\":{\"editor.background\":\"#011627\",\"editor.foreground\":\"#dadada\",\"button.background\":\"#7e57c2cc\",\"tab.inactiveForeground\":\"#568ab5\"},\"tokenColors\":[{\"scope\":[\"entity.name.function\"],\"settings\":{\"foreground\":\"#c792ea\"}},{\"scope\":\"meta, entity.name.function\",\"settings\":{\"foreground\":\"#82AAFF\"}}]}"
        ],
        ["package.json", "{\"name\":\"x\"}"],
        ["red.json", "{\"colors\":{\"editor.background\":\"red\"}}"],
        ["list.json", "[]"],
        ["empty.json", ""]
    ]);
    let script = "const { readTheme } = await import('./src/state/theme-file.ts');
        console.log(JSON.stringify(JSON.parse(process.argv[1]).map(([file, text]) => readTheme(text, file))));";
    let own: Vec<Value> = given
        .as_array()
        .expect("files")
        .iter()
        .map(|each| {
            super::files::read(each[1].as_str().expect("text"), each[0].as_str().expect("a name")).map_or(Value::Null, |(name, colors)| json!({ "name": name, "colors": colors }))
        })
        .collect();
    assert_eq!(json!(own), page(script, &given));
    assert_eq!(own.iter().filter(|each| each.is_null()).count(), 4);
}
