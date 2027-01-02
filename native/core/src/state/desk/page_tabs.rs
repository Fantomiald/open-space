//! The pages open as tabs beside those of the sessions (`src/state/page-tabs.ts`): each by its name in the rail, a mod on
//! the whole page by `mod:<id>`.

use super::super::layout::docking::{mod_of_slot, mod_slot};
use super::{AddonsPage, Change, Click, Ui, View};
use crate::protocol::RailPage;

impl Ui {
    /// The tab of the page over the sessions; none for the recap, which has none.
    pub fn page_shown(&self) -> Option<String> {
        if let Some(id) = &self.mod_page {
            return Some(mod_slot(id));
        }
        let page = match self.addons {
            _ if self.recap_open => return None,
            Some(AddonsPage::Tools) => RailPage::Tools,
            Some(AddonsPage::Mods) => RailPage::Mods,
            None if self.view == View::Dashboards => RailPage::Dashboards,
            None if self.view == View::Swarm => RailPage::Swarm,
            None if self.teams_open => RailPage::Pipelines,
            None if self.automata_open => RailPage::Automata,
            None => return None,
        };
        Some(page.as_str().to_owned())
    }
}

/// `tabs` once `shown` is open too.
pub(super) fn with_page(tabs: &[String], shown: Option<&str>) -> Option<Vec<String>> {
    let shown = shown.filter(|shown| !tabs.iter().any(|tab| tab == shown))?;
    Some(tabs.iter().cloned().chain([shown.to_owned()]).collect())
}

/// Where closing `tab` goes: the one after it, else the one before.
pub(super) fn after_page<'a>(tabs: &'a [String], tab: &str) -> Option<&'a String> {
    let at = tabs.iter().position(|each| each == tab)?;
    tabs.get(at + 1).or_else(|| at.checked_sub(1).and_then(|before| tabs.get(before)))
}

impl Click<'_> {
    /// Shows the page of a tab.
    pub fn show_page_tab(&mut self, tab: &str) {
        if let Some(id) = mod_of_slot(tab) {
            self.open_mod_page(Some(id));
            return;
        }
        match RailPage::from(tab) {
            RailPage::Pipelines => self.open_teams(true, None),
            RailPage::Automata => self.open_automata(true, None, None, false),
            RailPage::Tools => self.open_addons(Some(AddonsPage::Tools)),
            RailPage::Mods => self.open_addons(Some(AddonsPage::Mods)),
            RailPage::Dashboards => self.set_view(View::Dashboards),
            RailPage::Swarm => self.set_view(View::Swarm),
            _ => {}
        }
    }

    /// The sessions again, in the place of the page over them.
    pub fn show_sessions(&mut self) {
        if self.desk.ui.sessions_covered() {
            self.set_view(View::Focus);
        }
    }

    /// Closes the tab of a page; the one shown gives its place to the sessions open, else to the tab beside it.
    pub fn close_page_tab(&mut self, tab: &str) {
        let next = after_page(&self.desk.ui.page_tabs, tab).cloned();
        let was_shown = self.desk.ui.page_shown().as_deref() == Some(tab);
        self.desk.ui.page_tabs.retain(|each| each != tab);
        self.changed(Change::Pages);
        if !was_shown {
            return;
        }
        match next.filter(|_| self.desk.focused.is_none()) {
            Some(next) => self.show_page_tab(&next),
            None => self.show_sessions(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(all: &[&str]) -> Vec<String> {
        all.iter().map(|tab| (*tab).to_owned()).collect()
    }

    #[test]
    fn a_page_opens_one_tab_and_the_recap_none() {
        assert_eq!(with_page(&tabs(&["tools"]), Some("mods")), Some(tabs(&["tools", "mods"])));
        assert_eq!(with_page(&tabs(&["tools", "mods"]), Some("tools")), None);
        assert_eq!(with_page(&tabs(&["tools"]), None), None);
        let mut ui = Ui { teams_open: true, ..Ui::default() };
        assert_eq!(ui.page_shown().as_deref(), Some("pipelines"));
        ui.mod_page = Some("costs".into());
        assert_eq!(ui.page_shown().as_deref(), Some("mod:costs"));
        assert_eq!(Ui { recap_open: true, ..Ui::default() }.page_shown(), None);
    }

    #[test]
    fn a_tab_closed_gives_its_place_to_the_one_beside_it() {
        let all = tabs(&["pipelines", "automata", "mods"]);
        assert_eq!(after_page(&all, "automata").map(String::as_str), Some("mods"));
        assert_eq!(after_page(&all, "mods").map(String::as_str), Some("automata"));
        assert_eq!(after_page(&all[..1], "pipelines"), None);
    }
}
