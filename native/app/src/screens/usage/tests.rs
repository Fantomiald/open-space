//! The panel in the settings, on made up reports, with real clicks. What it writes is held to the page's own code.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use futures::channel::mpsc::unbounded;
use rune::{Cx, El, Env, Runtime, col};
use serde_json::{Value, json};
use snowkite_core::help::format::Locale;
use snowkite_core::net::link::{News, Outbox, news};
use snowkite_core::state::accounts::usage::days_until;
use snowkite_core::state::desk::SettingsSection;
use snowkite_core::words::t;

use super::days;
use crate::screens::settings::main::Settings;
use crate::{Place, Snowkite};

/// 23 December 2026, a Wednesday, noon in London: the same day nearly everywhere.
const NOW: f64 = 1_798_027_200_000.0;
const TODAY: &str = "2026-12-23";
const HOUR: f64 = 3_600_000.0;

fn body(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let shown = app.state.desk.ui().settings_open;
    col().w_full().h_full().children(shown.then(|| Settings::view(app, cx)))
}

fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    crate::frame(body, app, cx)
}

struct Desk {
    rt: Runtime<Snowkite>,
    sent: Receiver<String>,
    up: Arc<AtomicBool>,
}

impl Desk {
    /// The section just opened, nothing said of the costs yet.
    fn new() -> Self {
        Self::sized((1440.0, 3200.0))
    }

    fn sized(size: (f32, f32)) -> Self {
        let (outbox, up, sent) = Outbox::kept();
        let (_, inbox) = unbounded();
        let mut rt = Runtime::new(Snowkite::new(outbox, inbox, None, None), view, size, Env::new(true, 1.0));
        rt.window_focus(true);
        rt.frame(0.0);
        let mut desk = Self { rt, sent, up };
        desk.hello();
        desk.open(SettingsSection::Usage, None);
        desk
    }

    fn reading(report: &Value) -> Self {
        let mut desk = Self::new();
        desk.asked();
        desk.costs(report);
        desk
    }

    fn hello(&mut self) {
        let preferences = json!({ "language": "en", "timeFormat": "24h", "cacheTimer": true, "reduceMotion": true, "windowStyle": "classic", "threadFont": "ui" });
        self.hears(&json!({ "t": "hello", "sessions": [], "preferences": preferences, "roots": [], "onboarded": true }));
    }

    fn open(&mut self, section: SettingsSection, row: Option<&str>) {
        self.rt.update(|app, tx| app.act(tx, |desk| desk.open_settings(true, Some(section), row)));
        self.frame();
    }

    fn costs(&mut self, report: &Value) {
        self.hears(&json!({ "t": "costs", "report": report }));
    }

    fn hears(&mut self, value: &Value) {
        let text = value.to_string();
        self.rt.update(|app, tx| news(&text).for_each(|one| app.hear(one, tx)));
        self.frame();
    }

    fn gone(&mut self) {
        self.up.store(false, Ordering::SeqCst);
        self.rt.update(|app, tx| app.hear(News::Gone, tx));
        self.frame();
    }

    fn back(&mut self) {
        self.up.store(true, Ordering::SeqCst);
        self.hello();
    }

    fn frame(&mut self) {
        for _ in 0..3 {
            self.rt.frame(1.0 / 60.0);
        }
        self.rt.settle_all();
        self.rt.frame(1.0 / 60.0);
    }

    fn middle(&self, key: &str) -> (f32, f32) {
        let [x, y, w, h] = self.rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
        (x + w / 2.0, y + h / 2.0)
    }

    fn click(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.rt.pointer_move(x, y);
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frame();
    }

    fn point(&mut self, key: &str) {
        let (x, y) = self.middle(key);
        self.rt.pointer_move(x, y);
        self.frame();
    }

    fn shows(&self, key: &str) -> bool {
        self.rt.presented(key).is_some()
    }

    /// What was asked of the costs, the other screens asking for things of their own.
    fn asked(&self) -> Vec<Value> {
        let all = self.sent.try_iter().map(|text| serde_json::from_str::<Value>(&text).expect("a sent message"));
        all.filter(|message| message["t"] == "costs").collect()
    }

    /// Every text drawn.
    fn written(&self) -> Vec<String> {
        self.rt.elements().into_iter().filter_map(|one| one.text).collect()
    }

    #[track_caller]
    fn writes(&self, words: &str) {
        assert!(self.written().iter().any(|one| one == words), "{words:?} is not among {:#?}", self.written());
    }

    /// The names the accessibility tree gives to what has `role`.
    fn names(&self, role: &str) -> Vec<String> {
        fn walk(node: &Value, role: &str, names: &mut Vec<String>) {
            if node["role"] == role {
                names.push(node["name"].as_str().unwrap_or_default().to_owned());
            }
            node["children"].as_array().into_iter().flatten().for_each(|child| walk(child, role, names));
        }
        let mut names = vec![];
        walk(&serde_json::from_str(&self.rt.accessibility_json().to_string()).expect("a tree"), role, &mut names);
        names
    }

    /// The names of the bars of a chart, by the day or the hour they stand for.
    fn bars(&self, after: &str) -> Vec<String> {
        let names = self.names("image");
        let from = names.iter().position(|name| name == after).unwrap_or_else(|| panic!("no chart {after:?} among {names:?}"));
        names[from + 1..].iter().take_while(|name| name.contains(": ")).cloned().collect()
    }
}

/// What the page's own code answers, in English, `given` in hand.
fn page(script: &str, given: &Value) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let head = "import * as usage from './src/state/usage.ts'; import * as rules from './shared/usage.ts'; import * as format from './src/lib/format.ts';
        import { setLanguage, t } from './src/i18n/index.ts'; setLanguage('en'); format.setClockFormat('24h');
        import { text } from 'node:stream/consumers'; const report = JSON.parse(await text(process.stdin)); const today = rules.dayOf(report.generatedAt); const out = [];";
    let script = format!("{head}\n{script}\nconsole.log(JSON.stringify(out));");
    // on its input: a report is longer than Linux takes as one argument, and Windows as a command line
    let mut node = Command::new("node");
    node.current_dir(root).args(["--input-type=module", "-e", &script]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut node = node.spawn().expect("Node runs the page's code");
    node.stdin.take().expect("its input").write_all(given.to_string().as_bytes()).expect("the report is given");
    let done = node.wait_with_output().expect("Node ends");
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    serde_json::from_slice(&done.stdout).expect("what the page answers")
}

fn texts(value: &Value) -> Vec<&str> {
    value.as_array().expect("a list").iter().map(|one| one.as_str().expect("words")).collect()
}

const MODELS: [&str; 6] = ["claude-opus-5-5", "claude-sonnet-5-6", "claude-haiku-5-5", "claude-fable-5-2", "gpt-6-astra", "unheard-of-9"];

fn tokens(seed: u64) -> Value {
    json!({ "input": 12_345 * seed, "output": 3_210 * seed, "cacheWrite5m": 45_678 * seed, "cacheWrite1h": 7_890 * (seed % 3), "cacheRead": 654_321 * seed })
}

/// `count` days of work up to today: every model, three projects, fast answers, rebuilds and other agents.
fn report(count: usize) -> Value {
    let days = days_until(TODAY, count);
    let folders = ["/work/app", "/work/site", ""];
    let (mut models, mut projects, mut hours, mut conversations) = (vec![], vec![], vec![], vec![]);
    for (at, day) in days.iter().enumerate() {
        for (rank, model) in MODELS.iter().enumerate().filter(|(rank, _)| (at + rank) % 4 != 0) {
            let seed = (at * 7 + rank * 3) as u64 % 11 + 1;
            models.push(json!({ "day": day, "model": model, "tokens": tokens(seed), "turns": seed }));
            projects.push(json!({ "day": day, "project": folders[rank % 3], "model": model, "tokens": tokens(seed) }));
        }
        models.push(json!({ "day": day, "model": MODELS[0], "fast": true, "tokens": tokens(2), "turns": 1 }));
        hours.extend([9, 10, 14, 15 + at % 7].map(|hour| json!({ "day": day, "hour": hour, "minutes": 7 * (at % 5) + hour })));
        let project = if at % 3 == 0 { "/work/site" } else { "/work/app" };
        conversations
            .push(json!({ "id": format!("c{at}"), "project": project, "start": NOW, "end": NOW - (days.len() - 1 - at) as f64 * 24.0 * HOUR, "minutes": 5, "days": [day] }));
    }
    let hour = |back: f64, model: &str, seed| json!({ "hour": NOW - back * HOUR, "project": "/work/app", "model": model, "tokens": tokens(seed), "turns": seed });
    json!({
        "generatedAt": NOW, "scanning": false, "models": models, "projects": projects, "hours": hours, "conversations": conversations,
        "recent": [hour(0.0, MODELS[0], 3), hour(5.0, MODELS[4], 4), hour(5.0, MODELS[1], 9)],
        "rebuilds": [{ "day": TODAY, "project": "/work/app", "model": MODELS[0], "count": 3, "usd": 1.234 }],
        "agents": [
            { "hour": NOW - HOUR, "provider": "codex", "model": "gpt-6", "project": "/work/app", "turns": 4, "tokens": 12_000, "costUsd": 0.42 },
            { "hour": NOW - 50.0 * 24.0 * HOUR, "provider": "opencode", "model": "", "project": "/work/app", "turns": 1 },
        ],
    })
}

/// The figures of the overview over the period `P` of the script, as the page writes them.
const FIGURES: &str = "
    const { formatDollars: money, formatTokens: short, formatPercent: part } = format;
    for (const days of [[today], usage.daysUntil(today, 7), usage.daysUntil(today, 30)]) out.push(money(usage.spentOn(report, days).cost));
    const s = usage.summaryOf(usage.rowsOf(report, P).models);
    const over = P === '24h' ? t.usage.chart.overHours(money(s.cost)) : t.usage.chart.over(money(s.cost), P);
    out.push(`${over} · ${t.usage.chart.sessions(usage.sessionsIn(report, P))}`);
    out.push(short(s.processed), short(s.cachedInput), short(s.uncachedInput), short(s.output), money(s.savings));
    for (const each of usage.COST_PARTS) out.push(money(s.parts[each]), part(s.parts[each] / s.cost));
    for (const each of usage.byModel(report, P)) out.push(rules.modelName(each.model), rules.isPriced(each.model) ? money(each.cost) : t.usage.unpriced);
    for (const each of usage.byProject(report, P)) out.push(each.project ? format.folderName(each.project) : t.usage.noProject, money(each.cost), t.usage.tokensShort(short(rules.totalTokens(each.tokens))));
";

#[test]
fn the_figures_are_the_page_s_to_the_cent_over_every_period() {
    let report = report(90);
    let mut desk = Desk::reading(&report);
    for (choice, period) in [("30", "30"), ("24h", "'24h'"), ("7", "7"), ("90", "90")] {
        desk.click(&format!("usage-period-{choice}"));
        let said = page(&format!("const P = {period};{FIGURES}"), &report);
        assert!(texts(&said).len() > 25);
        for words in texts(&said) {
            desk.writes(words);
        }
    }
}

#[test]
fn each_bar_says_its_value() {
    let report = report(90);
    let mut desk = Desk::reading(&report);
    let script = "
        const series = usage.seriesOf(report);
        for (const { day, values } of usage.perDay(report, usage.daysUntil(today, 7), series)) {
            const all = Object.values(values);
            out.push(`${new Date(`${day}T12:00`).toLocaleDateString('en', { day: 'numeric' })}|${format.formatDollars(all.reduce((sum, one) => sum + one.cost, 0))}|${format.formatTokens(all.reduce((sum, one) => sum + rules.totalTokens(one.tokens), 0))}`);
        }";
    let said = page(script, &report);
    let totals: Vec<Vec<&str>> = texts(&said).into_iter().map(|one| one.split('|').collect()).collect();
    desk.click("usage-period-7");
    let bars = desk.bars("Cost, last 7 days, by model");
    assert_eq!(bars.len(), 7, "{bars:?}");
    for (bar, total) in bars.iter().zip(&totals) {
        assert!(bar.ends_with(&format!("Total {}", total[1])), "{bar} {total:?}");
    }
    assert!(bars[0].starts_with(&format!("Thu, Dec {}: ", totals[0][0])), "{bars:?}");
    assert!(bars[6].starts_with("Today: ") && bars[6].contains("Opus 5.5 $"), "{bars:?}");
    desk.click("usage-metric-tokens");
    let bars = desk.bars("Tokens, last 7 days, by model");
    assert!(bars.iter().zip(&totals).all(|(bar, total)| bar.ends_with(&format!("Total {}", total[2]))), "{bars:?} {totals:?}");
    desk.click("usage-period-24h");
    assert_eq!(desk.bars("Tokens, last 24 hours, by model").len(), 24);
}

#[test]
fn a_column_pointed_at_shows_its_card() {
    let mut desk = Desk::reading(&report(90));
    desk.click("usage-period-7");
    desk.point("usage-chart-6");
    assert!(desk.shows("usage-chart-card"));
    desk.point("usage-refresh");
    assert!(!desk.shows("usage-chart-card"));
}

#[test]
fn the_days_open_one_at_a_time_and_the_older_ones_on_demand() {
    let mut desk = Desk::reading(&report(90));
    desk.writes("Yesterday");
    assert!(desk.shows("usage-day-6") && !desk.shows("usage-day-7"));
    desk.click("usage-day-0");
    assert!(desk.shows("usage-day-0-detail"));
    desk.click("usage-day-1");
    assert!(desk.shows("usage-day-1-detail") && !desk.shows("usage-day-0-detail"));
    desk.click("usage-day-1");
    assert!(!desk.shows("usage-day-1-detail"));
    desk.writes("Show 83 more days");
    desk.click("usage-more");
    assert!(desk.shows("usage-day-89") && !desk.shows("usage-more"));
}

#[test]
fn the_other_agents_are_told_when_there_are_some_in_the_period() {
    let mut desk = Desk::reading(&report(90));
    for words in ["Other agents", "4 answers · 12K tokens", "$0.42"] {
        desk.writes(words);
    }
    assert!(!desk.written().iter().any(|one| one == "–"), "opencode is older than 30 days");
    desk.click("usage-period-90");
    desk.writes("–");
}

#[test]
fn the_rebuilds_have_their_tile_while_the_cache_is_followed() {
    let mut desk = Desk::reading(&report(30));
    desk.writes("$1.23");
    desk.writes("3 rebuilds over 30 days");
    desk.hears(&json!({ "t": "preferences", "preferences": { "language": "en", "cacheTimer": false } }));
    assert!(!desk.written().iter().any(|one| one == "$1.23"));
}

/// The week told back over `W` of the script, as the page writes it.
const WEEK: &str = "
    const words = t.usage.rewind, week = usage.rewindOf(report, W, usage.seriesOf(report));
    out.push(format.formatMinutes(week.minutes), String(week.sessions), format.formatDollars(week.cost));
    out.push(words.hours(week.peak.from, week.peak.from + 3), words.peakHint(format.formatMinutes(week.peak.minutes)));
    out.push(format.folderName(week.topProject.project), words.topProjectHint(week.topProject.sessions));
    out.push(new Date(`${week.busiestDay.day}T12:00`).toLocaleDateString('en', { weekday: 'long' }), words.busiestDayHint(format.formatMinutes(week.busiestDay.minutes)));
    for (const each of week.models) out.push(`${t.usage.turns(each.turns)} · ${t.usage.tokensShort(format.formatTokens(rules.totalTokens(each.tokens)))}`);
";

#[test]
fn a_week_is_told_as_the_page_tells_it() {
    let report = report(90);
    let mut desk = Desk::reading(&report);
    desk.click("usage-tab-rewind");
    for (range, week) in [("Dec 21 - Dec 27", "'2026-12-21'"), ("Dec 14 - Dec 20", "'2026-12-14'")] {
        desk.writes(range);
        for words in texts(&page(&format!("const W = {week};{WEEK}"), &report)) {
            desk.writes(words);
        }
        desk.click("usage-week-before");
    }
    desk.click("usage-week-after");
    desk.writes("Dec 14 - Dec 20");
    let bars = desk.bars("Sessions by day");
    assert_eq!(bars.len(), 7, "{bars:?}");
    assert_eq!(bars[0], "Monday: Sessions 1");
    assert_eq!(desk.bars("Cost by day").len(), 7);
    desk.point("usage-heat-0-9");
    assert!(desk.written().iter().any(|one| one.starts_with("Monday 9-10h : ")), "{:?}", desk.written());
    desk.point("usage-refresh");
    assert!(!desk.written().iter().any(|one| one.starts_with("Monday 9-10h")));
}

#[test]
fn the_weeks_stop_at_the_first_day_kept_and_at_this_one() {
    let mut desk = Desk::reading(&report(90));
    desk.click("usage-tab-rewind");
    desk.click("usage-week-after");
    desk.writes("Dec 21 - Dec 27");
    for _ in 0..20 {
        desk.click("usage-week-before");
    }
    desk.writes("Sep 21 - Sep 27");
}

#[test]
fn a_quiet_week_and_an_empty_period_say_so() {
    let mut one = report(1);
    one["generatedAt"] = json!(NOW + 40.0 * 24.0 * HOUR);
    one["recent"] = json!([]);
    let mut desk = Desk::reading(&one);
    // the month has nothing: the chart, the types, the models and the projects
    let nothing = desk.written().iter().filter(|one| *one == t().usage.empty_period).count();
    assert_eq!(nothing, 4);
    desk.writes("$0.00");
    desk.click("usage-tab-rewind");
    desk.writes("Quiet week");
    assert!(!desk.shows("usage-heat"));
}

#[test]
fn one_day_and_a_report_with_nothing_are_drawn() {
    let mut desk = Desk::reading(&report(1));
    assert!(desk.shows("usage-day-0") && !desk.shows("usage-day-1") && !desk.shows("usage-more"));
    let nothing = json!({ "generatedAt": NOW, "scanning": false, "models": [], "projects": [], "hours": [], "conversations": [] });
    desk.costs(&nothing);
    desk.writes(t().usage.empty);
    assert!(!desk.shows("usage-chart"));
}

#[test]
fn a_report_being_read_says_so_and_the_last_one_stays() {
    let mut desk = Desk::new();
    assert_eq!(desk.asked(), [json!({ "t": "costs" })]);
    desk.writes(t().usage.loading);
    desk.click("usage-refresh");
    assert!(desk.asked().is_empty(), "it is being read already");

    let mut said = report(30);
    said["scanning"] = json!(true);
    desk.costs(&said);
    desk.writes(t().usage.scanning);
    assert!(desk.shows("usage-chart"), "what is known is shown meanwhile");
    said["scanning"] = json!(false);
    desk.costs(&said);
    assert!(desk.written().iter().any(|one| one.starts_with("Records read at ")));

    desk.click("usage-refresh");
    assert_eq!(desk.asked(), [json!({ "t": "costs", "fresh": true })]);
    desk.click("usage-refresh");
    assert!(desk.asked().is_empty(), "once is enough");
    said["scanning"] = json!(true);
    desk.costs(&said);
    said["scanning"] = json!(false);
    said["generatedAt"] = json!(NOW + 60_000.0);
    desk.costs(&said);
    desk.click("usage-refresh");
    assert_eq!(desk.asked().len(), 1, "read, it can be read again");
}

#[test]
fn a_server_lost_while_reading_is_asked_again_once_back() {
    let mut desk = Desk::reading(&report(30));
    desk.click("usage-refresh");
    desk.asked();
    desk.gone();
    assert!(desk.shows("usage-chart"), "what was read stays");
    desk.click("usage-refresh");
    assert!(desk.asked().is_empty());
    assert!(!desk.rt.state.state.desk.ui().toasts.is_empty(), "the user is told why nothing happens");
    desk.back();
    assert_eq!(desk.asked(), [json!({ "t": "costs" })]);
}

#[test]
fn opened_again_it_starts_from_the_overview_or_where_a_row_leads() {
    let mut desk = Desk::reading(&report(30));
    desk.click("usage-period-7");
    desk.open(SettingsSection::General, None);
    desk.costs(&report(30));
    assert!(desk.asked().is_empty(), "not shown, it asks for nothing");
    desk.open(SettingsSection::Usage, Some("rewind"));
    assert_eq!(desk.asked().len(), 1);
    assert!(desk.shows("usage-heat"));
    desk.click("usage-tab-overview");
    assert!(desk.names("image").contains(&"Cost, last 30 days, by model".to_owned()), "as a new one: {:?}", desk.names("image"));
}

#[test]
fn a_narrow_window_keeps_everything_inside() {
    for width in [900.0, 520.0] {
        let mut desk = Desk::sized((width, 5200.0));
        desk.costs(&report(90));
        for tab in ["overview", "rewind"] {
            desk.click(&format!("usage-tab-{tab}"));
            let [left, top, wide, _] = desk.rt.presented("usage").expect("the panel").0;
            assert!(left >= 0.0 && left + wide <= width);
            for one in desk.rt.elements() {
                let [x, y, w, _] = one.rect;
                let beside = y < top || x + w <= left;
                assert!(beside || one.text.is_none() || x >= left && x + w <= left + wide + EDGE, "{width} {tab}: {:?} at {x} for {w}, the panel at {left} for {wide}", one.text);
            }
        }
    }
}

/// The last label of a chart is centred under its bar, and goes a little past the edge: so it does on the page.
const EDGE: f32 = 16.0;

/// A day as the browser writes it, in both languages, over a year.
#[test]
fn days_are_written_as_the_page_writes_them() {
    let script = "for (let at = 0; at < 370; at += 9) { const day = rules.dayOf(new Date(2026, 0, 1 + at, 12).getTime()), date = new Date(`${day}T12:00`);
        const said = (language, options) => date.toLocaleDateString(language, options);
        out.push([day, ...['fr', 'en'].flatMap((one) => [said(one, { day: 'numeric', month: 'short' }), said(one, { weekday: 'short', day: 'numeric', month: 'short' }), said(one, { weekday: 'short' }), said(one, { weekday: 'long' })])]); }";
    let said = page(script, &json!({ "generatedAt": NOW }));
    for one in said.as_array().expect("days") {
        let one = texts(one);
        let day = one[0];
        for (locale, theirs) in [(Locale::Fr, &one[1..5]), (Locale::En, &one[5..9])] {
            assert_eq!([days::short(day, locale), days::named(day, locale), days::weekday(day, locale), days::long_weekday(day, locale).to_owned()], theirs, "{day}");
        }
    }
}
