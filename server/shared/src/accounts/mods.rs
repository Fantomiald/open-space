//! shared/mods.ts: small pages the user's agents write, each in a folder of OFFICE_DIR/mods (mod.json + index.html),
//! shown by the page as floating windows. Here: what a mod is, and how its manifest is read.

use serde_json::Value;
use unicode_normalization::UnicodeNormalization;
use url::Url;

use super::js;
use super::providers::once;
use super::secrets::is_secret_name;
use crate::types::{ModEnvNeed, ModIcon, ModManifest, Num};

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
/// The connection to GitHub: the `gh` command, not one of the Tools page.
pub const GH_ACCOUNT: &str = "gh";
/// The largest call a mod's page may make through the server, in bytes of JSON.
pub const MAX_MOD_CALL: usize = 128 * 1024;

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

/// Where the page opens a mod: its own address on the Mac, the same path on the phone's mods port once opened through
/// Tailscale (https). `protocol` and `hostname`: the page's.
pub fn mod_page_url(url: &str, protocol: &str, hostname: &str) -> String {
    match Url::parse(url) {
        Ok(address) if protocol == "https:" => format!("https://{hostname}:{PHONE_MODS_PORT}{}", address.path()),
        _ => url.to_owned(),
    }
}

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

fn env_needs(value: Option<&Value>) -> Vec<ModEnvNeed> {
    let mut needs: Vec<ModEnvNeed> = Vec::new();
    for raw in value.and_then(Value::as_array).into_iter().flatten() {
        let name = raw.get("name").and_then(Value::as_str).filter(|name| is_secret_name(name) && needs.iter().all(|need| need.name != *name));
        if let Some(name) = name {
            needs.push(ModEnvNeed { name: name.to_owned(), label: text(raw.get("label"), MAX_MOD_ENV_LABEL) });
        }
    }
    needs.truncate(MAX_MOD_ENV);
    needs
}

/// A manifest as written in mod.json, whatever is missing or wrong replaced: a mod half written still shows.
pub fn read_manifest(raw: &Value, folder: &str) -> ModManifest {
    let given = |key| raw.get(key);
    let icon = given("icon").and_then(Value::as_str).map(ModIcon::from).filter(|icon| MOD_ICONS.contains(icon));
    let refresh = given("refresh").and_then(Value::as_f64).filter(|pace| MOD_REFRESH.contains(pace));
    ModManifest {
        name: Some(text(given("name"), MAX_MOD_NAME)).filter(|name| !name.is_empty()).unwrap_or_else(|| folder.to_owned()),
        description: text(given("description"), MAX_MOD_DESCRIPTION),
        icon: icon.unwrap_or(ModIcon::Puzzle),
        width: within(given("width"), MOD_WIDTH),
        height: within(given("height"), MOD_HEIGHT),
        draft: given("draft") == Some(&Value::Bool(true)),
        refresh: Num(refresh.unwrap_or(0.0)),
        env: env_needs(given("env")),
        trigger: id(given("trigger")),
        pipeline: id(given("pipeline")),
        refresh_trigger: id(given("refreshTrigger")),
    }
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
            json!({ "name": "ventes", "description": "", "icon": "puzzle", "width": 380, "height": 320, "draft": false, "refresh": 0, "env": [],
                "trigger": null, "pipeline": null, "refreshTrigger": null })
        );
        let read = read_manifest(&json!({ "name": "  Mes   apps ", "description": "x".repeat(500), "icon": "unicorn", "width": 5000, "height": 10, "draft": true }), "apps");
        assert_eq!(read.name, "Mes apps");
        assert_eq!(read.description.len(), 120);
        assert_eq!(read.icon.as_str(), "puzzle", "an icon it does not know");
        assert_eq!(read.width.0, MOD_WIDTH.max);
        assert_eq!(read.height.0, MOD_HEIGHT.min);
        assert!(read.draft);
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

    const URL: &str = "http://ventes.localhost:4850/mods/abc/ventes/";

    /// keeps the mod address on the Mac
    #[test]
    fn keeps_the_mod_address_on_the_mac() {
        assert_eq!(mod_page_url(URL, "http:", "127.0.0.1"), URL);
    }

    /// moves it to the phone mods port through Tailscale
    #[test]
    fn moves_it_to_the_phone_port() {
        assert_eq!(mod_page_url(URL, "https:", "mac.tail1.ts.net"), "https://mac.tail1.ts.net:8443/mods/abc/ventes/");
    }

    #[test]
    fn keeps_the_mods_of_the_rail() {
        let ids: Vec<Value> = ["a", "../x", "a", "b", "c", "d", "e", "f", "g"].iter().map(|&id| json!(id)).collect();
        assert_eq!(parse_rail_mods(&Value::Array(ids)), Some(["a", "b", "c", "d", "e", "f"].map(str::to_owned).to_vec()));
        assert_eq!(parse_rail_mods(&json!("a")), None);
        assert!(is_mod_store_name("A_b-1") && !is_mod_store_name("a.b") && !is_mod_store_name(""));
    }
}
