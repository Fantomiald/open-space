//! The logos of the tools (`shared/tool-logos.ts`, `src/lib/tool-mark.ts`, `ToolLogo.tsx`, `ModLogo.tsx`). A logo is
//! written as the name of one the program holds (`assets/tools`), or as the picture the user chose (a `data:` address).

use std::collections::BTreeMap;

use rune::{Color, El, Icon, Shadow, SurfaceFit, el, icon};

use super::{picture, sized};
use crate::theme::{Theme, sizes};

/// A logo the program holds.
struct Logo {
    name: &'static str,
    shape: &'static Icon,
    /// the colour of its mention, when it has one of its own
    tint: Option<u32>,
    /// drawn in the colour of the text, whatever its file names
    one_color: bool,
}

macro_rules! svg {
    ($name:literal) => {{
        static SHAPE: Icon = Icon::svg($name, include_str!(concat!("../../assets/tools/", $name, ".svg")));
        &SHAPE
    }};
}

macro_rules! logos {
    ($($name:literal $tint:tt $one_color:literal;)*) => {
        &[$(Logo { name: $name, shape: svg!($name), tint: logos!(@ $tint), one_color: $one_color }),*]
    };
    (@ none) => { None };
    (@ $tint:literal) => { Some($tint) };
}

/// The tools', in the order of the page.
static TOOLS: &[Logo] = logos! {
    "airtable" 0xfcb400 false;
    "atlassian" 0x5b9bff false;
    "cloudflare" 0xf6a04d false;
    "figma" 0xff8a65 false;
    "github" none true;
    "gitlab" 0xfc7a3c false;
    "linear" 0x7c86f0 true;
    "notion" none false;
    "posthog" 0xf9bd2b false;
    "sentry" 0xb07cf5 true;
    "stripe" 0x8f89ff false;
    "supabase" 0x3ecf8e false;
    "vercel" none true;
    "algolia" 0x003dff false;
    "amplitude" 0x377fc1 false;
    "appium" 0xee376d false;
    "asana" 0xf06a6a false;
    "bitbucket" 0x0052cc false;
    "brave" 0xfb542b false;
    "circleci" none true;
    "clickup" 0x7b68ee false;
    "datadog" none true;
    "discord" 0x5865f2 false;
    "docker" 0x6172ff false;
    "elasticsearch" none true;
    "expo" none true;
    "firebase" 0xdd2c00 false;
    "gmail" 0xea4335 false;
    "googleanalytics" 0xe37400 false;
    "googlecalendar" 0x4285f4 false;
    "googlechrome" 0x4285f4 false;
    "googledrive" 0x4285f4 false;
    "googletagmanager" 0x246fdb false;
    "grafana" 0xf46800 false;
    "growthbook" 0x029dd1 false;
    "hubspot" 0xff7a59 false;
    "huggingface" 0xffd21e false;
    "intercom" 0x6a_fd_ef false;
    "jenkins" 0xd24939 false;
    "kubernetes" 0x326ce5 false;
    "miro" none true;
    "mixpanel" 0x7856ff false;
    "mongodb" 0x47a248 false;
    "mysql" 0x4479a1 false;
    "n8n" 0xff91ac false;
    "neon" 0x34d59a false;
    "netlify" none true;
    "obsidian" 0x7c3aed false;
    "paypal" none true;
    "perplexity" 0x1fb8cd false;
    "playwright" 0x2ead33 false;
    "postgresql" 0x4169e1 false;
    "prisma" none true;
    "puppeteer" 0x40b5a4 false;
    "railway" none true;
    "redis" 0xff4438 false;
    "resend" none true;
    "revenuecat" 0xf2545b false;
    "sanity" none true;
    "scrapegraph" 0xa87ff8 false;
    "shopify" 0x7ab55c false;
    "slack" 0xe01e5a false;
    "snowflake" 0x29b5e8 false;
    "sonarqube" 0x499cd2 false;
    "telegram" 0x26a5e4 false;
    "todoist" 0xe44332 false;
    "trello" 0x0052cc false;
    "webflow" 0x146ef5 false;
    "wordpress" 0x21759b false;
    "zapier" 0xff4f00 false;
};

/// What a mention names that is no tool. A server without a logo has the last one: the plain mark.
static OTHERS: &[Logo] = logos! {
    "file" none true;
    "folder" none true;
    "server" none true;
};
const PLAIN: usize = 2;

/// Wider than high: more room in a tile.
const WIDE: [&str; 3] = ["stripe", "cloudflare", "posthog"];

/// The names of the tools' logos, in the order of the page.
pub fn names() -> impl Iterator<Item = &'static str> {
    TOOLS.iter().map(|logo| logo.name)
}

fn found(name: &str) -> Option<&'static Logo> {
    TOOLS.iter().chain(OTHERS).find(|logo| logo.name == name)
}

fn named(word: &str) -> Option<&'static str> {
    let name = match word {
        "jira" | "confluence" => "atlassian",
        "sonar" | "sonarcloud" => "sonarqube",
        "postgres" => "postgresql",
        "mongo" => "mongodb",
        "gtm" => "googletagmanager",
        _ => word,
    };
    names().find(|each| *each == name)
}

/// `revenuecat` for `https://mcp.revenuecat.ai/mcp`.
fn site_of(address: &str) -> Option<String> {
    let host = address.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?;
    host.rsplit('.').nth(1).map(str::to_ascii_lowercase)
}

/// The logo of a server the user added, by its address's site, else by its name (`revenuecat`, `my-growthbook-mcp`).
pub fn known_logo(name: &str, address: Option<&str>) -> Option<&'static str> {
    let name = name.to_lowercase();
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit()).collect();
    let site = address.and_then(site_of).and_then(|site| named(&site));
    site.or_else(|| named(&words.concat())).or_else(|| words.iter().find_map(|word| named(word)))
}

/// Whether it is a picture the user chose: a PNG, small enough to be kept in the preferences.
pub fn is_logo_picture(logo: &str) -> bool {
    const MOST: usize = 60_000;
    let Some(data) = logo.strip_prefix(picture::PREFIX).filter(|_| logo.len() <= MOST) else { return false };
    let letters = data.strip_suffix("==").or_else(|| data.strip_suffix('=')).unwrap_or(data);
    !letters.is_empty() && letters.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
}

/// The logo a tool shows: its own in the catalogue, else the picture chosen for a server of this `name`, else the one
/// recognised.
pub fn logo_of<'a>(name: &str, tool: Option<&'a str>, recognised: Option<&'a str>, chosen: &'a BTreeMap<String, String>) -> Option<&'a str> {
    tool.or_else(|| chosen.get(name).map(String::as_str)).or(recognised)
}

/// The colour of a tool's mention; none for the one of muted text.
pub fn tint(logo: &str) -> Option<Color> {
    found(logo)?.tint.map(Color::srgb)
}

/// Whether a tile gives this logo more width.
fn wide(logo: &str) -> bool {
    WIDE.contains(&logo)
}

/// The drawing of a logo, and whether it takes the colour of the text; the plain mark for one the program does not know.
fn look(logo: &str, small: bool) -> (&'static Icon, bool) {
    let logo = found(logo).unwrap_or(&OTHERS[PLAIN]);
    (if small && logo.name == "stripe" { svg!("stripe-small") } else { logo.shape }, logo.one_color)
}

/// A logo `size` points across, in `ink` when it is of one colour. One the program does not know, or a picture that
/// cannot be read, is the plain mark. `small`: beside text or in the place of an icon, where a word is not readable.
pub fn tool_mark(logo: &str, size: f32, small: bool, ink: Color) -> El {
    if is_logo_picture(logo)
        && let Some(pixels) = picture::pixels(logo)
    {
        return el().size(size, size).pixels_fit(&pixels, SurfaceFit::Fit).a11y_hidden();
    }
    let (shape, one_color) = look(logo, small);
    let mark = icon(shape, size).a11y_hidden();
    if one_color { mark.icon_one_color().color(ink) } else { mark }
}

/// How large a tile is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tile {
    #[default]
    Normal,
    Large,
}

/// What a tile holds: a logo, or an icon when there is none.
fn tile(logo: Option<&str>, or: impl FnOnce() -> El, size: Tile, theme: &Theme) -> El {
    let c = &theme.colors;
    let (side, radius, mark, larger) = match size {
        Tile::Normal => (40.0, sizes::RADIUS_MD, 20.0, 28.0),
        Tile::Large => (48.0, sizes::RADIUS_LG, 26.0, 34.0),
    };
    let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
    let ground = [(0.0, c.node.mix(c.text, 0.04)), (1.0, c.node)];
    let tile = el().size(side, side).center().radius(radius).linear_gradient(std::f32::consts::PI, ground);
    let tile = tile.box_shadow(edge).box_shadow(Shadow { y: 1.0, spread: 0.0, ..edge });
    let held = match logo {
        Some(logo) => tool_mark(logo, if wide(logo) { larger } else { mark }, false, c.text),
        None => sized(or(), 18.0).color(c.text_secondary),
    };
    tile.child(held).a11y_hidden()
}

/// A tool's tile. Without a logo, the terminal for a server that runs on this computer (`local`), else the plug.
pub fn tool_logo(logo: Option<&str>, local: bool, size: Tile, theme: &Theme) -> El {
    tile(logo, if local { super::terminal } else { super::mcp }, size, theme)
}

/// The logo of a mod Atrium makes, by its id in the catalogue.
fn official_logo(id: &str) -> Option<&'static str> {
    match id {
        "jira" => Some("atlassian"),
        "linear" => Some("linear"),
        "sentry" => Some("sentry"),
        _ => None,
    }
}

/// Whether a mod of the catalogue has a logo no other can take the place of.
pub fn has_logo(official: Option<&str>) -> bool {
    official.and_then(official_logo).is_some()
}

/// The logo a mod wears, if the program can draw it: its own in the catalogue, else the one the user `chose`.
fn worn<'a>(official: Option<&str>, chose: Option<&'a str>) -> Option<&'a str> {
    let chose = chose.filter(|logo| if is_logo_picture(logo) { picture::pixels(logo).is_some() } else { found(logo).is_some() });
    official.and_then(official_logo).or(chose)
}

/// A mod's tile: its logo, else the picture it wears (`icon`, of `MOD_ICONS`).
pub fn mod_logo(official: Option<&str>, icon: &str, chosen: Option<&str>, theme: &Theme) -> El {
    tile(worn(official, chosen), || super::mod_icon(icon), Tile::Normal, theme)
}

/// A mod's logo or picture in the place of an icon, `size` points.
pub fn mod_mark(official: Option<&str>, icon: &str, chosen: Option<&str>, size: f32, ink: Color) -> El {
    match worn(official, chosen) {
        Some(logo) => tool_mark(logo, size, true, ink),
        None => sized(super::mod_icon(icon), size).color(ink),
    }
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
