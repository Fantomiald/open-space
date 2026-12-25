//! The mods as the window lists and shows them (shared/mods.ts). The server reads their manifests and the catalogue.

use super::js::{self, alphabetical};
use super::tool_logos::TOOL_LOGOS;
use crate::protocol::{CatalogMod, Mod, ModService, ModSort};

/// The pictures a mod may wear in the panel and on its window.
pub const MOD_ICONS: [&str; 102] = [
    "puzzle",
    "chart",
    "bars",
    "coins",
    "timer",
    "list",
    "bell",
    "calendar",
    "star",
    "heart",
    "bolt",
    "globe",
    "note",
    "terminal",
    "trophy",
    "shield",
    "message",
    "hourglass",
    "pull-request",
    "branch",
    "merge",
    "commit",
    "code",
    "bug",
    "test",
    "robot",
    "workflow",
    "webhook",
    "server",
    "database",
    "cloud",
    "cpu",
    "package",
    "rocket",
    "plug",
    "key",
    "lock",
    "wrench",
    "activity",
    "gauge",
    "trend",
    "pie",
    "target",
    "table",
    "layers",
    "board",
    "dashboard",
    "search",
    "eye",
    "alert",
    "inbox",
    "mail",
    "send",
    "tasks",
    "ticket",
    "flag",
    "pin",
    "tag",
    "bookmark",
    "clock",
    "alarm",
    "folder",
    "file",
    "book",
    "link",
    "briefcase",
    "building",
    "user",
    "users",
    "bulb",
    "brain",
    "sparkles",
    "palette",
    "image",
    "camera",
    "video",
    "music",
    "headphones",
    "mic",
    "game",
    "phone",
    "monitor",
    "card",
    "wallet",
    "receipt",
    "cart",
    "store",
    "gift",
    "home",
    "sun",
    "moon",
    "fire",
    "leaf",
    "paw",
    "coffee",
    "food",
    "fitness",
    "school",
    "car",
    "plane",
    "map",
    "compass",
];
/// What a mod's page may put in the launcher's field.
pub const MAX_SESSION_DRAFT: usize = 4000;
/// The outside services a mod may work with once the user connected it.
pub const MOD_SERVICES: [ModService; 4] = [ModService::Jira, ModService::Linear, ModService::Sentry, ModService::Github];
/// The connection a mod gets from `gh`, and the name of its tool.
pub const GH_AC102: &str = "gh";
/// The largest call a mod's page may make through the server, in bytes of JSON.
pub const MAX_MOD_CALL: usize = 128 * 1024;
/// What a mod's windows are told once an agent acted through it.
pub const MOD_ACTED: &str = "atrium-acted";
const NEW_FOR_MS: f64 = 24.0 * 60.0 * 60_000.0;

shape!(
    /// What names an operation of a service the server speaks to, or a call waiting for its answer.
    pub fn is_mod_call_name = r"^[A-Za-z0-9_-]{1,64}$"
);
shape!(pub fn is_logo_path = r"(?i)^(?:[a-z0-9_-][a-z0-9_.-]*/)*[a-z0-9_-][a-z0-9_.-]*\.png$");

/// The name of the tool of the Tools page whose connection also reaches this service.
pub fn tool_of_mod(service: &ModService) -> Option<&'static str> {
    match service {
        ModService::Jira => Some("atlassian"),
        ModService::Linear => Some("linear"),
        ModService::Sentry => Some("sentry"),
        ModService::Github => Some(GH_AC102),
        ModService::Other(_) => None,
    }
}

pub fn is_new_mod(one: &Mod, now: f64) -> bool {
    now - one.added_at < NEW_FOR_MS
}

/// The mods in the order asked, but those just made or installed, which always come first, the latest before the others.
pub fn sorted_mods<'a>(mods: &'a [Mod], sort: &ModSort, now: f64) -> Vec<&'a Mod> {
    let (mut new, mut rest): (Vec<&Mod>, Vec<&Mod>) = mods.iter().partition(|one| is_new_mod(one, now));
    new.sort_by(|a, b| b.added_at.total_cmp(&a.added_at));
    rest.sort_by(|a, b| match sort {
        ModSort::Oldest => a.added_at.total_cmp(&b.added_at),
        ModSort::Name => alphabetical(&a.name, &b.name),
        _ => b.added_at.total_cmp(&a.added_at),
    });
    new.into_iter().chain(rest).collect()
}

/// Whether its data changed after the user last saw it.
pub fn has_new_data(data_at: Option<f64>, seen_at: Option<f64>) -> bool {
    data_at.is_some_and(|data_at| seen_at.is_none_or(|seen_at| data_at > seen_at))
}

/// A logo the app ships.
pub fn is_shipped_logo(value: &str) -> bool {
    TOOL_LOGOS.iter().any(|(id, _)| *id == value)
}

/// A picture of the mod's own folder, which the server gives as a picture.
pub fn is_logo_file(value: &str) -> bool {
    js::len(value) <= 200 && is_logo_path(value)
}

/// The mod installed from an entry of the catalogue, if any.
pub fn installed_from<'a>(mods: &'a [Mod], entry: &CatalogMod) -> Option<&'a Mod> {
    mods.iter().find(|one| one.catalog.as_ref().is_some_and(|catalog| catalog.id == entry.id))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::protocol::{CatalogMod, Mod, ModIcon, ModOrigin, ModService, ModSort};

    const DAY: f64 = 24.0 * 60.0 * 60_000.0;

    /// puts the new ones first whatever the order asked
    #[test]
    fn puts_the_new_ones_first() {
        let now = 100.0 * DAY;
        let mods = [("Avis", 5.0 * DAY), ("Zoo", now - 1000.0), ("Coûts", 2.0 * DAY), ("Billing", 9.0 * DAY), ("Mail", now - 5000.0)].map(|(name, added_at)| Mod {
            name: name.into(),
            added_at,
            ..Default::default()
        });
        let names = |sort| sorted_mods(&mods, &sort, now).iter().map(|one| one.name.as_str()).collect::<Vec<_>>();
        assert_eq!(names(ModSort::Recent), ["Zoo", "Mail", "Billing", "Avis", "Coûts"]);
        assert_eq!(names(ModSort::Oldest), ["Zoo", "Mail", "Coûts", "Avis", "Billing"]);
        assert_eq!(names(ModSort::Name), ["Zoo", "Mail", "Avis", "Billing", "Coûts"]);
    }

    /// names each icon once, and the guide of the mods lists them all
    #[test]
    fn names_each_icon_once() {
        assert_eq!(crate::rules::once(MOD_ICONS.map(str::to_owned)).len(), MOD_ICONS.len());
        assert!(MOD_ICONS.iter().all(|icon| !matches!(ModIcon::from(*icon), ModIcon::Other(_))));
        let guide = crate::ahead::page("public/mod-kit/GUIDE.md");
        let listed = guide.split("`icon` (un parmi `").nth(1).and_then(|rest| rest.split('`').next()).expect("the list");
        assert_eq!(listed.split(' ').collect::<Vec<_>>(), MOD_ICONS);
    }

    /// takes as a logo a shipped one or a PNG of the mod’s folder
    #[test]
    fn takes_as_a_logo() {
        for good in ["github", "logo.png", "icons/cv.png"] {
            assert!(is_shipped_logo(good) || is_logo_file(good), "{good}");
        }
        for bad in ["rocket", "constructor", "../x.png", "/x.png", "icons/../../x.png", ".store/x.png", "x.svg", "https://x.y/z.png"] {
            assert!(!is_shipped_logo(bad) && !is_logo_file(bad), "{bad}");
        }
    }

    /// remembers the mod of the catalogue it was installed from, and reads the catalogue’s own in every language
    #[test]
    fn remembers_the_mod_of_the_catalogue() {
        let entry: CatalogMod = serde_json::from_value(
            json!({ "id": "kanban", "version": 3, "icon": "list", "name": { "fr": "Tâches", "en": "Tasks" }, "description": { "fr": "Par état", "en": "By state" } }),
        )
        .unwrap();
        assert_eq!((entry.name["fr"].as_str(), entry.name["en"].as_str(), entry.description["en"].as_str()), ("Tâches", "Tasks", "By state"));
        let installed = |id: &str, from: Option<&str>| Mod { id: id.into(), catalog: from.map(|from| ModOrigin { id: from.into(), version: 1 }), ..Default::default() };
        let mods = [installed("mine", None), installed("kanban-2", Some("kanban")), installed("old", Some("gone"))];
        assert_eq!(installed_from(&mods, &entry).map(|one| one.id.as_str()), Some("kanban-2"));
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
    fn a_service_is_reached_with_a_tool_of_the_tools_page() {
        assert_eq!(
            [ModService::Jira, ModService::Linear, ModService::Sentry, ModService::Github].map(|service| tool_of_mod(&service)),
            [Some("atlassian"), Some("linear"), Some("sentry"), Some("gh")]
        );
        assert_eq!(tool_of_mod(&ModService::Other("x".into())), None);
    }
}

// The server reads a manifest and the catalogue, and serves a mod's page: these are its rules, tested where it is.
// not carried: names a mod by a folder name that cannot leave the mods folder
// because: the server names a mod's folder
// not carried: reads a manifest half written, or wrong, as a mod that still shows
// because: the server reads mod.json and tells the window a whole mod
// not carried: refreshes only at the paces the settings offer, and asks only for variables with a usable name
// because: the server reads mod.json
// not carried: takes the folder of a new mod from the first words asked, free among the others
// because: the server makes a mod's folder
// not carried: keeps the mod address on the Mac
// because: the window loads the address the server gives, on this computer
// not carried: moves it to the phone mods port through Tailscale
// because: a linked phone keeps the page
