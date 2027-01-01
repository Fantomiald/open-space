use rune::text::icon::icon_coverage;

use super::*;

const PICTURE: &str = "data:image/png;base64,iVBORw0KGgo=";

fn chosen(name: &str) -> BTreeMap<String, String> {
    BTreeMap::from([(name.to_owned(), PICTURE.to_owned())])
}

/// The same lines, their colours written another way: in a style or as `rgb(..)` there, which Rune does not read, and
/// one step of green away for `chroma` and `intercom`.
const REWRITTEN: [&str; 5] = ["amplitude", "chroma", "growthbook", "intercom", "sonarqube"];

fn lines(svg: &str) -> impl Iterator<Item = &str> {
    svg.split(" d=\"").skip(1).filter_map(|rest| rest.split('"').next())
}

/// recognises a server by its address or its name
#[test]
fn a_server_is_recognised_by_its_address_or_its_name() {
    assert_eq!(known_logo("rc", Some("https://mcp.revenuecat.ai/mcp")), Some("revenuecat"));
    assert_eq!(known_logo("growthbook", None), Some("growthbook"));
    assert_eq!(known_logo("appium-mcp", None), Some("appium"));
    assert_eq!(known_logo("google-analytics", None), Some("googleanalytics"));
    assert_eq!(known_logo("constructor", Some("not an address")), None);
    assert_eq!(known_logo("my-db", Some("http://127.0.0.1:3000/mcp")), None);
    // the address first, whatever it carries
    assert_eq!(known_logo("slack", Some("https://me:key@MCP.Linear.app:443?x=a.stripe.com")), Some("linear"));
    assert_eq!(known_logo("Jira Cloud", Some("https://localhost/")), Some("atlassian"));
    assert_eq!(known_logo("context7", None), Some("context7"));
    assert_eq!(known_logo("meta-ads", None), Some("meta"));
    assert_eq!(known_logo("work-google-drive", None), Some("googledrive"));
    assert_eq!(known_logo("ads", Some("https://mcp.facebook.com/ads")), Some("facebook"));
}

/// takes an everyday word for a tool only when nothing else names the server
#[test]
fn an_everyday_word_is_a_tool_only_when_nothing_else_names_the_server() {
    assert_eq!(known_logo("mcp-server-git", None), Some("git"));
    assert_eq!(known_logo("make", None), Some("make"));
    assert_eq!(known_logo("video-render", None), None);
    assert_eq!(known_logo("team", Some("https://mcp.monday.com/mcp")), Some("monday"));
}

/// does not take the host of a server for the tool
#[test]
fn the_host_of_a_server_is_not_the_tool() {
    assert_eq!(known_logo("invoices", Some("https://invoices.vercel.app/mcp")), None);
    assert_eq!(known_logo("my-stripe", Some("https://abc.supabase.co/functions/v1/mcp")), Some("stripe"));
}

/// shows the logo recognised, and the picture chosen for a server without one
#[test]
fn the_logo_recognised_comes_before_the_picture_chosen() {
    let (none, rc, intranet, linear) = (BTreeMap::new(), chosen("rc"), chosen("intranet"), chosen("linear"));
    assert_eq!(logo_of("rc", None, Some("revenuecat"), &none), Some("revenuecat"));
    assert_eq!(logo_of("rc", None, Some("revenuecat"), &rc), Some("revenuecat"));
    assert_eq!(logo_of("intranet", None, None, &intranet), Some(PICTURE));
    assert_eq!(logo_of("constructor", None, None, &none), None);
    assert_eq!(logo_of("linear", Some("linear"), None, &linear), Some("linear"));
}

/// takes nothing but a small PNG
#[test]
fn only_a_small_png_is_a_picture() {
    assert!(is_logo_picture(PICTURE));
    let large = format!("data:image/png;base64,{}", "A".repeat(60_000));
    for bad in [
        "https://example.com/a.png",
        "data:image/svg+xml;base64,AAAA",
        "data:image/png;base64,iVBORw0KGgo=\"); x",
        &large,
        "data:image/png;base64,",
        "data:image/png;base64,A===",
        "",
    ] {
        assert!(!is_logo_picture(bad), "{bad:.60}");
    }
}

/// ships each one, without a script nor an outside address
#[test]
fn every_logo_of_the_page_is_here_as_it_is_there() {
    let source = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/tool-logos.ts"));
    let table = source.split_once("TOOL_LOGOS").and_then(|(_, rest)| rest.split_once("\n};")).expect("the logos").0;
    let table = table.split_once("= {").expect("the logos").1;
    let listed: Vec<(&str, &str)> = table.split([',', '\n']).filter_map(|one| one.trim().split_once(": ")).map(|(name, tint)| (name.trim_matches('\''), tint)).collect();
    assert_eq!(names().collect::<Vec<_>>(), listed.iter().map(|(name, _)| *name).collect::<Vec<_>>());
    let marks = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/lib/tool-mark.ts"));
    let painted = marks.split_once("PAINTED = [").and_then(|(_, rest)| rest.split_once("];")).expect("the painted ones").0;
    let painted: Vec<&str> = painted.split('\'').skip(1).step_by(2).collect();
    for (name, tint) in listed {
        let logo = found(name).expect(name);
        assert_eq!(logo.tint.map_or("no colour".into(), |tint| format!("'#{tint:06x}'")), if tint.contains('#') { tint } else { "no colour" }, "{name}");
        assert_eq!(logo.one_color, tint == "null" || painted.contains(&name), "{name}");
    }
    let wider = marks.split_once("WIDE = new Set([").and_then(|(_, rest)| rest.split_once("])")).expect("the wide ones").0;
    assert_eq!(WIDE.to_vec(), wider.split('\'').skip(1).step_by(2).collect::<Vec<_>>());
    let mut seen = 0;
    for file in std::fs::read_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("public/tools")).expect("the logos") {
        let file = file.expect("a logo").path();
        let name = file.file_stem().expect("a name").to_string_lossy().into_owned();
        let shape = if name == "stripe-small" { svg!("stripe-small") } else { found(&name).expect(&name).shape };
        let there = std::fs::read_to_string(&file).expect("a logo");
        if REWRITTEN.contains(&name.as_str()) {
            assert!(lines(shape.body).all(|line| there.contains(line)) && lines(shape.body).count() > 0, "{name}");
        } else {
            assert_eq!(shape.body, there, "{name}");
        }
        // Rune draws a file whose colours it does not read in the colour of the text
        assert!(look(&name, false).1 || shape.body.contains("=\"#"), "{name}: no colour Rune reads");
        assert!(["<script", "<text", "href=\"http", " onload"].iter().all(|bad| !shape.body.contains(bad)), "{name}");
        let drawn = icon_coverage(shape, 64);
        let ink = drawn.iter().map(|&dot| f32::from(dot) / 255.0).sum::<f32>() / drawn.len() as f32;
        // a square is a drawing when another colour is on it
        let on_a_square = !look(&name, false).1 && shape.body.matches("=\"#").count() > 1;
        assert!(ink > 0.03 && (ink < 0.99 || on_a_square), "{name}: {ink} of its square");
        seen += 1;
    }
    assert_eq!(seen, names().count() + OTHERS.len() + 1);
}

#[test]
fn a_logo_not_known_is_the_plain_mark_and_a_mod_keeps_its_icon() {
    for unknown in ["constructor", "", "../../secret", PICTURE] {
        assert_eq!((look(unknown, false).0.name, look(unknown, false).1), ("server", true), "{unknown}");
        assert_eq!(worn(None, Some(unknown)), None, "{unknown}");
    }
    assert_eq!((look("slack", true).0.name, look("slack", true).1), ("slack", false));
    assert_eq!((look("stripe", false).0.name, look("stripe", true).0.name), ("stripe", "stripe-small"));
    assert_eq!(worn(Some("jira"), Some("slack")), Some("atlassian"));
    assert_eq!(worn(Some("weather"), Some("slack")), Some("slack"));
    assert_eq!((has_logo(Some("sentry")), has_logo(Some("weather")), has_logo(None)), (true, false, false));
}
