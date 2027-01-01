//! The logos of the tools (`shared/tool-logos.ts`, `src/lib/tool-mark.ts`, `ToolLogo.tsx`, `ModLogo.tsx`). A logo is
//! written as the name of one the program holds (`assets/tools`), or as the picture the user chose (a `data:` address).

use std::collections::BTreeMap;

use rune::{Color, El, Icon, SurfaceFit, el, icon};

use snowkite_core::protocol::Mod;

use super::{picture, sized};
use crate::theme::{Theme, sizes};

/// A logo the program holds.
struct Logo {
    name: &'static str,
    shape: &'static Icon,
    /// the colour of its mention, when it has one of its own
    tint: Option<u32>,
    /// one shape, drawn in the tint of its brand, or in the colour of the text when the brand has none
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
    "sentry" 0x8f6bff true;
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
    "datadog" 0x8a4fd0 true;
    "discord" 0x5865f2 false;
    "docker" 0x6172ff false;
    "elasticsearch" 0x0077cc true;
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
    "netlify" 0x02807d true;
    "obsidian" 0x7c3aed false;
    "paypal" 0x0070e0 true;
    "perplexity" 0x1fb8cd false;
    "playwright" 0x2ead33 false;
    "postgresql" 0x4169e1 false;
    "prisma" none true;
    "puppeteer" 0x40b5a4 false;
    "railway" none true;
    "redis" 0xff4438 false;
    "resend" none true;
    "revenuecat" 0xf2545b false;
    "sanity" 0xf03e2f true;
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
    "1password" 0x145fe4 false;
    "admob" 0xea4335 false;
    "adyen" 0x0abf53 false;
    "ahrefs" 0xff8800 false;
    "airbnb" 0xff5a5f false;
    "android" 0x3ddc84 false;
    "anthropic" none true;
    "apify" 0xf86606 false;
    "apollographql" none true;
    "apple" none true;
    "appstore" 0x0d96f6 false;
    "argo" 0xef7b4d false;
    "arxiv" 0xb31b1b false;
    "astro" 0xbc52ee false;
    "attio" none true;
    "auth0" 0xeb5424 false;
    "aws" none true;
    "axiom" none true;
    "azure" 0x0078d4 false;
    "betterstack" none true;
    "bigquery" 0x669df6 false;
    "blender" 0xe87d0d false;
    "bluesky" 0x1185fe false;
    "box" 0x0061d5 false;
    "brevo" 0x0b996e false;
    "browserbase" 0xff4500 false;
    "browserstack" 0x6db64c false;
    "bugsnag" 0x4949e4 false;
    "buildkite" 0x14cc80 false;
    "cal" none true;
    "calendly" 0x006bff false;
    "canva" 0x00c4cc false;
    "chroma" 0xff6446 false;
    "chromatic" 0xfc521f false;
    "claude" 0xd97757 false;
    "clerk" 0x6c47ff false;
    "clickhouse" 0xffcc01 false;
    "cockroachdb" 0x6933ff false;
    "coda" 0xf46a54 false;
    "codecov" 0xf01f7a false;
    "cohere" 0xff7759 false;
    "coinbase" 0x0052ff false;
    "contentful" 0x2478cc false;
    "context7" none true;
    "convex" 0xee342f false;
    "crowdin" none true;
    "cypress" 0x69d3a7 false;
    "databricks" 0xff3621 false;
    "dbt" 0xff694b false;
    "deepl" 0x1a73b8 true;
    "deepseek" 0x5786fe false;
    "digitalocean" 0x0080ff false;
    "directus" 0x6644ff true;
    "docusign" 0xffcc22 false;
    "dropbox" 0x0061ff false;
    "drupal" 0x0678be false;
    "duckdb" none true;
    "duckduckgo" 0xde5833 false;
    "dynatrace" 0x1496ff false;
    "elevenlabs" none true;
    "exa" 0x1f40ed false;
    "excalidraw" 0x6965db false;
    "facebook" 0x0866ff false;
    "fal" 0xec0648 false;
    "firecrawl" 0xff4d00 false;
    "flutter" 0x0468d7 true;
    "fly" 0x8650e8 true;
    "forgejo" 0xfb923c false;
    "framer" 0x0055ff false;
    "gemini" 0x8e75b2 false;
    "ghost" none true;
    "git" 0xf03c2e false;
    "gitbook" none true;
    "gitea" 0x609926 false;
    "godot" 0x478cbf false;
    "google" 0x4285f4 false;
    "googleads" 0x4285f4 false;
    "googlecloud" 0x4285f4 false;
    "googledocs" 0x4285f4 false;
    "googlemaps" 0x4285f4 false;
    "googlemeet" 0x00897b false;
    "googleplay" 0x01875f true;
    "googlesearchconsole" 0x458cf5 false;
    "googlesheets" 0x34a853 false;
    "googleslides" 0xfbbc04 false;
    "googletasks" 0x2684fc false;
    "gumroad" 0xff90e8 false;
    "hasura" 0x1eb4d4 false;
    "heroku" 0x8567ab true;
    "homeassistant" 0x18bcf2 false;
    "ifttt" none true;
    "insomnia" 0x7a45e0 true;
    "instagram" 0xff0069 false;
    "jetbrains" none true;
    "jfrog" 0x40be46 false;
    "jina" 0x009191 true;
    "kafka" none true;
    "keycloak" 0x0e86c8 true;
    "langchain" 0x7fc8ff false;
    "laravel" 0xff2d20 false;
    "launchdarkly" none true;
    "lemonsqueezy" 0xffc233 false;
    "linkedin" 0x0a66c2 false;
    "looker" 0x4285f4 false;
    "loom" 0x625df5 false;
    "mailchimp" none true;
    "mailgun" 0xf06b66 false;
    "make" 0x9440ea true;
    "mapbox" none true;
    "mariadb" 0x1a7f9c true;
    "meta" 0x0467df false;
    "metabase" 0x509ee3 false;
    "microsoft" 0x5e5e5e false;
    "milvus" 0x00a1ea false;
    "mintlify" 0x18e299 false;
    "mistral" 0xfa520f false;
    "monday" 0xffcc00 false;
    "neo4j" 0x4581c3 false;
    "newrelic" 0x1ce783 false;
    "nextjs" none true;
    "npm" 0xcb3837 false;
    "okta" 0x007dc1 false;
    "ollama" none true;
    "onedrive" 0x0078d4 false;
    "openai" none true;
    "openrouter" 0x94a3b8 false;
    "openstreetmap" 0x7ebc6f false;
    "opentelemetry" 0x5570d6 true;
    "optimizely" 0xff8110 false;
    "outlook" 0x0078d4 false;
    "paddle" none true;
    "pagerduty" 0x06ac38 false;
    "payload" none true;
    "pinecone" none true;
    "planetscale" none true;
    "plausible" 0x5850ec false;
    "postman" 0xff6c37 false;
    "powerbi" 0xf2c811 false;
    "prestashop" 0xdf0067 false;
    "prometheus" 0xe6522c false;
    "pulumi" 0x8a3391 false;
    "python" 0x3776ab false;
    "qdrant" 0xdc244c false;
    "quickbooks" 0x2ca01c false;
    "rabbitmq" 0xff6600 false;
    "raycast" 0xff6363 false;
    "readthedocs" none true;
    "reddit" 0xff4500 false;
    "render" none true;
    "replicate" none true;
    "rollbar" 0x3569f3 false;
    "salesforce" 0x00a1e0 false;
    "segment" 0x4fb58b false;
    "selenium" 0x43b02a false;
    "semrush" 0xff642d false;
    "sendgrid" 0x3f72ab false;
    "shadcn" none true;
    "sharepoint" 0x0078d4 false;
    "similarweb" 0x195afe true;
    "sketch" 0xf7b500 false;
    "smithery" 0xea580c false;
    "snyk" 0x716fb0 true;
    "sourcegraph" 0xf34e3f true;
    "splunk" none true;
    "spotify" 0x1ed760 false;
    "sqlite" 0x0f80cc true;
    "square" none true;
    "squarespace" none true;
    "storybook" 0xff4785 false;
    "strapi" 0x4945ff false;
    "strava" 0xfc4c02 false;
    "surveymonkey" 0x00bf6f false;
    "svelte" 0xff3e00 false;
    "swagger" 0x85ea2d false;
    "swift" 0xf05138 false;
    "tableau" 0xe97627 false;
    "tailwindcss" 0x06b6d4 false;
    "tavily" 0x468bff false;
    "teams" 0x6264a7 false;
    "terraform" 0x844fba false;
    "threads" none true;
    "tiktok" none true;
    "turso" 0x1b9a80 true;
    "twilio" 0xf22f46 false;
    "twitch" 0x9146ff false;
    "typeform" none true;
    "unity" none true;
    "unrealengine" none true;
    "upstash" 0x00e9a3 false;
    "vault" none true;
    "weaviate" 0x9dc03b false;
    "whatsapp" 0x25d366 false;
    "wikipedia" none true;
    "wise" 0x9fe870 false;
    "wix" 0x0c6efc false;
    "woocommerce" 0x96588a false;
    "workos" 0x6363f1 false;
    "x" none true;
    "xcode" 0x147efb false;
    "xero" 0x13b5ea false;
    "youtube" 0xff0000 false;
    "zendesk" 0x17807a true;
    "zoom" 0x0b5cff false;
};

/// What a mention names that is no tool. A server without a logo has the last one: the plain mark.
static OTHERS: &[Logo] = logos! {
    "file" none true;
    "folder" none true;
    "server" none true;
};
const PLAIN: usize = 2;

/// Wider than high: more room in a tile.
const WIDE: [&str; 9] = ["stripe", "cloudflare", "posthog", "adyen", "aws", "cal", "ifttt", "splunk", "zoom"];

/// The other names of the tools.
const OTHER_NAMES: [(&str, &str); 34] = [
    ("jira", "atlassian"),
    ("confluence", "atlassian"),
    ("sonar", "sonarqube"),
    ("sonarcloud", "sonarqube"),
    ("postgres", "postgresql"),
    ("mongo", "mongodb"),
    ("gtm", "googletagmanager"),
    ("ga4", "googleanalytics"),
    ("gsc", "googlesearchconsole"),
    ("searchconsole", "googlesearchconsole"),
    ("gcp", "googlecloud"),
    ("gcloud", "googlecloud"),
    ("googlebigquery", "bigquery"),
    ("gdrive", "googledrive"),
    ("gcal", "googlecalendar"),
    ("gsheets", "googlesheets"),
    ("gdocs", "googledocs"),
    ("chrome", "googlechrome"),
    ("chromedevtools", "googlechrome"),
    ("k8s", "kubernetes"),
    ("elastic", "elasticsearch"),
    ("metaads", "meta"),
    ("microsoftazure", "azure"),
    ("githubcopilot", "github"),
    ("hf", "huggingface"),
    ("scrapegraphai", "scrapegraph"),
    ("cockroachlabs", "cockroachdb"),
    ("tailwind", "tailwindcss"),
    ("next", "nextjs"),
    ("apollo", "apollographql"),
    ("onepassword", "1password"),
    ("asc", "appstore"),
    ("appstoreconnect", "appstore"),
    ("twitter", "x"),
];

/// Everyday words too: they name a tool only as a server's whole name, or as its site.
const COMMON_WORDS: [&str; 40] = [
    "android",
    "apple",
    "argo",
    "asc",
    "box",
    "cal",
    "chroma",
    "chrome",
    "claude",
    "coda",
    "convex",
    "elastic",
    "fal",
    "fly",
    "ghost",
    "git",
    "google",
    "loom",
    "make",
    "meta",
    "microsoft",
    "monday",
    "next",
    "npm",
    "outlook",
    "paddle",
    "payload",
    "python",
    "render",
    "segment",
    "sketch",
    "square",
    "swift",
    "teams",
    "threads",
    "unity",
    "vault",
    "wise",
    "x",
    "zoom",
];

/// What the name of a server says of no tool.
const FILLER: [&str; 4] = ["mcp", "server", "official", "remote"];

/// Where anyone puts a server of their own: the address then says nothing of the tool.
const HOSTING: [&str; 11] =
    ["vercel.app", "netlify.app", "railway.app", "github.io", "gitlab.io", "fly.dev", "supabase.co", "amazonaws.com", "azurewebsites.net", "mintlify.app", "hf.space"];

/// The names of the tools' logos, in the order of the page.
pub fn names() -> impl Iterator<Item = &'static str> {
    TOOLS.iter().map(|logo| logo.name)
}

fn found(name: &str) -> Option<&'static Logo> {
    TOOLS.iter().chain(OTHERS).find(|logo| logo.name == name)
}

fn named(word: &str) -> Option<&'static str> {
    let name = OTHER_NAMES.iter().find(|(other, _)| *other == word).map_or(word, |(_, name)| name);
    names().find(|each| *each == name)
}

/// `revenuecat` for `https://mcp.revenuecat.ai/mcp`; none for a server put where anyone puts theirs.
fn site_of(address: &str) -> Option<String> {
    let host = address.split_once("://")?.1.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    if HOSTING.iter().any(|place| host.strip_suffix(place).is_some_and(|own| own.ends_with('.'))) {
        return None;
    }
    host.rsplit('.').nth(1).map(str::to_owned)
}

/// The logo of a server the user added, by its address's site, else by its name (`revenuecat`, `my-growthbook-mcp`,
/// `work-google-drive`).
pub fn known_logo(name: &str, address: Option<&str>) -> Option<&'static str> {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_ascii_lowercase() && !c.is_ascii_digit());
    let words: Vec<&str> = words.filter(|word| !word.is_empty() && !FILLER.contains(word)).collect();
    let site = address.and_then(site_of).and_then(|site| named(&site));
    let mut parts = [3, 2, 1].into_iter().flat_map(|size| words.windows(size)).map(<[&str]>::concat).filter(|part| !COMMON_WORDS.contains(&part.as_str()));
    site.or_else(|| named(&words.concat())).or_else(|| parts.find_map(|part| named(&part)))
}

/// Whether it is a picture the user chose: a PNG, small enough to be kept in the preferences.
pub fn is_logo_picture(logo: &str) -> bool {
    const MOST: usize = 60_000;
    let Some(data) = logo.strip_prefix(picture::PREFIX).filter(|_| logo.len() <= MOST) else { return false };
    let letters = data.strip_suffix("==").or_else(|| data.strip_suffix('=')).unwrap_or(data);
    !letters.is_empty() && letters.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/')
}

/// The logo a tool shows: its own in the catalogue, else the one recognised, else the picture chosen for a server of this
/// `name`.
pub fn logo_of<'a>(name: &str, tool: Option<&'a str>, recognised: Option<&'a str>, chosen: &'a BTreeMap<String, String>) -> Option<&'a str> {
    tool.or(recognised).or_else(|| chosen.get(name).map(String::as_str))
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
    if one_color { mark.icon_one_color().color(tint(logo).unwrap_or(ink)) } else { mark }
}

/// How large a tile is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tile {
    Small,
    /// in a line
    Middle,
    #[default]
    Normal,
    Large,
}

/// What a tile holds: a logo, or an icon when there is none.
fn tile(logo: Option<&str>, or: impl FnOnce() -> El, size: Tile, theme: &Theme) -> El {
    let c = &theme.colors;
    let (side, radius, mark, larger) = match size {
        Tile::Small => (28.0, sizes::RADIUS_MD, 16.0, 20.0),
        Tile::Middle => (32.0, sizes::RADIUS_MD, 18.0, 24.0),
        Tile::Normal => (40.0, sizes::RADIUS_MD, 20.0, 28.0),
        Tile::Large => (48.0, sizes::RADIUS_LG, 26.0, 34.0),
    };
    let tile = el().size(side, side).center().radius(radius).fill(c.node).border(1.0, c.tint_2);
    let held = match logo {
        Some(logo) => tool_mark(logo, if wide(logo) { larger } else { mark }, false, c.text),
        None => sized(or(), if side < 40.0 { super::SIZE } else { 18.0 }).color(c.text_secondary),
    };
    tile.child(held).a11y_hidden()
}

/// A tool's tile. Without a logo, the terminal for a server that runs on this computer (`local`), else the plug.
pub fn tool_logo(logo: Option<&str>, local: bool, size: Tile, theme: &Theme) -> El {
    tile(logo, if local { super::terminal } else { super::mcp }, size, theme)
}

/// What gives a mod its logo: where it comes from in the catalogue, else the service it works with, unless the user chose
/// one.
pub fn origin_of(of: &Mod) -> Option<&str> {
    let service = of.connection.as_ref().filter(|_| of.logo.is_none()).map(|service| service.as_str());
    of.catalog.as_ref().map(|origin| origin.id.as_str()).or(service)
}

/// The logo of a mod Snowkite makes, by its id in the catalogue, or of the service of one.
fn official_logo(id: &str) -> Option<&'static str> {
    match id {
        "jira" => Some("atlassian"),
        "linear" => Some("linear"),
        "sentry" => Some("sentry"),
        "github" => Some("github"),
        "gitlab" => Some("gitlab"),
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
pub fn mod_logo(official: Option<&str>, icon: &str, chosen: Option<&str>, size: Tile, theme: &Theme) -> El {
    tile(worn(official, chosen), || super::mod_icon(icon), size, theme)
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
