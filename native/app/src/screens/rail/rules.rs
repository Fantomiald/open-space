//! What the rail shows and where what is carried lands (`src/state/rail.ts`, `src/state/dashboards-shown.ts`).

use snowkite_core::protocol::{Dashboard, DeviceScope, Mod, RailPage};
use snowkite_core::state::store::{Store, scope::is_limited};

/// `ids` with `id` moved to the place of `target`; unchanged when either is not in it.
pub(super) fn move_onto(ids: &[String], id: &str, target: &str) -> Vec<String> {
    let at = |wanted: &str| ids.iter().position(|each| each == wanted);
    let mut ids = ids.to_vec();
    if let (Some(from), Some(to)) = (at(id), at(target)) {
        let one = ids.remove(from);
        ids.insert(to, one);
    }
    ids
}

/// How far under the last pinned mod a carried one is still taken: the natural gesture to put it last.
const DROP_BELOW: f32 = 16.0;

/// The place of `pins` (each its top and its bottom) that a carried one takes at the point `x`, `y`. None outside the
/// drop zone: the width of the rail (`rail`: left and right), from the top of the group to a little below it.
pub(super) fn pin_at((x, y): (f32, f32), rail: (f32, f32), group: (f32, f32), pins: impl IntoIterator<Item = (f32, f32)>) -> Option<usize> {
    if x < rail.0 || x > rail.1 || y < group.0 || y > group.1 + DROP_BELOW {
        return None;
    }
    let away = |(top, bottom): (f32, f32)| (f32::midpoint(top, bottom) - y).abs();
    pins.into_iter().map(away).enumerate().min_by(|(_, one), (_, other)| one.total_cmp(other)).map(|(at, _)| at)
}

/// A hidden page still shows while it is open, so that the rail always says where one is, and wherever it could not be
/// brought back: in a small window, and on a linked device that may not change the setting.
pub(super) fn is_page_shown(page: &RailPage, hidden: &[RailPage], open: bool, small: bool, may_hide: bool) -> bool {
    open || small || !may_hide || !hidden.contains(page)
}

pub(super) fn toggle_page(page: &RailPage, hidden: &[RailPage]) -> Vec<RailPage> {
    let mut left: Vec<_> = hidden.iter().filter(|each| *each != page).cloned().collect();
    if left.len() == hidden.len() {
        left.push(page.clone());
    }
    left
}

fn shown(scope: Option<&DeviceScope>, mods: &[Mod], dashboards: &[Dashboard]) -> bool {
    !mods.is_empty() || !is_limited(scope) && !dashboards.is_empty()
}

fn closed(scope: Option<&DeviceScope>, mods: Option<&[Mod]>, dashboards: &[Dashboard]) -> bool {
    !shown(scope, mods.unwrap_or_default(), dashboards) && (mods.is_some() || is_limited(scope))
}

fn dashboards(store: &Store) -> &[Dashboard] {
    store.preferences().and_then(|preferences| preferences.dashboards.as_deref()).unwrap_or_default()
}

/// The dashboards are there once there is a mod or a dashboard; for a linked device, a mod only.
pub fn dashboards_shown(store: &Store) -> bool {
    shown(store.scope(), store.mods(), dashboards(store))
}

/// Their page, left open, has nothing to show any more. The mods are known once the settings are: they come together.
pub fn dashboards_closed(store: &Store) -> bool {
    closed(store.scope(), store.preferences().map(|_| store.mods()), dashboards(store))
}

#[cfg(test)]
mod tests {
    use snowkite_core::protocol::{Dashboard, DeviceScope, Mod, RailPage};

    use super::{closed, is_page_shown, move_onto, pin_at, shown, toggle_page};

    fn ids(names: &str) -> Vec<String> {
        names.split(' ').map(str::to_owned).collect()
    }

    /// moves a pinned mod to the place of another, both ways
    #[test]
    fn moves_a_pinned_mod_to_the_place_of_another_both_ways() {
        let pins = ids("a b c d");
        assert_eq!(move_onto(&pins, "a", "c"), ids("b c a d"));
        assert_eq!(move_onto(&pins, "d", "a"), ids("d a b c"));
        assert_eq!(move_onto(&pins, "b", "b"), pins);
        assert_eq!(move_onto(&pins, "x", "a"), pins);
        assert_eq!(move_onto(&pins, "a", "x"), pins);
    }

    /// hides a page of the rail, except while it is open
    #[test]
    fn hides_a_page_of_the_rail_except_while_it_is_open() {
        let hidden = [RailPage::Tools];
        assert!(is_page_shown(&RailPage::Tools, &[], false, false, true));
        assert!(!is_page_shown(&RailPage::Tools, &hidden, false, false, true));
        assert!(is_page_shown(&RailPage::Tools, &hidden, true, false, true));
        assert_eq!(toggle_page(&RailPage::Tools, &[RailPage::Mods]), [RailPage::Mods, RailPage::Tools]);
        assert_eq!(toggle_page(&RailPage::Tools, &[RailPage::Mods, RailPage::Tools]), [RailPage::Mods]);
    }

    /// shows every page where a hidden one could not be brought back: a small screen, a device that may not change the setting
    #[test]
    fn shows_every_page_where_a_hidden_one_could_not_be_brought_back() {
        let hidden = [RailPage::Tools, RailPage::Automata];
        assert!(is_page_shown(&RailPage::Automata, &hidden, false, true, true));
        assert!(is_page_shown(&RailPage::Automata, &hidden, false, false, false));
    }

    /// takes a carried mod over the width of the rail and a little below the group, nowhere else
    #[test]
    fn takes_a_carried_mod_over_the_width_of_the_rail_and_a_little_below_the_group_nowhere_else() {
        let at = |x, y| pin_at((x, y), (0.0, 56.0), (200.0, 312.0), [(200.0, 236.0), (238.0, 274.0), (276.0, 312.0)]);
        assert_eq!(at(28.0, 250.0), Some(1));
        assert_eq!(at(50.0, 250.0), Some(1));
        assert_eq!(at(28.0, 316.0), Some(2));
        assert_eq!(at(60.0, 250.0), None);
        assert_eq!(at(28.0, 190.0), None);
        assert_eq!(at(28.0, 340.0), None);
        assert_eq!(at(700.0, 400.0), None);
    }

    fn one<T: Default>() -> Vec<T> {
        vec![T::default()]
    }

    /// the dashboards are shown once there is a mod or a dashboard
    #[test]
    fn the_dashboards_are_shown_once_there_is_a_mod_or_a_dashboard() {
        assert!(!shown(None, &[], &[]));
        assert!(shown(None, &one::<Mod>(), &[]));
        assert!(shown(None, &[], &one::<Dashboard>()));
    }

    /// a limited phone needs a mod, a dashboard is not enough
    #[test]
    fn a_limited_phone_needs_a_mod_a_dashboard_is_not_enough() {
        let phone = DeviceScope::default();
        assert!(!shown(Some(&phone), &[], &one::<Dashboard>()));
        assert!(shown(Some(&phone), &one::<Mod>(), &[]));
    }

    /// the open page is left only once the mods are known
    #[test]
    fn the_open_page_is_left_only_once_the_mods_are_known() {
        assert!(!closed(None, None, &[]));
        assert!(closed(None, Some(&[]), &[]));
        assert!(!closed(None, Some(&one::<Mod>()), &[]));
        assert!(closed(Some(&DeviceScope::default()), None, &[]));
    }
}
