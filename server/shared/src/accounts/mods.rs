//! shared/mods.ts: small pages the user's agents write, each in a folder of OFFICE_DIR/mods (mod.json + index.html),
//! shown by the page as floating windows. Here: what a mod is, and how its manifest is read.

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use super::js;
use super::secrets::is_secret_name;
use super::tools::TOOL_LOGOS;
use crate::lists::js::once;
use crate::lists::paths::is_absolute_path;
use crate::types::{CatalogEnvNeed, CatalogMod, ModEnvNeed, ModFile, ModIcon, ModManifest, ModOrigin, ModService, Num, Translated};

/// The pictures a mod may wear in the panel and on its window.
pub const MOD_ICONS: [ModIcon; 102] = [
    ModIcon::Puzzle,
    ModIcon::Chart,
    ModIcon::Bars,
    ModIcon::Coins,
    ModIcon::Timer,
    ModIcon::List,
    ModIcon::Bell,
    ModIcon::Calendar,
    ModIcon::Star,
    ModIcon::Heart,
    ModIcon::Bolt,
    ModIcon::Globe,
    ModIcon::Note,
    ModIcon::Terminal,
    ModIcon::Trophy,
    ModIcon::Shield,
    ModIcon::Message,
    ModIcon::Hourglass,
    ModIcon::PullRequest,
    ModIcon::Branch,
    ModIcon::Merge,
    ModIcon::Commit,
    ModIcon::Code,
    ModIcon::Bug,
    ModIcon::Test,
    ModIcon::Robot,
    ModIcon::Workflow,
    ModIcon::Webhook,
    ModIcon::Server,
    ModIcon::Database,
    ModIcon::Cloud,
    ModIcon::Cpu,
    ModIcon::Package,
    ModIcon::Rocket,
    ModIcon::Plug,
    ModIcon::Key,
    ModIcon::Lock,
    ModIcon::Wrench,
    ModIcon::Activity,
    ModIcon::Gauge,
    ModIcon::Trend,
    ModIcon::Pie,
    ModIcon::Target,
    ModIcon::Table,
    ModIcon::Layers,
    ModIcon::Board,
    ModIcon::Dashboard,
    ModIcon::Search,
    ModIcon::Eye,
    ModIcon::Alert,
    ModIcon::Inbox,
    ModIcon::Mail,
    ModIcon::Send,
    ModIcon::Tasks,
    ModIcon::Ticket,
    ModIcon::Flag,
    ModIcon::Pin,
    ModIcon::Tag,
    ModIcon::Bookmark,
    ModIcon::Clock,
    ModIcon::Alarm,
    ModIcon::Folder,
    ModIcon::File,
    ModIcon::Book,
    ModIcon::Link,
    ModIcon::Briefcase,
    ModIcon::Building,
    ModIcon::User,
    ModIcon::Users,
    ModIcon::Bulb,
    ModIcon::Brain,
    ModIcon::Sparkles,
    ModIcon::Palette,
    ModIcon::Image,
    ModIcon::Camera,
    ModIcon::Video,
    ModIcon::Music,
    ModIcon::Headphones,
    ModIcon::Mic,
    ModIcon::Game,
    ModIcon::Phone,
    ModIcon::Monitor,
    ModIcon::Card,
    ModIcon::Wallet,
    ModIcon::Receipt,
    ModIcon::Cart,
    ModIcon::Store,
    ModIcon::Gift,
    ModIcon::Home,
    ModIcon::Sun,
    ModIcon::Moon,
    ModIcon::Fire,
    ModIcon::Leaf,
    ModIcon::Paw,
    ModIcon::Coffee,
    ModIcon::Food,
    ModIcon::Fitness,
    ModIcon::School,
    ModIcon::Car,
    ModIcon::Plane,
    ModIcon::Map,
    ModIcon::Compass,
];

/// The sizes a window may be given in one direction, in CSS pixels, and the one it opens at.
#[derive(Debug, Clone, Copy)]
pub struct Sizes {
    pub min: f64,
    pub max: f64,
    pub initial: f64,
}

/// (its title bar aside)
pub const MOD_WIDTH: Sizes = Sizes { min: 240.0, max: 1280.0, initial: 380.0 };
pub const MOD_HEIGHT: Sizes = Sizes { min: 120.0, max: 900.0, initial: 320.0 };
pub const MAX_MOD_NAME: usize = 40;
pub const MAX_MOD_DESCRIPTION: usize = 120;
/// what the user asks a new mod to be
pub const MAX_MOD_REQUEST: usize = 2000;
/// How often a mod's window refreshes it, in seconds (0: never by itself), as the settings offer it.
pub const MOD_REFRESH: [f64; 7] = [0.0, 60.0, 300.0, 900.0, 1800.0, 3600.0, 21600.0];
pub const MAX_MOD_ENV: usize = 30;
/// the files outside its folder a mod may ask to read and change
pub const MAX_MOD_FILES: usize = 10;
const MAX_MOD_FILE_PATH: usize = 500;
/// The connection to GitHub: the `gh` command, not one of the Tools page.
pub const GH_ACCOUNT: &str = "gh";
pub const GH_TOOL: &str = "gh";
/// The same to GitLab: the `glab` command.
pub const GLAB_ACCOUNT: &str = "glab";
/// the name its windows are told under once an agent acted through a mod (the kit's page then refreshes)
pub const MOD_ACTED: &str = "atrium-acted";
/// The largest call a mod's page may make through the server, in bytes of JSON.
pub const MAX_MOD_CALL: usize = 128 * 1024;

/// Whether a connection is a command of this computer, not one of the Tools page.
pub fn is_command_account(id: &str) -> bool {
    id == GH_ACCOUNT || id == GLAB_ACCOUNT
}

/// What names an operation of a service the server speaks to, or a call waiting for its answer: `^[\\w-]{1,64}$`.
pub fn is_mod_call_name(name: &str) -> bool {
    is_mod_store_name(name)
}

/// What a mod's page saves (the kit's OpenSpace.store): a name per value, a JSON value of this many bytes at most.
pub const MAX_MOD_STORE: usize = 256 * 1024;
/// The https port `tailscale serve` gives the mods on the phone: <mod>.localhost only reaches the Mac itself.
pub const PHONE_MODS_PORT: u16 = 8443;
pub const MAX_MOD_ENV_LABEL: usize = 80;
pub const MAX_RAIL_MODS: usize = 6;

/// `^[\\w-]{1,64}$`
pub fn is_mod_store_name(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// A mod's folder name: what names it everywhere (its address, its place on the screen). `^[a-z0-9][a-z0-9-]{0,39}$`
pub fn is_mod_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The mods of the bar as a message asks for them.
pub fn parse_rail_mods(raw: &Value) -> Option<Vec<String>> {
    let mut mods = once(raw.as_array()?.iter().filter_map(Value::as_str).filter(|id| is_mod_id(id)).map(str::to_owned));
    mods.truncate(MAX_RAIL_MODS);
    Some(mods)
}

fn within(value: Option<&Value>, sizes: Sizes) -> Num {
    Num(value.and_then(Value::as_f64).map_or(sizes.initial, |size| size.clamp(sizes.min, sizes.max).round()))
}

/// A text on one line, its spaces folded, cut to `max`.
fn text(value: Option<&Value>, max: usize) -> String {
    let words: Vec<&str> = value.and_then(Value::as_str).unwrap_or_default().split(js::is_space).filter(|word| !word.is_empty()).collect();
    js::cut(&words.join(" "), max)
}

/// triggers.ts `TRIGGER_ID` and teams.ts `TEAM_ID`: `^[a-z0-9]{8,32}$`
fn id(value: Option<&Value>) -> Option<String> {
    let drawn = |id: &&str| (8..=32).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit());
    value.and_then(Value::as_str).filter(drawn).map(str::to_owned)
}

const MAX_MOD_ENV_EXAMPLE: usize = 60;

/// What would make a path or a label read as something else than it is: a control or text-direction character.
pub fn is_unshown(char: char) -> bool {
    char.is_control() || matches!(char, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn files(value: Option<&Value>) -> Vec<ModFile> {
    let mut files: Vec<ModFile> = Vec::new();
    for raw in value.and_then(Value::as_array).into_iter().flatten() {
        let Some(name) = raw.get("name").and_then(Value::as_str).filter(|name| is_mod_store_name(name) && files.iter().all(|known| known.name != *name)) else { continue };
        let shown = |path: &&str| js::len(path) <= MAX_MOD_FILE_PATH && !path.chars().any(is_unshown) && (path.starts_with("~/") || is_absolute_path(path));
        let Some(path) = raw.get("path").and_then(Value::as_str).filter(shown) else { continue };
        let label: String = text(raw.get("label"), usize::MAX).chars().filter(|&char| !is_unshown(char)).collect();
        files.push(ModFile { name: name.to_owned(), path: path.to_owned(), label: text(Some(&Value::from(label)), MAX_MOD_ENV_LABEL) });
    }
    files.truncate(MAX_MOD_FILES);
    files
}

/// `^https://[^\s"<>]{1,300}$`
fn is_https_address(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| (1..=300).contains(&rest.encode_utf16().count()) && !rest.chars().any(|char| js::is_space(char) || "\"<>".contains(char)))
}

/// The variables asked for by name, each once, as written.
fn env_named(value: Option<&Value>) -> Vec<(&str, &Value)> {
    let mut needs: Vec<(&str, &Value)> = Vec::new();
    for raw in value.and_then(Value::as_array).into_iter().flatten() {
        if let Some(name) = raw.get("name").and_then(Value::as_str).filter(|name| is_secret_name(name) && needs.iter().all(|(known, _)| known != name)) {
            needs.push((name, raw));
        }
    }
    needs.truncate(MAX_MOD_ENV);
    needs
}

/// What a variable says of itself besides its label: where it is made, what one looks like, whether it is a secret.
fn need_of(raw: &Value) -> (Option<String>, Option<String>, bool) {
    let url = raw.get("url").and_then(Value::as_str).filter(|url| is_https_address(url)).map(str::to_owned);
    let example = Some(text(raw.get("example"), MAX_MOD_ENV_EXAMPLE)).filter(|example| !example.is_empty());
    (url, example, raw.get("plain") == Some(&Value::Bool(true)))
}

fn env_needs(value: Option<&Value>) -> Vec<ModEnvNeed> {
    env_named(value)
        .into_iter()
        .map(|(name, raw)| {
            let (url, example, plain) = need_of(raw);
            ModEnvNeed { name: name.to_owned(), label: text(raw.get("label"), MAX_MOD_ENV_LABEL), url, example, plain }
        })
        .collect()
}

/// `^(?:[\w-][\w.-]*/)*[\w-][\w.-]*\.png$`, whatever its case: no step of it starts with a dot.
pub fn is_logo_file(value: &str) -> bool {
    let named = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-';
    let step = |part: &str| part.bytes().next().is_some_and(named) && part.bytes().all(|byte| named(byte) || byte == b'.');
    value.len() <= 200
        && value.len() > 4
        && value.to_ascii_lowercase().ends_with(".png")
        && value.split('/').all(step)
        && value.rsplit('/').next().is_some_and(|name| name.len() > 4)
}

fn logo(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).filter(|logo| TOOL_LOGOS.contains(logo) || is_logo_file(logo)).map(str::to_owned)
}

/// A whole number above zero.
fn version(value: Option<&Value>) -> Option<Num> {
    value.and_then(Value::as_f64).filter(|version| version.fract() == 0.0 && *version > 0.0).map(Num)
}

fn origin(value: Option<&Value>) -> Option<ModOrigin> {
    let value = value?;
    let id = value.get("id").and_then(Value::as_str).filter(|id| is_mod_id(id))?;
    Some(ModOrigin { id: id.to_owned(), version: version(value.get("version"))? })
}

/// A name cut to what a mod's may be.
pub fn cut_mod_name(name: &str) -> String {
    js::cut(name, MAX_MOD_NAME)
}

/// The name of the tool of the Tools page a service is also reached with.
pub fn tool_of_mod(connection: Option<&ModService>) -> Option<&'static str> {
    match connection? {
        ModService::Jira => Some("atlassian"),
        ModService::Linear => Some("linear"),
        ModService::Sentry => Some("sentry"),
        ModService::Github => Some(GH_TOOL),
        ModService::Gitlab => Some(GLAB_ACCOUNT),
        ModService::Other(_) => None,
    }
}

/// A manifest as written in mod.json, whatever is missing or wrong replaced: a mod half written still shows.
pub fn read_manifest(raw: &Value, folder: &str) -> ModManifest {
    let given = |key| raw.get(key);
    let icon = given("icon").and_then(Value::as_str).map(ModIcon::from).filter(|icon| MOD_ICONS.contains(icon));
    let refresh = given("refresh").and_then(Value::as_f64).filter(|pace| MOD_REFRESH.contains(pace));
    let connection = given("connection").and_then(Value::as_str).map(ModService::from).filter(|service| !matches!(service, ModService::Other(_)));
    ModManifest {
        name: Some(text(given("name"), MAX_MOD_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| folder.to_owned()),
        description: text(given("description"), MAX_MOD_DESCRIPTION),
        icon: icon.unwrap_or(ModIcon::Puzzle),
        logo: logo(given("logo")),
        width: within(given("width"), MOD_WIDTH),
        height: within(given("height"), MOD_HEIGHT),
        draft: given("draft") == Some(&Value::Bool(true)),
        refresh: Num(refresh.unwrap_or(0.0)),
        env: env_needs(given("env")),
        trigger: id(given("trigger")),
        pipeline: id(given("pipeline")),
        refresh_trigger: id(given("refreshTrigger")),
        catalog: origin(given("catalog")),
        connection,
        files: files(given("files")),
        banner: given("banner") == Some(&Value::Bool(true)),
    }
}

/// A text in each language, cut to `max`.
fn translated(value: Option<&Value>, max: usize) -> Translated {
    let of = |language: &str| text(value.and_then(|value| value.get(language)), max);
    Translated { fr: of("fr"), en: of("en") }
}

/// A mod of the catalogue as its mod.json describes it; None when it lacks a version or its name in a language.
pub fn read_catalog_mod(raw: &Value, folder: &str) -> Option<CatalogMod> {
    let version = version(raw.get("version"))?;
    let name = translated(raw.get("name"), MAX_MOD_NAME);
    if !is_mod_id(folder) || name.fr.is_empty() || name.en.is_empty() {
        return None;
    }
    let ModManifest { icon, width, height, refresh, connection, .. } = read_manifest(raw, folder);
    let env = env_named(raw.get("env"))
        .into_iter()
        .map(|(name, need)| {
            let (url, example, plain) = need_of(need);
            CatalogEnvNeed { name: name.to_owned(), label: translated(need.get("label"), MAX_MOD_ENV_LABEL), url, example, plain }
        })
        .collect();
    Some(CatalogMod { id: folder.to_owned(), version, name, description: translated(raw.get("description"), MAX_MOD_DESCRIPTION), icon, width, height, refresh, connection, env })
}

/// The folder name of a new mod asked for with `request`: its first words, free among `taken`.
pub fn mod_id_for(request: &str, taken: &[String]) -> String {
    let plain: String = request.nfd().filter(|char| !('\u{300}'..='\u{36f}').contains(char)).collect::<String>().to_lowercase();
    let words = plain.split(|char: char| !(char.is_ascii_lowercase() || char.is_ascii_digit())).filter(|word| word.len() > 2);
    let joined = words.take(3).collect::<Vec<_>>().join("-");
    let stem = joined[..joined.len().min(30)].trim_end_matches('-');
    let stem = if stem.is_empty() { "mod" } else { stem };
    let mut id = stem.to_owned();
    let mut copy = 2;
    while taken.contains(&id) {
        id = format!("{stem}-{copy}");
        copy += 1;
    }
    id
}

/// The files of a mod's folder that are its data: a change there is news for the user, a change elsewhere is its code.
pub const MOD_DATA_FOLDER: &str = "data";

pub fn has_new_data(data_changed_at: Option<f64>, seen_at: Option<f64>) -> bool {
    data_changed_at.is_some_and(|changed| changed > seen_at.unwrap_or(0.0))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// names a mod by a folder name that cannot leave the mods folder
    #[test]
    fn names_a_mod_by_a_safe_folder_name() {
        for good in ["ventes", "mes-apps-2", "0"] {
            assert!(is_mod_id(good), "{good}");
        }
        let long = "a".repeat(41);
        for bad in ["", "-x", "Ventes", "../x", "a/b", ".hidden", long.as_str()] {
            assert!(!is_mod_id(bad), "{bad}");
        }
    }

    fn manifest(raw: Value, id: &str) -> Value {
        serde_json::to_value(read_manifest(&raw, id)).expect("JSON")
    }

    /// reads a manifest half written, or wrong, as a mod that still shows
    #[test]
    fn reads_a_manifest_half_written() {
        assert_eq!(
            manifest(json!(null), "ventes"),
            json!({ "name": "ventes", "description": "", "icon": "puzzle", "logo": null, "width": 380, "height": 320, "draft": false, "refresh": 0, "env": [],
                "trigger": null, "pipeline": null, "refreshTrigger": null, "catalog": null, "connection": null, "files": [] })
        );
        let read = read_manifest(&json!({ "name": "  Mes   apps ", "description": "x".repeat(500), "icon": "unicorn", "width": 5000, "height": 10, "draft": true }), "apps");
        assert_eq!(read.name, "Mes apps");
        assert_eq!(read.description.len(), 120);
        assert_eq!(read.icon.as_str(), "puzzle", "an icon it does not know");
        assert_eq!(read.width.0, MOD_WIDTH.max);
        assert_eq!(read.height.0, MOD_HEIGHT.min);
        assert!(read.draft);
        assert!(read_manifest(&json!({ "banner": true }), "x").banner && !read_manifest(&json!({ "banner": 1 }), "x").banner);
        assert_eq!(read_manifest(&json!({ "icon": "chart", "width": "300" }), "x").width.0, MOD_WIDTH.initial, "a size as text is not a size");
    }

    /// refreshes only at the paces the settings offer, and asks only for variables with a usable name
    #[test]
    fn keeps_the_offered_paces_and_usable_names() {
        let read = |raw: Value| read_manifest(&raw, "x");
        assert_eq!(read(json!({ "refresh": 300 })).refresh.0, 300.0);
        assert_eq!(read(json!({ "refresh": 42 })).refresh.0, 0.0, "a pace the settings do not offer");
        assert_eq!(read(json!({ "trigger": "f0bbff1129e1da16" })).trigger.as_deref(), Some("f0bbff1129e1da16"));
        assert_eq!(read(json!({ "trigger": "../hooks" })).trigger, None, "not a trigger id");
        assert_eq!(read(json!({ "pipeline": "ca8cbc8d3d224e18" })).pipeline.as_deref(), Some("ca8cbc8d3d224e18"));
        assert_eq!(read(json!({ "pipeline": "../teams" })).pipeline, None, "not a pipeline id");
        assert_eq!(read(json!({ "refreshTrigger": "916f9cd5fbc90b8c" })).refresh_trigger.as_deref(), Some("916f9cd5fbc90b8c"));
        assert_eq!(read(json!({ "refreshTrigger": "x/y" })).refresh_trigger, None, "not a trigger id");
        let env = manifest(json!({ "env": [{ "name": "JIRA_TOKEN", "label": "  Ton token " }, { "name": "JIRA_TOKEN" }, { "name": "bad name" }, "x", { "name": "EMAIL" }] }), "x");
        assert_eq!(env["env"], json!([{ "name": "JIRA_TOKEN", "label": "Ton token" }, { "name": "EMAIL", "label": "" }]));
    }

    #[test]
    fn keeps_the_files_named_once_whose_path_can_be_shown_as_it_is() {
        let files = |raw: Value| manifest(json!({ "files": raw }), "x")["files"].clone();
        assert_eq!(
            files(json!([{ "name": "limits", "path": "~/team/limits.json", "label": "  The limits \u{202e} of the team " }, { "name": "drive", "path": "D:\\team\\limits.json" }])),
            json!([{ "name": "limits", "path": "~/team/limits.json", "label": "The limits of the team" }, { "name": "drive", "path": "D:\\team\\limits.json", "label": "" }])
        );
        let good = json!({ "name": "a", "path": "/srv/a.json" });
        let long = format!("/{}", "a".repeat(500));
        for wrong in [
            json!("x"),
            json!(null),
            json!({ "path": "/srv/a.json" }),
            json!({ "name": "a.b", "path": "/srv/a.json" }),
            json!({ "name": "a" }),
            json!({ "name": "a", "path": 4 }),
            json!({ "name": "a", "path": "team/limits.json" }),
            json!({ "name": "a", "path": "~" }),
            json!({ "name": "a", "path": "~other/a.json" }),
            json!({ "name": "a", "path": "/srv/a\n.json" }),
            json!({ "name": "a", "path": "/srv/\u{202e}a.json" }),
            json!({ "name": "a", "path": "/srv/a\u{2066}.json" }),
            json!({ "name": "a", "path": long }),
        ] {
            assert_eq!(files(json!([wrong.clone()])), json!([]), "{wrong}");
        }
        assert_eq!(files(json!([good, { "name": "a", "path": "/srv/b.json" }])), json!([{ "name": "a", "path": "/srv/a.json", "label": "" }]), "the first of a name");
        let many: Vec<Value> = (0..12).map(|at| json!({ "name": format!("f{at}"), "path": "/srv/a.json" })).collect();
        assert_eq!(files(Value::from(many)).as_array().unwrap().len(), 10);
        assert_eq!(files(json!([{ "name": "a", "path": "/srv/a.json", "label": "x".repeat(200) }]))[0]["label"].as_str().unwrap().len(), 80);
        assert_eq!(files(json!("nope")), json!([]));
    }

    #[test]
    fn takes_as_a_logo_a_shipped_one_or_a_png_of_the_mods_folder() {
        for good in ["github", "logo.png", "icons/a.png", "Icons/A.PNG"] {
            assert_eq!(read_manifest(&json!({ "logo": good }), "x").logo.as_deref(), Some(good));
        }
        let long = format!("{}.png", "a".repeat(197));
        for bad in ["rocket", "constructor", "../x.png", "/x.png", "icons/../../x.png", ".store/x.png", "x.svg", "https://x.y/z.png", long.as_str()] {
            assert_eq!(read_manifest(&json!({ "logo": bad }), "x").logo, None, "{bad}");
        }
        assert_eq!(read_manifest(&json!({ "logo": 4 }), "x").logo, None);
    }

    #[test]
    fn keeps_what_a_variable_says_of_itself_only_when_it_is_safe_to_show() {
        let env = manifest(
            json!({ "env": [
                { "name": "SITE", "label": "Site", "url": "https://id.atlassian.com/keys", "example": "  acme ", "plain": true },
                { "name": "TOKEN", "url": "javascript:alert(1)", "example": "", "plain": "yes" },
                { "name": "OTHER", "url": "https://x.y/a b" },
            ] }),
            "x",
        );
        assert_eq!(
            env["env"],
            json!([
                { "name": "SITE", "label": "Site", "url": "https://id.atlassian.com/keys", "example": "acme", "plain": true },
                { "name": "TOKEN", "label": "" },
                { "name": "OTHER", "label": "" },
            ])
        );
    }

    #[test]
    fn remembers_the_catalogue_it_came_from_and_the_service_it_works_with() {
        let origin = |raw: Value| manifest(json!({ "catalog": raw }), "x")["catalog"].clone();
        assert_eq!(origin(json!({ "id": "kanban", "version": 2, "page": "abc" })), json!({ "id": "kanban", "version": 2 }));
        for wrong in [
            json!(null),
            json!("kanban"),
            json!({ "id": "../x", "version": 1 }),
            json!({ "id": "kanban" }),
            json!({ "id": "kanban", "version": 0 }),
            json!({ "id": "kanban", "version": 1.5 }),
        ] {
            assert_eq!(origin(wrong.clone()), Value::Null, "{wrong}");
        }
        assert_eq!(manifest(json!({ "connection": "jira" }), "x")["connection"], "jira");
        assert_eq!(manifest(json!({ "connection": "slack" }), "x")["connection"], Value::Null);
        let tool = |connection: &str| tool_of_mod(read_manifest(&json!({ "connection": connection }), "x").connection.as_ref());
        assert_eq!(
            [tool("jira"), tool("linear"), tool("sentry"), tool("github"), tool("gitlab"), tool("")],
            [Some("atlassian"), Some("linear"), Some("sentry"), Some("gh"), Some("glab"), None]
        );
    }

    #[test]
    fn reads_a_mod_of_the_catalogue_in_every_language() {
        let entry = json!({ "version": 3, "icon": "list", "width": 900, "height": 600, "refresh": 300, "name": { "fr": "Tâches", "en": "Tasks" }, "description": { "fr": "Par état", "en": "By state" } });
        assert_eq!(
            serde_json::to_value(read_catalog_mod(&entry, "kanban")).unwrap(),
            json!({ "id": "kanban", "version": 3, "name": { "fr": "Tâches", "en": "Tasks" }, "description": { "fr": "Par état", "en": "By state" },
                "icon": "list", "width": 900, "height": 600, "refresh": 300, "connection": null, "env": [] })
        );
        let env = json!({ "version": 1, "name": { "fr": "J", "en": "J" }, "connection": "jira", "env": [{ "name": "JIRA_SITE", "plain": true, "label": { "fr": "Site", "en": "Your site" } }] });
        assert_eq!(
            serde_json::to_value(read_catalog_mod(&env, "jira")).unwrap()["env"],
            json!([{ "name": "JIRA_SITE", "label": { "fr": "Site", "en": "Your site" }, "plain": true }])
        );
        assert_eq!(read_catalog_mod(&json!({ "version": 1, "name": { "fr": "Tâches" } }), "kanban"), None, "a name missing in a language");
        assert_eq!(read_catalog_mod(&json!({ "name": { "fr": "Tâches", "en": "Tasks" } }), "kanban"), None, "no version");
        assert_eq!(read_catalog_mod(&entry, "../kanban"), None, "not a folder name");
    }

    /// takes the folder of a new mod from the first words asked, free among the others
    #[test]
    fn takes_the_folder_from_the_first_words() {
        let id = |request: &str, taken: &[&str]| mod_id_for(request, &taken.iter().map(|&each| each.to_owned()).collect::<Vec<_>>());
        assert_eq!(id("Mes ventes du jour par pays", &[]), "mes-ventes-jour");
        assert_eq!(id("Récap détaillé de Claude", &["recap-detaille-claude"]), "recap-detaille-claude-2");
        assert_eq!(id("!!!", &["mod"]), "mod-2");
        assert!(is_mod_id(&id(&"a".repeat(200), &[])));
    }

    /// has news when its data changed after the user last saw it
    #[test]
    fn has_news_when_its_data_changed() {
        assert!(!has_new_data(None, None));
        assert!(has_new_data(Some(10.0), None));
        assert!(!has_new_data(Some(10.0), Some(10.0)));
        assert!(has_new_data(Some(11.0), Some(10.0)));
    }

    #[test]
    fn keeps_the_mods_of_the_rail() {
        let ids: Vec<Value> = ["a", "../x", "a", "b", "c", "d", "e", "f", "g"].iter().map(|&id| json!(id)).collect();
        assert_eq!(parse_rail_mods(&Value::Array(ids)), Some(["a", "b", "c", "d", "e", "f"].map(str::to_owned).to_vec()));
        assert_eq!(parse_rail_mods(&json!("a")), None);
        assert!(is_mod_store_name("A_b-1") && !is_mod_store_name("a.b") && !is_mod_store_name(""));
    }
}
