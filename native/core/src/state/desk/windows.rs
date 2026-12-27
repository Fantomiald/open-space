//! The windows of the sessions: which are open, where they sit, which has the keyboard.

use super::super::layout::Rect;
use super::super::layout::docking::{self, mod_of_slot, mod_slot};
use super::super::layout::out::{OutTarget, out_key};
use super::super::layout::stack::{self, Columns, DropSlot, FOCUS_TILING as TILING};
use super::super::layout::windows::{FreeLayout, keep_sizes, without_window};
use super::super::teams::graph::LEAD;
use super::{Change, Click, Desk, GridSizes, TeamView, View};

/// The window the app opens at, until it says its own width.
const WIDTH: f64 = 1200.0;

/// `previous`'s floating box, given to `next` that takes its place.
pub(super) fn with_box_of(free: &FreeLayout, previous: &str, next: &str) -> FreeLayout {
    let mut free = free.clone();
    if let Some(rect) = free.boxes.remove(previous) {
        free.boxes.insert(next.to_owned(), rect);
        for id in free.order.iter_mut().filter(|id| *id == previous) {
            next.clone_into(id);
        }
    }
    free
}

impl Desk {
    pub(super) fn width(&self) -> f64 {
        self.width.unwrap_or(WIDTH)
    }
}

impl Click<'_> {
    pub(super) fn max_columns(&self) -> usize {
        stack::max_columns(self.desk.width(), TILING)
    }

    pub(super) fn is_open(&self, id: &str) -> bool {
        self.desk.open.iter().any(|open| open == id)
    }

    fn docked(&self, id: &str) -> bool {
        self.desk.ui.columns.iter().flatten().any(|other| other == id)
    }

    pub(super) fn is_out(&self, key: &str) -> bool {
        self.desk.ui.out.iter().any(|out| out == key)
    }

    /// The window of a session is out on its own: it is brought forward, and the main one stays as it is.
    fn raised_out(&mut self, id: &str) -> bool {
        let key = format!("session:{id}");
        let out = self.is_out(&key);
        if out {
            self.changed(Change::PopOut(key));
        }
        out
    }

    fn run_of(&self, id: &str) -> Option<&str> {
        let session = self.store.sessions().iter().find(|session| session.id == id)?;
        session.team.as_ref().map(|team| team.run_id.as_str())
    }

    /// Puts the windows where told. What is no longer docked nor floating is no longer open.
    pub fn arrange(&mut self, columns: Columns, free: Option<FreeLayout>) {
        let desk = &mut *self.desk;
        // placed: what was kept from the last start has had its say
        desk.saved = None;
        let free = free.unwrap_or_else(|| desk.ui.free.clone());
        let open: Vec<String> = docking::open_sessions(&columns, &free).into_iter().map(str::to_owned).collect();
        let sizes = keep_sizes(&desk.ui.columns, &columns, desk.ui.grid_sizes.as_ref());
        let grid = desk.ui.columns != columns || desk.ui.free != free || desk.ui.grid_sizes != sizes;
        let shown = desk.open != open;
        desk.ui.zoomed = desk.ui.zoomed.take().filter(|id| open.len() > 1 && open.contains(id));
        desk.ui.launcher_open &= !columns.is_empty();
        let before = std::mem::replace(&mut desk.open, open);
        (desk.ui.columns, desk.ui.free, desk.ui.grid_sizes) = (columns, free, sizes);
        desk.hold();
        // other sessions shown are told as such; a move of the same ones as their grid
        if shown {
            self.changed(Change::Shown);
        } else if grid {
            self.changed(Change::Grid);
        }
        self.follow_windows(&before);
    }

    /// The window a session shows in when its pipeline is on what the agents say together: the one its run already has,
    /// else its lead's.
    fn room_of(&self, id: &str) -> String {
        let run = self.run_of(id).filter(|run| self.desk.ui.team_view(run) == TeamView::Salon);
        let shown = run.and_then(|run| self.desk.open.iter().find(|open| self.run_of(open) == Some(run)));
        let lead = || {
            run.and_then(|run| self.store.sessions().iter().find(|session| session.team.as_ref().is_some_and(|team| team.run_id == run && team.member == LEAD)))
                .map(|session| &session.id)
        };
        shown.or_else(lead).map_or(id, String::as_str).to_owned()
    }

    /// One of the open sessions takes the keyboard.
    pub fn focus(&mut self, id: &str) {
        self.focus_again(id);
        if self.is_open(id) {
            self.store.mark_seen(id, !self.desk.away, true, self.effects);
        }
    }

    /// The keyboard is given back where it was, by no act of the user: a session marked as unread stays so.
    pub(super) fn focus_again(&mut self, id: &str) {
        if !self.is_open(id) {
            return;
        }
        let previous = self.desk.focused.replace(id.to_owned());
        let came = previous.as_deref() != Some(id);
        if came {
            if let Some(left) = previous.filter(|left| !self.desk.ui.panel(left).kept()) {
                self.desk.ui.views.remove(&left);
            }
            self.desk.ui.search_open = false;
            self.changed(Change::Shown);
        }
        self.visit(id, came);
        self.mark_seen(id);
    }

    fn unfocus(&mut self) {
        if let Some(left) = self.desk.focused.take() {
            self.desk.ui.views.remove(&left);
            self.desk.ui.search_open = false;
            self.changed(Change::Shown);
        }
    }

    pub(super) fn mark_seen(&mut self, id: &str) {
        let here = !self.desk.away;
        self.store.mark_seen(id, here, false, self.effects);
    }

    /// The user has read this session, one marked as unread too, without opening it.
    pub fn read(&mut self, id: &str) {
        self.store.mark_seen(id, true, true, self.effects);
    }

    /// Follows the conversation of a session that is not open, while a card shows its last answer.
    pub fn peek(&mut self, id: Option<&str>) {
        self.desk.peeked = id.map(str::to_owned);
    }

    /// Opens this session alone (none: none); the docked mods stay. In tabs, those of every window gather in its own.
    pub fn select(&mut self, id: Option<&str>) {
        if let Some(id) = id
            && self.desk.tabbed()
        {
            self.set_tabs(self.desk.tabs.gathered(id, self.desk.focused.as_deref()));
        }
        let mods = docking::mods_only(&self.desk.ui.columns);
        self.desk.ui.zoomed = None;
        let columns = match id {
            Some(id) => stack::add_to(&mods, id, self.max_columns(), TILING).unwrap_or_else(|| vec![vec![id.to_owned()]]),
            None => mods,
        };
        self.arrange(columns, Some(FreeLayout::default()));
        match id {
            Some(id) => self.focus(id),
            None => self.unfocus(),
        }
    }

    /// A pipeline was launched: its lead opens, in a tab of its own that stays.
    pub fn open_launched(&mut self, lead: &str) {
        if self.desk.tabbed() {
            self.open_tab(lead, true);
        } else {
            self.select(Some(lead));
        }
    }

    /// A click on the background: what is docked in the grid closes, conversations and mods; what floats stays.
    pub fn clear_desk(&mut self) {
        self.desk.ui.zoomed = None;
        let mods: Vec<String> = docking::mods_in(&self.desk.ui.columns).into_iter().map(str::to_owned).collect();
        for id in mods {
            self.close_mod(&id);
        }
        self.arrange(Columns::new(), None);
        match self.desk.open.last().cloned() {
            Some(id) => self.focus(&id),
            None => self.unfocus(),
        }
    }

    /// A click on a session: brought forward if it is open, else beside the open ones while there is room, else in
    /// the place of the one the keyboard is in. A pipeline shown as a whole has one window for all its agents.
    pub fn show(&mut self, id: &str) {
        self.uncover();
        if self.raised_out(id) {
            return;
        }
        let id = self.room_of(id);
        if self.desk.tabbed() {
            self.open_tab(&id, false);
            return;
        }
        if self.is_open(&id) {
            if self.desk.ui.zoomed.as_ref().is_some_and(|zoomed| *zoomed != id) {
                self.zoom(None);
            }
            self.focus(&id);
            return;
        }
        let focused = self.desk.focused.clone();
        let beside = focused.as_ref().and_then(|_| stack::add_to(&self.desk.ui.columns, &id, self.max_columns(), TILING));
        if let Some(columns) = beside {
            self.desk.ui.zoomed = None;
            self.arrange(columns, None);
            self.focus(&id);
            return;
        }
        // no room left: the window in use, or the first docked session when that one floats
        let replaced = focused.filter(|focused| self.docked(focused));
        let replaced = replaced.or_else(|| docking::sessions_in(&self.desk.ui.columns).first().map(|id| (*id).to_owned()));
        let Some(replaced) = replaced.filter(|_| self.desk.open.len() >= 2) else {
            self.select(Some(&id));
            return;
        };
        self.desk.ui.zoomed = None;
        let columns = stack::replace_in(&self.desk.ui.columns, &replaced, &id);
        self.arrange(columns, None);
        self.focus(&id);
    }

    /// The session alone, its pipeline on what the agents say together.
    pub fn show_alone(&mut self, id: &str) {
        self.uncover();
        if self.raised_out(id) {
            return;
        }
        if let Some(run) = self.run_of(id).map(str::to_owned) {
            self.desk.ui.team_views.insert(run, TeamView::Salon);
        }
        let id = self.room_of(id);
        self.select(Some(&id));
    }

    /// A page over the sessions goes, for the one asked for to be seen.
    fn uncover(&mut self) {
        let ui = &self.desk.ui;
        if ui.recap_open || ui.mod_page.is_some() || ui.addons.is_some() {
            self.set_view(View::Focus);
        }
    }

    /// Adds the session beside the open ones (nothing when there is no room left), or takes it out.
    pub fn toggle_open(&mut self, id: &str) {
        if self.raised_out(id) {
            return;
        }
        if self.desk.focused.is_none() {
            self.select(Some(id));
        } else if self.desk.tabbed() {
            self.tab_apart(id);
        } else if self.is_open(id) {
            if self.desk.open.len() > 1 {
                self.close(id);
            }
        } else if let Some(columns) = stack::add_to(&self.desk.ui.columns, id, self.max_columns(), TILING) {
            self.desk.ui.zoomed = None;
            self.arrange(columns, None);
            self.focus(id);
        }
    }

    /// One of several open sessions alone for a while, the others kept in their place.
    pub fn zoom(&mut self, id: Option<&str>) {
        let zoomed = id.filter(|id| self.desk.open.len() > 1 && self.is_open(id)).map(str::to_owned);
        if self.desk.ui.zoomed != zoomed {
            self.desk.ui.zoomed = zoomed;
            self.changed(Change::Grid);
        }
    }

    /// Takes a window away: in tabs, its own join the window before it.
    pub fn close_window(&mut self, id: &str) {
        if !self.is_open(id) {
            return;
        }
        let columns = &self.desk.ui.columns;
        let docked: Columns =
            columns.iter().map(|column| column.iter().filter(|id| mod_of_slot(id).is_none()).cloned().collect::<Vec<_>>()).filter(|column| !column.is_empty()).collect();
        let next = if self.desk.focused.as_deref() == Some(id) {
            let under = docking::sessions_in(&docked).contains(&id).then(|| stack::next_focus(&docked, id)).flatten();
            under.map(str::to_owned).or_else(|| self.desk.open.iter().rfind(|other| *other != id).cloned())
        } else {
            self.desk.focused.clone()
        };
        let free = without_window(&self.desk.ui.free, id);
        let columns = stack::remove_from(&self.desk.ui.columns, id, TILING);
        self.arrange(columns, Some(free));
        match next {
            Some(next) => self.focus(&next),
            None => self.select(None),
        }
        self.desk.ui.views.remove(id);
    }

    /// A docked window (a session, or `mod:<id>`) dragged to another place of the grid.
    pub fn move_window(&mut self, id: &str, to: DropSlot) {
        let columns = stack::move_in(&self.desk.ui.columns, id, to, self.max_columns(), TILING);
        self.arrange(columns, None);
    }

    pub fn resize_grid(&mut self, sizes: Option<GridSizes>) {
        if self.desk.ui.grid_sizes != sizes {
            self.desk.ui.grid_sizes = sizes;
            self.changed(Change::Grid);
        }
    }

    /// A window floating, moved or resized (in fractions of its area): out of the grid, in front of the others.
    pub fn place_window(&mut self, id: &str, rect: Rect) {
        if self.is_out(&format!("session:{id}")) {
            return;
        }
        let (columns, free) = docking::float(&self.desk.ui.columns, &self.desk.ui.free, id, rect, TILING);
        self.arrange(columns, Some(free));
    }

    /// A floating window docked at `to`, or the first place with room; false when there is none, and it floats on.
    pub fn dock_window(&mut self, id: &str, to: Option<DropSlot>) -> bool {
        let Some(columns) = docking::dock(&self.desk.ui.columns, id, to, self.max_columns(), TILING) else { return false };
        let free = docking::unfloat(&self.desk.ui.free, id);
        self.arrange(columns, Some(free));
        true
    }

    /// A docked mod's window out of the grid.
    pub fn undock_mod(&mut self, id: &str) {
        let slot = mod_slot(id);
        if self.docked(&slot) {
            let columns = stack::remove_from(&self.desk.ui.columns, &slot, TILING);
            self.arrange(columns, None);
        }
    }

    /// Every floating window docked where there is room.
    pub fn tidy_windows(&mut self) {
        let ui = &self.desk.ui;
        let floating = ui.open_mods.iter().filter(|id| !self.docked(&mod_slot(id)) && !self.is_out(&format!("mod:{id}")));
        let floating: Vec<String> = floating.filter(|id| self.store.mods().iter().any(|found| found.id == **id)).map(|id| mod_slot(id)).collect();
        let (columns, free) = docking::tidy_all(&ui.columns, &ui.free, &floating, self.max_columns(), TILING);
        self.desk.ui.zoomed = None;
        self.arrange(columns, Some(free));
    }

    /// A floating window in front of the others.
    pub fn raise_window(&mut self, id: &str) {
        let free = &mut self.desk.ui.free;
        if free.order.last().is_some_and(|last| last == id) || !free.boxes.contains_key(id) {
            return;
        }
        free.order.retain(|other| other != id);
        free.order.push(id.to_owned());
        self.changed(Change::Grid);
    }

    /// The window is this wide: what no longer fits closes.
    pub fn resized(&mut self, width: f64) {
        self.desk.width = Some(width);
        let max = self.max_columns();
        if self.desk.tabbed() {
            self.fit_tabs();
            return;
        }
        let columns = stack::fit_columns(&self.desk.ui.columns, max, TILING);
        if columns == self.desk.ui.columns {
            return;
        }
        // the sessions with no room left close; the mods float instead
        let gone: Vec<String> = docking::sessions_in(&self.desk.ui.columns).into_iter().filter(|id| !columns.iter().flatten().any(|kept| kept == id)).map(str::to_owned).collect();
        for id in gone {
            self.close(&id);
        }
        let columns = stack::fit_columns(&self.desk.ui.columns, max, TILING);
        self.arrange(columns, None);
    }

    /// The same as [`Self::team_tab`] in the window taken out for `window`: it goes to another of the run's sessions, and
    /// those of the main window stay as they are.
    pub fn team_tab_alone(&mut self, run: &str, window: &str, to: Option<&str>, lead: &str) {
        if !self.is_out(&out_key(&OutTarget::Session { session_id: window.to_owned() })) {
            return;
        }
        let (target, view) = to.map_or((lead, TeamView::Salon), |to| (to, TeamView::Agent));
        self.desk.ui.team_views.insert(run.to_owned(), view);
        self.desk.ui.alone.insert(window.to_owned(), target.to_owned());
        self.desk.hold();
        self.changed(Change::Views);
        self.changed(Change::Out);
        self.store.mark_seen(target, !self.desk.away, true, self.effects);
    }

    /// A pipeline's window goes to what its agents say together (`to` none, its lead's) or to one of its sessions, in
    /// the place of `from`.
    pub fn team_tab(&mut self, run: &str, from: &str, to: Option<&str>, lead: &str) {
        let target = to.unwrap_or(lead);
        let view = if to.is_none() { TeamView::Salon } else { TeamView::Agent };
        self.desk.ui.team_views.insert(run.to_owned(), view);
        self.changed(Change::Views);
        if target == from && self.is_open(target) {
            if self.desk.ui.zoomed.as_ref().is_some_and(|zoomed| zoomed != target) {
                self.zoom(None);
            }
            self.focus(target);
            return;
        }
        if self.is_open(from) && !self.is_open(target) {
            let zoomed = self.desk.ui.zoomed.as_deref() == Some(from);
            let columns = stack::replace_in(&self.desk.ui.columns, from, target);
            let free = with_box_of(&self.desk.ui.free, from, target);
            self.arrange(columns, Some(free));
            if zoomed {
                self.zoom(Some(target));
            }
            self.focus(target);
            return;
        }
        self.show(target);
        if from != target && self.is_open(from) {
            self.close(from);
        }
    }
}
