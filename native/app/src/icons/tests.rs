//! What the page has, read in its own files, against what is here; and what a screen reader hears of it.

use super::fibre::{fibre, fibre_line};
use super::marks::{Badge, ChatApp, MarkSize, ROBOT, agent_badge, agent_logo, agent_mark, chat_app, kind_icon, logo, snowkite};
use super::tools::{Tile, mod_logo, mod_mark, tool_logo};
use super::*;
use crate::theme::Theme;
use rune::text::icon::icon_coverage;
use rune::{AppSpec, Color, Cx, Env, el};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A file of the window itself.
fn here(file: &str) -> String {
    let file = root().join(file);
    std::fs::read_to_string(&file).unwrap_or_else(|why| panic!("{}: {why}", file.display()))
}

/// `PanelRight` is `panel-right`, `Volume2` is `volume-2`.
fn apart(name: &str, by: char) -> String {
    let mut out = String::new();
    for letter in name.chars() {
        if (letter.is_ascii_uppercase() || letter.is_ascii_digit()) && !out.is_empty() {
            out.push(by);
        }
        out.push(letter.to_ascii_lowercase());
    }
    out
}

/// The file of a Lucide icon the page imports, maybe under another name (`Map as MapShape`).
fn lucide(source: &str, name: &str) -> String {
    let renamed = source.split(',').find_map(|one| one.trim().strip_suffix(&format!(" as {name}")));
    apart(renamed.unwrap_or(name), '-')
}

/// What stands between `from` and the next `to`.
fn between<'a>(text: &'a str, from: &str, to: &str) -> &'a str {
    let rest = text.split_once(from).unwrap_or_else(|| panic!("{from:?} is not there")).1;
    rest.split_once(to).unwrap_or_else(|| panic!("{to:?} is not there")).0
}

fn quoted(list: &str) -> Vec<&str> {
    list.split('\'').skip(1).step_by(2).collect()
}

/// How much of an icon's square is drawn, out of 1.
fn ink(shape: &'static Icon) -> f32 {
    let drawn = icon_coverage(shape, 64);
    drawn.iter().map(|&dot| f32::from(dot) / 255.0).sum::<f32>() / drawn.len() as f32
}

type Drawn = fn() -> El;

/// The accessibility tree of a window that has only this.
fn tree(it: Drawn) -> String {
    let spec = AppSpec::<Drawn>::without_init("Icons", (200., 200.), |it, _: &mut Cx<Drawn>| el().size(48.0, 48.0).child(it()));
    let mut rt = spec.with_state(it).headless_runtime((200., 200.), Env { system_dark: true, scale: 1.0 });
    rt.frame(0.0);
    rt.accessibility_json().to_string()
}

fn nodes(tree: &str) -> usize {
    tree.matches("\"role\"").count()
}

#[test]
fn every_icon_of_the_page_is_here_with_the_same_shape() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/command/Icons.tsx"));
    let mut asked = 0;
    for line in source.lines() {
        let Some((name, shape)) = line.trim_start_matches("export ").strip_prefix("const ").and_then(|line| line.split_once("Icon = icon(")) else { continue };
        let (name, shape) = (apart(name, '_'), lucide(source, shape.trim_end_matches(");")));
        let found = ALL.iter().find(|(it, ..)| it.trim_start_matches("r#") == name);
        assert_eq!(found.map(|(_, file, _)| *file), Some(shape.as_str()), "{name}");
        asked += 1;
    }
    // the page's OverviewIcon took its place, though the header of a session here still draws it; the two that hide the
    // list are of the Mac's title bar, which the page does not have
    let left = ["panel_right", "fold_list", "unfold_list"];
    assert!(asked > 170 && asked + left.len() == ALL.len(), "{asked} on the page, {} here", ALL.len());
}

#[test]
fn every_icon_file_is_drawn() {
    let mut seen = 0;
    for file in std::fs::read_dir(root().join("native/app/assets/icons")).expect("the icons") {
        let file = file.expect("an icon").path();
        if file.extension().is_none_or(|end| end != "svg") {
            continue;
        }
        let body = std::fs::read_to_string(&file).expect("an icon");
        let ink = ink(Box::leak(Box::new(Icon::svg("it", body.leak()))));
        assert!(ink > 0.005 && ink < 0.95, "{}: {ink} of its square", file.display());
        seen += 1;
    }
    assert!(seen > 150, "{seen} icons");
}

#[test]
fn a_mod_and_an_account_have_the_icon_of_the_page() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/command/Icons.tsx"));
    let mods = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/mods.ts"));
    let ours = here("native/app/src/icons/mod.rs");
    let pictures = between(source, "MOD_ICONS: Record<ModIcon, () => ReactNode> = {", "};");
    let names = quoted(between(mods, "MOD_ICONS = [", "] as const"));
    assert_eq!(names.len(), 102);
    for name in names {
        let shape = pictures.split(',').find_map(|one| {
            let (key, shape) = one.trim().split_once(": icon(")?;
            (key.trim_matches('\'') == name).then(|| lucide(source, shape.trim_end_matches(')')))
        });
        let shape = format!("shape!(\"{}\")", shape.unwrap_or_else(|| panic!("{name} has no picture on the page")));
        let name = if name == "puzzle" { "_".into() } else { format!("\"{name}\"") };
        assert!(between(&ours, "pub fn mod_icon", "\n}").contains(&format!("{name} => {shape}")), "{name} is {shape}");
    }
    for name in quoted(between(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/api-accounts.ts")), "API_PROVIDERS = [", "]")) {
        assert!(name == "custom" || between(&ours, "pub fn provider_icon", "\n}").contains(&format!("\"{name}\"")), "{name}");
    }
}

#[test]
fn every_logo_of_the_page_is_drawn() {
    let mut seen = 0;
    for file in std::fs::read_dir(root().join("public/agents")).expect("the logos") {
        let file = file.expect("a logo").path();
        let id = file.file_stem().expect("a name").to_string_lossy().into_owned();
        let logo = logo(&format!("acp-{id}"));
        assert_eq!(logo.name, id, "it is not here");
        let ink = ink(logo);
        assert!(ink > 0.03 && ink < 0.95, "{id}: {ink} of its square");
        assert!(!logo.body.contains("<text"), "{id} has letters of a font, which are not drawn: see assets/agents");
        seen += 1;
    }
    assert!(seen > 30, "{seen} logos");
}

#[test]
fn an_agent_without_a_mark_has_the_robot() {
    for cli in ["custom", "acp-own-1", "acp-nobody", "acp-", "goose", ""] {
        assert_eq!(logo(cli).name, ROBOT, "{cli}");
    }
    for cli in ["claude", "codex", "gemini", "kimi", "opencode", "acp-goose"] {
        assert_ne!(logo(cli).name, ROBOT, "{cli}");
    }
}

#[test]
fn each_kind_of_agent_has_the_icon_of_the_page() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/command/AgentMark.tsx"));
    let icons = between(source, "Record<MarkKind, () => ReactNode> = {", "};");
    let ours = here("native/app/src/icons/marks.rs");
    let ours = between(&ours, "pub fn kind_icon", "\n}");
    let mut seen = 0;
    for pair in icons.split(',').filter(|pair| pair.contains(':')) {
        let (kind, icon) = pair.split_once(':').expect("a kind and its icon");
        let icon = apart(icon.trim().trim_end_matches("Icon"), '_');
        let kind = if kind.trim() == "agent" { "_".into() } else { format!("\"{}\"", kind.trim()) };
        assert!(ours.contains(&format!("{kind} => super::{icon}()")), "{kind} is {icon}");
        seen += 1;
    }
    assert_eq!(seen, quoted(between(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/state/agent-mark.ts")), "MARK_KINDS = [", "]")).len());
}

#[test]
fn a_decoration_is_silent_and_a_mark_with_a_title_is_named() {
    let empty = tree(el);
    let silent: [(&str, Drawn); 13] = [
        ("icon", plus),
        ("spinner", starting),
        ("logo", || agent_logo("acp-goose", 16.0)),
        ("robot", || agent_logo("custom", 16.0)),
        ("badge", || agent_badge("codex", 24.0, Badge::Here(Color::WHITE))),
        ("mark", || agent_mark(kind_icon("lead"), Color::WHITE, MarkSize::Md, None)),
        ("chat app", || chat_app(ChatApp::Slack, 20.0)),
        ("Snowkite", || snowkite(20.0)),
        ("tool", || tool_logo(Some("slack"), false, Tile::Large, &Theme::default())),
        ("tool without a logo", || tool_logo(None, true, Tile::Normal, &Theme::default())),
        ("mod", || mod_logo(Some("jira"), "coffee", None, Tile::Normal, &Theme::default())),
        ("mod in a menu", || mod_mark(None, "coffee", None, 16.0, Color::WHITE)),
        ("light", || el().size(40.0, 40.0).child(fibre(&[(0.0, Color::WHITE), (1.0, Color::WHITE)], 1.0, 8.0, 4.0))),
    ];
    for (what, it) in silent {
        assert_eq!(nodes(&tree(it)), nodes(&empty), "{what}");
    }
    let named = tree(|| agent_mark(kind_icon("lead"), Color::WHITE, MarkSize::Md, Some("Lead")));
    assert!(named.contains("\"Lead\"") && nodes(&named) > nodes(&empty), "{named}");
}

#[test]
fn the_line_of_light_is_gone_when_motion_is_reduced() {
    assert!(fibre_line(Color::WHITE, true).is_none());
    assert!(fibre_line(Color::WHITE, false).is_some());
}
