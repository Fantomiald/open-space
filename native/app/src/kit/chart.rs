//! Columns of stacked bars over a hairline grid (`src/command/BarChart.tsx`).

use rune::{BoolHandler, Color, Cx, El, Tx, col, el, row, text};

use super::digits;
use crate::theme::{Theme, sizes};

const HEIGHT: f32 = 168.0;
const AXIS: f32 = 44.0;
const BOTTOM: f32 = 22.0;
const TOP: f32 = 8.0;
/// Bars stay thin, whatever the room: the rest is air.
const WIDEST: f32 = 22.0;
/// Between two parts of a bar.
const GAP: f32 = 2.0;

/// Round steps for the axis: 0, a round step, up to just above the highest.
pub fn ticks(highest: f64) -> Vec<f64> {
    if !highest.is_finite() || highest <= 0.0 {
        return vec![0.0];
    }
    let raw = highest / 4.0;
    let magnitude = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|factor| factor * magnitude).find(|step| *step >= raw).unwrap_or(raw);
    (0..=(highest / step).ceil() as usize).map(|at| at as f64 * step).collect()
}

/// A column: its label under the axis, and its value for each colour, from the bottom up.
pub struct Bar {
    label: String,
    values: Vec<f64>,
}

impl Bar {
    pub fn new(label: impl Into<String>, values: Vec<f64>) -> Self {
        // what is not a number, or is under zero, has no bar
        let values = values.into_iter().map(|value| if value.is_finite() { value.max(0.0) } else { 0.0 }).collect();
        Self { label: label.into(), values }
    }

    fn total(&self) -> f64 {
        self.values.iter().sum()
    }
}

type Told = std::rc::Rc<dyn Fn(Option<usize>) -> BoolHandler>;

/// As wide as its parent. The column pointed at shows its values in a card.
pub struct BarChart<'a> {
    key: String,
    name: String,
    bars: Vec<Bar>,
    colors: &'a [Color],
    hovered: Option<usize>,
    label_width: f32,
    format: Box<dyn Fn(f64) -> String + 'a>,
    describe: Option<Box<dyn Fn(usize) -> El + 'a>>,
    said: Option<Box<dyn Fn(usize) -> String + 'a>>,
    hover: Option<Told>,
}

impl<'a> BarChart<'a> {
    /// `hovered` is the column pointed at, which the screen keeps. The parts of a column are keyed `<key>-<at>-<slot>`.
    pub fn new(key: &str, name: &str, bars: Vec<Bar>, colors: &'a [Color], hovered: Option<usize>) -> Self {
        let format = Box::new(|value: f64| value.to_string());
        Self { key: key.to_owned(), name: name.to_owned(), bars, colors, hovered, label_width: 60.0, format, describe: None, said: None, hover: None }
    }

    /// The room a label under the axis needs: fewer are shown when the columns are narrower.
    pub fn label_width(mut self, width: f32) -> Self {
        self.label_width = width;
        self
    }

    /// How a value of the axis is written.
    pub fn format(mut self, format: impl Fn(f64) -> String + 'a) -> Self {
        self.format = Box::new(format);
        self
    }

    /// What the card of a column says.
    pub fn describe(mut self, describe: impl Fn(usize) -> El + 'a) -> Self {
        self.describe = Some(Box::new(describe));
        self
    }

    /// What a column is called when it is read out: its values, for who cannot point at it.
    pub fn said(mut self, said: impl Fn(usize) -> String + 'a) -> Self {
        self.said = Some(Box::new(said));
        self
    }

    pub fn on_hover<S: 'static>(mut self, hover: impl Fn(&mut S, Option<usize>) + 'static) -> Self {
        let hover = std::rc::Rc::new(hover);
        self.hover = Some(std::rc::Rc::new(move |at| {
            let hover = hover.clone();
            BoolHandler::new(move |state: &mut S, over, _: &mut Tx| hover(state, at.filter(|_| over)))
        }));
        self
    }

    pub fn build<S>(self, theme: &Theme, cx: &Cx<S>) -> El {
        let c = &theme.colors;
        let steps = ticks(self.bars.iter().map(Bar::total).fold(0.0, f64::max));
        let top = steps.last().copied().filter(|top| *top > 0.0).unwrap_or(1.0);
        let plot = HEIGHT - TOP - BOTTOM;
        let y = |value: f64| TOP + plot * (1.0 - (value / top) as f32);
        let width = cx.layout_size(&self.key).map_or(0.0, |[width, _]| width);
        let band = (width - AXIS).max(0.0) / self.bars.len().max(1) as f32;
        let bar = (band - 4.0).clamp(2.0, WIDEST);
        let small = |words: String| digits(text(words).font(sizes::CAPTION).color(c.text_muted));

        let mut chart = el().key(self.key.clone()).w_full().h(HEIGHT).role("img").label(self.name.clone());
        if width <= 0.0 {
            return chart;
        }
        for step in &steps {
            let at = y(*step);
            chart = chart.child(el().absolute(AXIS, at).w(width - AXIS).h(1.0).fill(c.chart_grid));
            chart = chart.child(row().absolute(0.0, at - 8.0).size(AXIS - 8.0, 16.0).items_center().justify_end().child(small((self.format)(*step))));
        }
        // as many labels as fit, evenly spaced, the last one always among them
        let every = (self.label_width / band.max(1.0)).ceil().max(1.0) as usize;
        for (at, column) in self.bars.iter().enumerate() {
            let left = AXIS + at as f32 * band;
            let mut place = el().key(format!("{}-{at}", self.key)).absolute(left, TOP).size(band, plot);
            if self.hovered == Some(at) {
                place = place.fill(c.glass_tint);
            }
            if let Some(said) = &self.said {
                place = place.role("img").label(said(at));
            }
            if let Some(hover) = &self.hover {
                place = place.on_hover_change_handler(hover(Some(at)));
            }
            let last = column.values.iter().rposition(|value| *value > 0.0);
            let mut base = 0.0;
            for (slot, value) in column.values.iter().enumerate().filter(|(_, value)| **value > 0.0) {
                let (from, to) = (y(base), y(base + value));
                let height = (from - to - if base > 0.0 { GAP } else { 0.0 }).max(1.0);
                let round = if last == Some(slot) { (bar / 2.0).min(height).min(4.0) } else { 0.0 };
                let color = self.colors.get(slot).copied().unwrap_or(c.series_others);
                let part = el().key(format!("{}-{at}-{slot}", self.key)).absolute((band - bar) / 2.0, to - TOP).size(bar, height);
                place = place.child(part.corners([round, round, 0.0, 0.0]).fill(color));
                base += value;
            }
            chart = chart.child(place);
            if (self.bars.len() - 1 - at).is_multiple_of(every) {
                let label = row().absolute(left + band / 2.0 - self.label_width / 2.0, HEIGHT - 18.0).size(self.label_width, 16.0).items_center().justify_center();
                chart = chart.child(label.child(small(column.label.clone())));
            }
        }
        if let (Some(at), Some(describe)) = (self.hovered.filter(|at| *at < self.bars.len()), &self.describe) {
            let middle = AXIS + (at as f32 + 0.5) * band;
            let ground = theme.raised.iter().fold(col().radius(sizes::RADIUS_MD).fill(c.field).border(1.0, c.border), |ground, shadow| ground.box_shadow(*shadow));
            let card = ground.key(format!("{}-card", self.key)).min_w(176.0).px(12.0).py(8.0).gap(2.0).child(describe(at)).inert();
            // on the side where there is room
            let card = if at > self.bars.len() / 2 { card.pin(None, Some(8.0), Some(width - middle + 12.0), None) } else { card.pin(Some(middle + 12.0), Some(8.0), None, None) };
            chart = chart.child(card);
        }
        chart
    }
}
