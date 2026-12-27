//! The usage panel of the settings (`src/command/UsagePanel.tsx`): what Claude Code used on this computer, by day, model
//! and project, and the week told back. The sums are the core's, `state::accounts::usage`.

mod days;
mod look;
mod overview;
mod rewind;
#[cfg(test)]
mod tests;

use std::cell::OnceCell;

use rune::{Cx, El, LiveRegion, Tx, col, el, row, text};
use snowkite_core::help::format;
use snowkite_core::protocol::ClientMessage;
use snowkite_core::state::accounts::usage::{Metric, PERIODS, Span};
use snowkite_core::state::desk::{self, SettingsSection};
use snowkite_core::state::{Change, accounts, store};
use snowkite_core::words::t;

use crate::kit::{Choice, icon_button, segmented};
use crate::theme::sizes;
use crate::{Place, Snowkite, icons};

use look::Look;

/// The row of the settings' search that leads to the week.
const REWIND: &str = "rewind";

#[derive(Default)]
pub struct Usage {
    /// it is in sight: the costs are asked for each time it comes
    shown: bool,
    /// the row a search led to
    row: Option<String>,
    /// the records are being read again, since the button was pressed
    refreshing: bool,
    /// the week told back, in place of the overview
    week: bool,
    chosen: Chosen,
    /// worked out once for a report and what is chosen: the prices of three months are not looked up at each frame
    figures: OnceCell<overview::Figures>,
    told: OnceCell<rewind::Told>,
}

/// What is chosen in a tab, let go when it closes.
struct Chosen {
    metric: Metric,
    period: Span<'static>,
    open_day: Option<String>,
    all_days: bool,
    /// the first day of the week told back, none for this one
    monday: Option<String>,
    /// the column pointed at, by the key of its chart
    column: Option<(&'static str, usize)>,
    /// the hour pointed at, and its day
    cell: Option<(usize, usize)>,
}

impl Default for Chosen {
    fn default() -> Self {
        Self { metric: Metric::Cost, period: Span::Last(30), open_day: None, all_days: false, monday: None, column: None, cell: None }
    }
}

impl Usage {
    /// What was worked out is so no more.
    fn stale(&mut self) {
        self.figures.take();
        self.told.take();
    }

    fn turn_to(&mut self, week: bool) {
        self.week = week;
        self.chosen = Chosen::default();
        self.stale();
    }
}

/// False when it could not leave: the user was told why.
fn ask(app: &mut Snowkite, fresh: Option<bool>, tx: &mut Tx) -> bool {
    app.act(tx, |desk| desk.send(&ClientMessage::Costs { fresh }))
}

fn refresh(app: &mut Snowkite, tx: &mut Tx) {
    app.usage.refreshing = ask(app, Some(true), tx);
}

impl Place for Usage {
    fn changed(app: &mut Snowkite, change: &Change, tx: &mut Tx) {
        match change {
            Change::Desk(desk::Change::Dialogs) => {
                let ui = app.state.desk.ui();
                let (shown, row) = (ui.settings_open && ui.settings_section == SettingsSection::Usage, ui.settings_row.clone());
                let (opens, led) = (shown && !app.usage.shown, app.usage.row != row && row.as_deref() == Some(REWIND));
                if opens {
                    app.usage = Self::default();
                }
                app.usage.shown = shown;
                app.usage.row = row;
                if shown && led {
                    app.usage.turn_to(true);
                }
                if opens {
                    ask(app, None, tx);
                }
            }
            Change::Accounts(accounts::Change::Costs) => {
                let scanning = app.state.accounts.costs().is_none_or(|report| report.scanning);
                app.usage.refreshing &= scanning;
                app.usage.stale();
            }
            Change::Store(store::Change::Server) => {
                // what was being read went with the server: asked again once it is back
                app.usage.refreshing = false;
                if app.usage.shown && !app.state.store.gone() {
                    ask(app, None, tx);
                }
            }
            _ => {}
        }
    }

    fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
        let look = Look::of(app, cx);
        let words = &t().usage;
        let c = &look.theme.colors;
        let report = app.state.accounts.costs();
        let scanning = report.is_none_or(|report| report.scanning);
        let busy = app.usage.refreshing || scanning && !app.state.store.gone();

        let tabs = [("overview", words.tabs.overview), (REWIND, words.tabs.rewind)].map(|(id, name)| Choice::new(id, name));
        let tabs = segmented("usage-tab", words.tabs_label, tabs.into(), Some(usize::from(app.usage.week))).tabs();
        let tabs = tabs.on_choose(|app: &mut Snowkite, at, _: &mut Tx| {
            if app.usage.week != (at == 1) {
                app.usage.turn_to(at == 1);
            }
        });
        let said = match report {
            None => words.loading.to_owned(),
            Some(report) if report.scanning => words.scanning.to_owned(),
            Some(report) => (words.updated)(&format::clock(look.locale, look.clock, &look.zone, report.generated_at as i64)),
        };
        let updated = look.small(said.clone()).truncate().shrink().key("usage-updated").role("status").label(said).live_region(LiveRegion::Polite);
        let again = icon_button("usage-refresh", words.refresh, icons::refresh()).busy(busy).on_press(refresh).build(look.theme);
        let status = row().grow(1.0).min_w(0.0).gap(12.0).items_center().child(updated).child(again);
        let bar = if look.narrow {
            col().w_full().gap(12.0).child(tabs.spread().build(look.theme)).child(status.w_full().justify_between())
        } else {
            row().w_full().gap(12.0).items_center().child(tabs.build(look.theme)).child(status.justify_end())
        };

        let mut panel = col().key("usage").w_full().min_w(0.0).gap(sizes::GAP).child(bar);
        panel = match report {
            None => panel.child(el().w_full().h(320.0).radius(sizes::RADIUS_LG).fill(c.work).a11y_hidden()),
            Some(report) if report.models.is_empty() && report.agents.as_ref().is_none_or(Vec::is_empty) && !report.scanning => {
                let empty = text(words.empty).font(sizes::BODY).color(c.text_muted).wrap().align(rune::Align::Center);
                panel.child(col().w_full().padding(24.0).items_center().radius(sizes::RADIUS_LG).border(1.0, c.line).child(empty))
            }
            Some(report) if app.usage.week => panel.children(rewind::view(&look, report, cx)),
            Some(report) => panel.children(overview::view(&look, report, cx)),
        };
        let panel = panel.child(look.small(words.note.to_owned()).wrap());
        let around = col().w_full().pt(16.0);
        if look.phone { around.px(24.0).child(panel) } else { around.child(panel) }
    }
}

/// The place of a period among those offered.
fn place_of(period: Span) -> Option<usize> {
    PERIODS.iter().position(|each| *each == period)
}
