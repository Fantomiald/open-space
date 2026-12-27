use super::{Bench, Desk, page};
use crate::kit::chart::{Bar, BarChart, ticks};
use rune::{Cx, El, col, text};

fn view(desk: &Desk, cx: &mut Cx<Desk>) -> El {
    let theme = &desk.theme;
    let slots = [theme.series()[0], theme.series()[1]];
    let bars = (1..=30).map(|day| Bar::new(format!("{day} déc."), vec![day as f64, if day == 30 { 10.0 } else { 0.0 }])).collect();
    let chart = BarChart::new("cost", "Coût par jour", bars, &slots, desk.hovered)
        .format(|value| format!("{value} $"))
        .describe(|at| col().child(text(format!("jour {}", at + 1))))
        .on_hover(|desk: &mut Desk, at| desk.hovered = at);
    page([col().w_full().child(chart.build(theme, cx))])
}

#[test]
fn the_axis_goes_by_round_steps_just_above_the_highest() {
    assert_eq!(ticks(0.0), [0.0]);
    assert_eq!(ticks(40.0), [0.0, 10.0, 20.0, 30.0, 40.0]);
    assert_eq!(ticks(41.0), [0.0, 20.0, 40.0, 60.0]);
    assert_eq!(ticks(9.0), [0.0, 2.5, 5.0, 7.5, 10.0]);
    assert_eq!(ticks(f64::NAN), [0.0]);
}

#[test]
fn a_bar_is_as_high_as_its_value_and_its_parts_are_stacked() {
    let bench = Bench::of(Desk::default(), view);
    let height = |key: &str| bench.element(key).rect[3];
    let full = height("cost-9-0") / 10.0;
    assert!((height("cost-19-0") - 20.0 * full).abs() < 0.6);
    let [[_, low, _, _], [_, high, _, tall]] = ["cost-29-0", "cost-29-1"].map(|key| bench.element(key).rect);
    assert!((low - (high + tall) - 2.0).abs() < 0.1, "2 points of air between two parts: {low} {high} {tall}");
    assert!(bench.find("cost-9-1").is_none(), "nothing for a value of zero");
    bench.heard("image", "Coût par jour");
}

#[test]
fn a_column_pointed_at_shows_its_values_inside_the_chart() {
    let mut bench = Bench::of(Desk::default(), view);
    for (bar, day) in [("cost-2-0", "jour 3"), ("cost-29-0", "jour 30")] {
        let [x, y, w, _] = bench.element(bar).rect;
        bench.rt.pointer_move(x + w / 2.0, y + 1.0);
        bench.draw();
        let [left, top, width, _] = bench.element("cost-card").rect;
        assert!(left >= 40.0 && left + width <= 960.0, "{day}: {left} {width}");
        assert_eq!(top, 48.0);
        let aside = if left > x { left - (x + w / 2.0) } else { x + w / 2.0 - (left + width) };
        assert!((aside - 12.0).abs() < 0.6, "beside its column: {aside}");
        assert!(bench.rt.elements().iter().any(|one| one.text.as_deref() == Some(day)));
    }
    bench.rt.pointer_move(500.0, 700.0);
    bench.draw();
    assert!(bench.find("cost-card").is_none());
}

/// Fewer labels when the columns are narrow, the last day always among them.
#[test]
fn labels_do_not_run_into_each_other() {
    for width in [400.0, 1000.0] {
        let bench = Bench::sized(Desk::default(), (width, 400.0), view);
        let mut labels: Vec<([f32; 4], String)> = bench.rt.elements().into_iter().filter_map(|one| Some((one.rect, one.text?))).filter(|(_, text)| text.contains("déc")).collect();
        labels.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
        assert_eq!(labels.last().map(|(_, text)| text.as_str()), Some("30 déc."));
        assert!(labels.windows(2).all(|two| two[0].0[0] + two[0].0[2] <= two[1].0[0]), "{labels:?}");
    }
}
