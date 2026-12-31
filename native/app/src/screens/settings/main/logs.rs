//! Settings > Logs (`src/command/LogsPanel.tsx`): the server's last errors and toasts and those this window showed,
//! newest first, to read again a message gone too fast.

use rune::time::LocalTime;
use rune::{El, ScrollSpec, Tx, col, el, row, text};
use snowkite_core::help::format::Locale;
use snowkite_core::protocol::{ClientMessage, LogEntry, LogLevel, TimeFormat};
use snowkite_core::state::list::labels::locale;
use snowkite_core::words::t;

use crate::kit::frames::{block, empty};
use crate::kit::{Button, digits};
use crate::screens::shared::sure::{self, Ask};
use crate::theme::sizes;
use crate::{Snowkite, icons};

use super::look::{ABOVE, PHONE};

/// "23/12 14:05:09", or "12/23, 02:05:09 PM" (`formatLogTime`).
fn time_of(at: f64, format: Option<&TimeFormat>, locale: Locale) -> String {
    let LocalTime { month, day, hour, minute, second, .. } = LocalTime::at(at as i64);
    let english = locale == Locale::En;
    let halves = format == Some(&TimeFormat::H12) || english && format != Some(&TimeFormat::H24);
    let (hour, half) = if halves { ((hour + 11) % 12 + 1, if hour < 12 { " AM" } else { " PM" }) } else { (hour, "") };
    let day = if english { format!("{month:02}/{day:02},") } else { format!("{day:02}/{month:02}") };
    format!("{day} {hour:02}:{minute:02}:{second:02}{half}")
}

struct Line {
    time: String,
    level: &'static str,
    source: &'static str,
}

fn line(app: &Snowkite, entry: &LogEntry) -> Line {
    let words = &t().settings.logs;
    let format = app.state.store.preferences().and_then(|preferences| preferences.time_format.as_ref());
    Line {
        time: time_of(entry.at, format, locale()),
        level: if entry.level == LogLevel::Error { words.levels.error } else { words.levels.info },
        source: if entry.source.as_str() == "toast" { words.sources.toast } else { words.sources.server },
    }
}

pub fn panel(app: &Snowkite, width: f32) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let lines = app.state.accounts.log_lines();
    if lines.is_empty() {
        let words = &t().common.empty.logs;
        return empty(icons::logs(), words.title, Some(words.text), theme).py(52.0);
    }
    let font = sizes::SMALL.mono();
    let last = lines.len() - 1;
    // ponytail: every line is drawn, 700 at most; `virtual_rows` if that ever shows
    let rows = lines.iter().enumerate().flat_map(|(at, entry)| {
        let Line { time, level, source } = line(app, entry);
        let muted = |words: String| digits(text(words).font(font)).color(c.text_muted);
        let level = text(level).font(font).color(if entry.level == LogLevel::Error { c.error } else { c.working });
        let said = text(entry.text.clone()).font(font).color(c.text).wrap_anywhere().selectable(true);
        let head = [muted(time), level, muted(source.to_owned())];
        let body = if width <= PHONE {
            col().w_full().gap(4.0).child(row().gap(12.0).children(head)).child(said.w_full())
        } else {
            row().w_full().gap(12.0).items_start().children(head).child(said.grow(1.0).min_w(0.0))
        };
        let line = body.role("listitem").px(12.0).py(8.0);
        [Some(line), (at < last).then(|| el().w_full().h(1.0).fill(c.tint_2))].into_iter().flatten()
    });
    let list = col().key("logs").w_full().max_h(640.0).role("list").label(t().settings.prefs.sections.logs).scroll(ScrollSpec::default()).children(rows);
    if width <= PHONE {
        return col().w_full().pt(24.0).child(el().w_full().h(1.0).fill(c.tint_4)).child(list);
    }
    col().w_full().pt(ABOVE).child(block(theme).child(list))
}

fn copy(app: &mut Snowkite, tx: &mut Tx) {
    let lines = app.state.accounts.log_lines();
    let all: Vec<String> = lines
        .iter()
        .map(|entry| {
            let Line { time, level, source } = line(app, entry);
            format!("{time}  {level}  {source}  {}", entry.text)
        })
        .collect();
    tx.copy_then(all.join("\n"), |app: &mut Snowkite, copied, tx| {
        if copied.is_ok() {
            app.settings.fields.copied.trigger_tx(1.5, tx);
        }
    });
}

fn clear(app: &mut Snowkite, tx: &mut Tx) {
    let live = app.connected;
    if !live {
        app.warn(t().common.notices.not_connected, tx);
    }
    let ((), effects) = app.state.edit(|state, effects| state.accounts.clear_logs(live, effects));
    app.apply(effects, tx);
}

/// At the head of the section.
pub fn tools(app: &Snowkite) -> El {
    let (theme, words) = (&app.look.theme, &t().settings.logs);
    let refresh = Button::new("logs-refresh", words.refresh).icon(icons::refresh()).on_press(|app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&ClientMessage::GetLogs));
    });
    let mut tools = row().gap(8.0).items_center().child(refresh.build(theme));
    if !app.state.accounts.log_lines().is_empty() {
        let said = if app.settings.fields.copied.is_copied() { words.copied } else { words.copy };
        tools = tools.child(Button::new("logs-copy", said).icon(icons::copy()).on_press(copy).build(theme));
        tools = tools.child(sure::button(Button::new("logs-clear", words.clear).icon(icons::clean()), Ask::new(t().common.sure.logs, t().common.sure.logs_yes), clear, theme));
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_says_when_as_the_user_reads_the_time() {
        let at = |hour: i64| (1_797_984_000_000 + hour * 3_600_000) as f64;
        let read = |hour, format: &str, locale| time_of(at(hour), Some(&TimeFormat::from(format)), locale);
        // whatever the zone of this computer: the shape
        let shape = |said: String| said.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>().replace("PM", "AM");
        assert_eq!(shape(read(3, "auto", Locale::Fr)), "00/00 00:00:00");
        assert_eq!(shape(read(3, "auto", Locale::En)), "00/00, 00:00:00 AM");
        assert_eq!(shape(read(3, "24h", Locale::En)), "00/00, 00:00:00");
        assert_eq!(shape(read(3, "12h", Locale::Fr)), "00/00 00:00:00 AM");
        // twelve hours have no hour zero
        assert!((0..24).all(|hour| !read(hour, "12h", Locale::Fr)[6..].starts_with("00")));
    }
}
