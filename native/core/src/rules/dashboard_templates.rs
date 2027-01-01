//! The dashboards ready to make, of mods of the catalogue alone (shared/dashboard-templates.ts).

use crate::protocol::{CatalogMod, DashboardTile, Mod};

type Place = (&'static str, [u64; 4]);

/// By id: the entry of the catalogue, then its x, y, w and h.
pub const DASHBOARD_TEMPLATES: [(&str, &[Place]); 6] = [
    ("day", &[("github", [0, 0, 7, 11]), ("sentry", [7, 0, 5, 11]), ("kanban", [0, 11, 7, 11]), ("costs", [7, 11, 5, 11])]),
    ("release", &[("sentry", [0, 0, 6, 22]), ("github", [6, 0, 6, 11]), ("kanban", [6, 11, 6, 11])]),
    ("health", &[("sentry", [0, 0, 6, 11]), ("github", [6, 0, 6, 11]), ("linear", [0, 11, 12, 11])]),
    ("agents", &[("costs", [0, 0, 7, 22]), ("github", [7, 0, 5, 22])]),
    ("sprint", &[("jira", [0, 0, 12, 12]), ("gitlab", [0, 12, 12, 10])]),
    ("watch", &[("sentry", [0, 0, 8, 22]), ("kanban", [8, 0, 4, 22])]),
];

/// The tiles of a template, each named by its entry of the catalogue.
pub fn template(id: &str) -> Vec<DashboardTile> {
    let places = DASHBOARD_TEMPLATES.iter().find(|(known, _)| *known == id).map_or(&[][..], |(_, places)| places);
    places.iter().map(|(entry, [x, y, w, h])| DashboardTile { r#mod: (*entry).to_owned(), x: *x, y: *y, w: *w, h: *h }).collect()
}

/// Its tiles with the mods installed, and the entries still to install. One the catalogue no longer has is left out.
pub fn fill_template(tiles: &[DashboardTile], mods: &[Mod], catalog: &[CatalogMod]) -> (Vec<DashboardTile>, Vec<String>) {
    let held = |entry: &str| mods.iter().find(|one| one.catalog.as_ref().is_some_and(|origin| origin.id == entry)).map(|one| one.id.clone());
    let filled = tiles.iter().filter_map(|tile| Some(DashboardTile { r#mod: held(&tile.r#mod)?, ..tile.clone() })).collect();
    let missing = tiles.iter().map(|tile| &tile.r#mod).filter(|entry| held(entry).is_none() && catalog.iter().any(|each| each.id == **entry)).cloned().collect();
    (filled, missing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ModOrigin;
    use crate::rules::dashboard_grid::compact;
    use crate::words::t;

    #[test]
    fn each_template_is_named_and_laid_out_as_the_grid_keeps_it() {
        let named: Vec<&str> = t().mods.dashboards.templates.iter().map(|one| one.id).collect();
        assert_eq!(named, DASHBOARD_TEMPLATES.map(|(id, _)| id));
        for (id, _) in DASHBOARD_TEMPLATES {
            assert_eq!(compact(&template(id), None), template(id), "{id}");
        }
    }

    #[test]
    fn a_template_takes_the_mods_installed_and_says_which_are_missing() {
        let sentry = Mod { id: "sentry-2".into(), catalog: Some(ModOrigin { id: "sentry".into(), version: 1 }), ..Mod::default() };
        let (tiles, missing) = fill_template(&template("watch"), &[sentry], &[CatalogMod { id: "kanban".into(), ..CatalogMod::default() }]);
        assert_eq!((tiles.len(), tiles[0].r#mod.as_str(), missing), (1, "sentry-2", vec!["kanban".to_owned()]));
    }
}
