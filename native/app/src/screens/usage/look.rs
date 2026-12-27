//! What the overview and the week are both made of: tiles, cards, lists, the charts and their colours.

use std::collections::BTreeMap;

use rune::{Color, Cx, El, Shadow, TextStyle, col, el, row, text};
use snowkite_core::help::format::{self, ClockFormat, Locale, TimeZone};
use snowkite_core::protocol::{TimeFormat, Tokens};
use snowkite_core::rules::usage::{model_name, total_tokens};
use snowkite_core::state::accounts::usage::{Metric, OTHERS, SERIES_SLOTS, Spending, measure};
use snowkite_core::state::list::labels::{Words, locale};
use snowkite_core::words::t;

use crate::kit::chart::{Bar, BarChart};
use crate::kit::digits;
use crate::kit::frames::line;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

/// The widest window where everything goes one under the other.
const NARROW: f32 = 960.0;
/// The widest where the settings leave no room on the sides.
const PHONE: f32 = 640.0;

pub struct Look<'a> {
    pub app: &'a Snowkite,
    pub theme: &'a Theme,
    pub locale: Locale,
    pub clock: ClockFormat,
    pub zone: TimeZone,
    pub narrow: bool,
    pub phone: bool,
    /// what the panel takes, 0 before it was laid out
    pub width: f32,
}

impl<'a> Look<'a> {
    pub fn of(app: &'a Snowkite, cx: &Cx<Snowkite>) -> Self {
        let clock = match app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref()) {
            Some(TimeFormat::H12) => ClockFormat::H12,
            Some(TimeFormat::H24) => ClockFormat::H24,
            _ => ClockFormat::Auto,
        };
        let (window, width) = (cx.window_width(), cx.layout_size("usage").map_or(0.0, |[width, _]| width));
        Self { app, theme: &app.look.theme, locale: locale(), clock, zone: TimeZone::system(), narrow: window <= NARROW, phone: window <= PHONE, width }
    }

    pub fn small(&self, words: String) -> El {
        digits(text(words).font(sizes::SMALL).color(self.theme.colors.text_muted))
    }

    pub fn dollars(&self, amount: f64) -> String {
        format::dollars(self.locale, amount, false)
    }

    pub fn tokens(&self, count: u64) -> String {
        format::tokens(self.locale, count)
    }

    pub fn tokens_of(&self, tokens: &Tokens) -> String {
        (t().usage.tokens_short)(&self.tokens(total_tokens(tokens)))
    }

    pub fn minutes(&self, minutes: f64) -> String {
        format::minutes(&Words, minutes)
    }

    /// Each kind of tokens, in one line.
    pub fn detail(&self, tokens: &Tokens) -> String {
        let written = tokens.cache_write_5m + tokens.cache_write_1h;
        (t().usage.tokens_detail)(&self.tokens(tokens.input), &self.tokens(tokens.output), &self.tokens(written), &self.tokens(tokens.cache_read))
    }

    pub fn card(&self, name: &str, inside: impl IntoIterator<Item = El>) -> El {
        let inside = col().w_full().pt(16.0).gap(12.0).children(inside);
        col().key(format!("usage-card-{name}")).w_full().min_w(0.0).role("region").label(name.to_owned()).child(line(self.theme)).child(inside)
    }

    pub fn eyebrow(&self, name: &str) -> El {
        let font = TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD).lh(sizes::TEXT_XS * sizes::LEADING);
        text(name.to_owned()).font(font).color(self.theme.colors.text_secondary).wrap().role("heading")
    }

    pub fn nothing(&self) -> El {
        let words = text(t().usage.empty_period).font(sizes::BODY).color(self.theme.colors.text_muted);
        row().w_full().py(16.0).justify_center().child(words)
    }

    /// Two cards side by side, one under the other in a narrow window.
    pub fn split(&self, cards: [El; 2]) -> El {
        if self.narrow {
            return col().w_full().gap(sizes::GAP).children(cards);
        }
        row().w_full().gap(32.0).items_start().children(cards.map(|card| card.grow(1.0).flex_basis(0.0)))
    }

    /// Of equal widths, `least` points or more, as many a line as there is room for.
    pub fn cells(&self, cells: Vec<El>, least: f32) -> El {
        let room = ((self.width + 16.0) / (least + 16.0)) as usize;
        let across = if self.width > 0.0 { room.clamp(1, cells.len().max(1)) } else { cells.len() };
        grid(cells, across, 16.0, 12.0)
    }

    pub fn tile(&self, icon: El, name: &str, value: String, hint: Option<String>, small: bool) -> El {
        let c = &self.theme.colors;
        let icon = (!small).then(|| icons::sized(icon, sizes::ICON_MD).color(c.text_muted));
        let name = text(name.to_owned()).font(sizes::LABEL).color(c.text_muted).wrap().shrink();
        let size = if small { sizes::TEXT_LG } else { sizes::TEXT_XL };
        let value = digits(text(value).font(TextStyle::new(size, sizes::SEMIBOLD).lh(size * 1.25)).color(c.text)).truncate();
        let edge = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color: c.tint_2, inset: true };
        let ground = col().gap(4.0).radius(sizes::RADIUS_MD).fill(c.node).box_shadow(edge);
        let ground = if self.narrow { ground.px(12.0).py(8.0) } else { ground.px(16.0).py(12.0) };
        ground.child(row().gap(8.0).items_center().children(icon).child(name)).child(value).children(hint.map(|hint| self.small(hint).wrap()))
    }

    pub fn tiles(&self, tiles: Vec<El>) -> El {
        let across = if tiles.len() == 3 {
            3
        } else if self.narrow {
            2
        } else if tiles.len() == 4 {
            4
        } else {
            3
        };
        grid(tiles, across, sizes::GAP, sizes::GAP)
    }

    /// What each was spent on, the largest first, with a bar of its share of the largest.
    pub fn ranking(&self, name: &str, rows: Vec<Rank>) -> El {
        if rows.is_empty() {
            return self.nothing();
        }
        let c = &self.theme.colors;
        let most = rows.iter().map(|one| one.cost).fold(0.0, f64::max);
        let all = rows.into_iter().enumerate().map(|(at, one)| {
            let part = if most > 0.0 { (one.cost / most) as f32 } else { 0.0 };
            let filled = el().h_full().w_frac(part).min_w(2.0).radius(2.0).fill(one.color.unwrap_or(c.text_muted));
            let meter = el().w(72.0).h(4.0).radius(2.0).clip_rounded(2.0).fill(c.chart_grid).child(filled).a11y_hidden();
            let title = row().w_full().min_w(0.0).gap(8.0).items_center().child(one.mark).child(one.title);
            self.ranked(at, title, one.detail, Some(meter), one.price, one.share)
        });
        col().w_full().role("list").label(name.to_owned()).children(all)
    }

    /// A line of such a list.
    pub fn ranked(&self, at: usize, title: El, detail: String, meter: Option<El>, price: String, share: Option<String>) -> El {
        let c = &self.theme.colors;
        let words = col().grow(1.0).flex_basis(0.0).min_w(0.0).gap(2.0).child(title).child(self.small(detail).truncate());
        let price = digits(text(price).font(medium()).color(c.text));
        let price = col().items_end().child(price).children(share.map(|share| self.small(share)));
        let line_of = row().w_full().py(8.0).gap(12.0).items_center().child(words).children(meter).child(price);
        col().w_full().role("listitem").children((at > 0).then(|| el().w_full().h(1.0).fill(c.border))).child(line_of)
    }

    /// The name of a model or of a project in a list.
    pub fn title(&self, name: String) -> El {
        text(name).font(medium()).color(self.theme.colors.text).truncate().shrink().min_w(0.0)
    }

    /// The panel has colours of its own, those of the states: `.cp-usage` in `src/design/redesign-settings.css`.
    fn slots(&self) -> [Color; SERIES_SLOTS] {
        let c = &self.theme.colors;
        // but where a style chose its second one
        let second = self.theme.series()[1];
        [c.accent, if second == c.series_1 { c.working } else { second }, c.compact, c.reply]
    }

    /// The colours of the charts: the four models that cost most, then the others if there are.
    pub fn colors(&self, series: &[String]) -> Vec<Color> {
        let others = (series.len() > SERIES_SLOTS).then_some(self.theme.colors.idle);
        self.slots().into_iter().take(series.len()).chain(others).collect()
    }

    pub fn color_of(&self, series: &[String], model: &str) -> Color {
        let place = series.iter().take(SERIES_SLOTS).position(|each| each == model);
        place.map_or(self.theme.colors.idle, |place| self.slots()[place])
    }

    pub fn legend(&self, series: &[String]) -> El {
        let c = &self.theme.colors;
        let one = |(slot, color): (&str, Color)| {
            let name = text(slot_name(slot)).font(sizes::SMALL).color(c.text_muted);
            row().gap(8.0).items_center().role("listitem").child(dot(color)).child(name)
        };
        row().w_full().flex_wrap().gaps(4.0, 16.0).role("list").children(slots(series).into_iter().zip(self.colors(series)).map(one))
    }

    /// How much of a measure, as its cards write it.
    pub fn measured(&self, amount: f64, metric: Metric) -> String {
        match metric {
            Metric::Cost => self.dollars(amount),
            Metric::Tokens => self.tokens(amount as u64),
        }
    }

    /// A chart of what was spent, by model. A column says it in its card, and when it is read out.
    pub fn spent(&self, chart: Chart, columns: Vec<(String, String, &BTreeMap<String, Spending>)>, series: &[String], metric: Metric, cx: &Cx<Snowkite>) -> El {
        let colors = self.colors(series);
        let slots = slots(series);
        let columns = columns.into_iter().map(|(title, label, spent)| {
            let values: Vec<f64> = slots.iter().map(|slot| measure(spent.get(*slot), metric)).collect();
            let there = || values.iter().zip(&slots).zip(&colors).filter(|((value, _), _)| **value > 0.0);
            let mut lines: Vec<Line> = there().map(|((value, slot), color)| (Some(*color), slot_name(slot), self.measured(*value, metric))).collect();
            if lines.len() != 1 {
                lines.push((None, t().usage.total.to_owned(), self.measured(values.iter().sum(), metric)));
            }
            Column { title, label, values, lines }
        });
        let axis = |value: f64| match metric {
            Metric::Cost => format::dollars(self.locale, value, true),
            Metric::Tokens => self.tokens(value as u64),
        };
        self.columns(chart, columns.collect(), &colors, axis, cx)
    }

    pub fn columns(&self, chart: Chart, columns: Vec<Column>, colors: &[Color], axis: impl Fn(f64) -> String, cx: &Cx<Snowkite>) -> El {
        let Chart { key, name, label_width } = chart;
        let bars = columns.iter().map(|column| Bar::new(column.label.clone(), column.values.clone())).collect();
        let pointed = self.app.usage.chosen.column.filter(|(at, _)| *at == key).map(|(_, column)| column);
        let said = |at: usize| {
            let lines: Vec<String> = columns[at].lines.iter().map(|(_, name, value)| format!("{name} {value}")).collect();
            format!("{}: {}", columns[at].title, lines.join(", "))
        };
        let pointing = move |app: &mut Snowkite, column: Option<usize>| app.usage.chosen.column = column.map(|column| (key, column));
        let chart = BarChart::new(key, name, bars, colors, pointed).label_width(label_width).format(axis);
        chart.describe(|at| self.told(&columns[at])).said(said).on_hover(pointing).build(self.theme, cx)
    }

    /// The card of a column pointed at.
    fn told(&self, column: &Column) -> El {
        let c = &self.theme.colors;
        let title = text(column.title.clone()).font(sizes::STRONG).color(c.text);
        let lines = column.lines.iter().map(|(color, name, value)| {
            let value = digits(text(value.clone()).font(sizes::LABEL).color(c.text));
            let name = text(name.clone()).font(sizes::SMALL).color(c.text_muted);
            row().w_full().gap(8.0).items_center().children(color.map(dot)).child(name).child(row().grow(1.0).pl(12.0).justify_end().child(value))
        });
        let last = column.lines.len() - 1;
        let lines = lines.enumerate().flat_map(|(at, one)| {
            // the total, under what it adds up
            let edge = (at == last && at > 0).then(|| el().w_full().h(1.0).mt(2.0).mb(2.0).fill(c.border));
            edge.into_iter().chain([one])
        });
        col().w_full().gap(2.0).child(title).children(lines)
    }
}

/// A line of the card of a column: its colour, its name and its value.
type Line = (Option<Color>, String, String);

pub struct Chart<'a> {
    /// what names it among those pointed at
    pub key: &'static str,
    pub name: &'a str,
    /// the room a label under the axis needs
    pub label_width: f32,
}

pub struct Column {
    /// in full, for its card
    pub title: String,
    /// under the axis
    pub label: String,
    pub values: Vec<f64>,
    pub lines: Vec<Line>,
}

/// A line of a list of spendings.
pub struct Rank {
    pub color: Option<Color>,
    /// before its title: the colour of a model, the icon of a folder
    pub mark: El,
    pub title: El,
    pub detail: String,
    pub cost: f64,
    pub price: String,
    pub share: Option<String>,
}

pub fn medium() -> TextStyle {
    TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * sizes::LEADING)
}

pub fn dot(color: Color) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(color).a11y_hidden()
}

pub fn slots(series: &[String]) -> Vec<&str> {
    let others = (series.len() > SERIES_SLOTS).then_some(OTHERS);
    series.iter().take(SERIES_SLOTS).map(String::as_str).chain(others).collect()
}

pub fn slot_name(slot: &str) -> String {
    if slot == OTHERS { t().usage.chart.others.to_owned() } else { model_name(slot) }
}

/// Lines of `across` cells of equal widths.
fn grid(cells: Vec<El>, across: usize, gap: f32, between: f32) -> El {
    let mut lines = col().w_full().gap(between);
    let mut cells = cells.into_iter().map(|cell| cell.grow(1.0).flex_basis(0.0).min_w(0.0)).peekable();
    while cells.peek().is_some() {
        let mut one: Vec<El> = cells.by_ref().take(across).collect();
        one.resize_with(across, || el().grow(1.0).flex_basis(0.0));
        lines = lines.child(row().w_full().gap(gap).children(one));
    }
    lines
}
