//! One question for every session a usage limit stopped: which ones go on, and with whom, a button per agent that can
//! take over. Once the limit resets: back to the agent they left, or stay.

use std::collections::BTreeSet;
use std::time::Duration;

use atrium_core::help::format::{Locale, TimeWords};
use atrium_core::protocol::{AccountInfo, ClientMessage, LimitDirection, LimitQuestion, Message, Preferences, Session};
use atrium_core::rules::providers::{LimitedSession, Provider, agents_at_limit};
use atrium_core::rules::session_names::display_name;
use atrium_core::state::list::labels::{Words, locale};
use atrium_core::state::list::machines::on_computer;
use atrium_core::state::list::queue::{LimitQuestionLine, Relays, claude_can_resume, limit_question_lines, relays_at_limit};
use atrium_core::state::teams::agents::agent_name;
use atrium_core::words::t;
use rune::time::LocalTime;
use rune::{Cx, El, ScrollSpec, Tx, col, el, row, text};

use super::now;
use crate::kit::{Button, Tone, ring};
use crate::screens::notices::card;
use crate::theme::{Theme, sizes};
use crate::{Atrium, icons};

/// Past this many sessions their list scrolls.
const MANY: usize = 5;
const MINUTE: f64 = 60_000.0;

#[derive(Debug, Default)]
pub(super) struct Limits {
    questions: Vec<LimitQuestion>,
    /// the sessions left out of the question on screen
    waiting: (String, BTreeSet<String>),
    /// the minute the card was last drawn for: who can take over changes with the time
    minute: f64,
}

/// What the server says of the usage limits. The shared state reads these messages and keeps none of them: whoever hears
/// them first gives them here.
pub fn hear_limits(app: &mut Atrium, message: &Message) {
    match message {
        Message::Hello { limit_questions, .. } => app.questions.limits.questions = limit_questions.clone().unwrap_or_default(),
        Message::LimitQuestions { questions, .. } => app.questions.limits.questions.clone_from(questions),
        _ => {}
    }
}

fn lines(app: &Atrium) -> Vec<LimitQuestionLine<'_>> {
    limit_question_lines(&app.questions.limits.questions, app.state.sessions())
}

/// The question to show, for [`limit_card`].
pub fn first_limit(app: &Atrium) -> Option<String> {
    lines(app).first().map(|line| line.question.id.clone())
}

pub(super) fn poll(app: &mut Atrium, tx: &mut Tx) -> bool {
    if app.questions.limits.questions.is_empty() {
        return false;
    }
    let now = now();
    tx.wake_after(Duration::from_millis((MINUTE - now % MINUTE) as u64 + 1));
    let minute = (now / MINUTE).floor();
    std::mem::replace(&mut app.questions.limits.minute, minute) != minute
}

/// Who can take over sessions a usage limit stopped on the same agent, first one first.
fn relays(app: &Atrium, stopped: &[&Session], now: f64) -> Vec<Provider> {
    // the agents, the limits and Claude Code of the computer the sessions are on
    let machine = stopped.first().and_then(|session| session.machine.as_deref());
    let home = app.state.store.home(machine);
    let nothing = Preferences::default();
    let preferences = home.preferences.as_deref().or(app.state.store.preferences()).unwrap_or(&nothing);
    let quota_of = |session: &Session| {
        let account = session.account.as_deref().unwrap_or_default();
        let own = app.state.accounts.accounts().iter().find(|each| machine.is_none() && each.id == account);
        own.and_then(|account| account.quota.as_ref()).or(home.quota.as_ref())
    };
    let found = home.claude.as_ref().is_none_or(|claude| claude.found);
    let claude = stopped.iter().any(|session| {
        let back_at = session.limit_origin.as_ref().filter(|origin| origin.agent == "claude").and_then(|origin| origin.back_at);
        claude_can_resume(found, quota_of(session), back_at, now as i64)
    });
    let held: Vec<LimitedSession> = on_computer(app.state.sessions(), machine)
        .into_iter()
        .map(|session| LimitedSession {
            provider: session.provider.as_deref(),
            paused_until: session.paused_until,
            limit_origin: session.limit_origin.as_ref(),
            agent_limits: session.agent_limits.as_ref(),
        })
        .collect();
    let from = stopped.first().and_then(|session| session.provider.as_deref()).unwrap_or("claude");
    let mut relays = relays_at_limit(&Relays { preferences, status: &home.worker_status, limited: &agents_at_limit(&held, now), claude, from });
    if stopped.iter().all(|session| session.untrusted) {
        relays.retain(|each| each == "claude");
    }
    relays
}

/// The Claude accounts that could go on: signed in, and paid by key or with room left.
fn accounts<'a>(app: &'a Atrium, question: &LimitQuestion, now: f64) -> Vec<&'a AccountInfo> {
    if question.agent.is_some() {
        return vec![];
    }
    let free = |account: &&AccountInfo| {
        account.claude.logged_in && (account.api.is_some() || account.id != question.account && claude_can_resume(true, account.quota.as_ref(), None, now as i64))
    };
    app.state.accounts.accounts().iter().filter(free).collect()
}

/// Until when, on the clock of this computer: `labels::pause_time`, whose time zone only the core's own library reads.
fn until(at: LocalTime, now: LocalTime) -> String {
    let time = format!("{:02}:{:02}", at.hour, at.minute);
    let days = days_of(at) - days_of(now);
    let day = match days {
        0 => return time,
        ..0 => Words.today(),
        1 => Words.tomorrow(),
        2..7 => weekday(at).into(),
        _ => Words.on_date(at.day as u8, &format!("{:02}", at.month)),
    };
    Words.at(&day, &time)
}

/// The number of a day, one more each day (Howard Hinnant's `days_from_civil`, 0 on 1 March of the year 0).
fn days_of(time: LocalTime) -> i64 {
    let (month, day) = (i64::from(time.month), i64::from(time.day));
    let year = i64::from(time.year) - i64::from(month <= 2);
    365 * year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + (153 * ((month + 9) % 12) + 2) / 5 + day - 1
}

fn weekday(time: LocalTime) -> &'static str {
    // the first day was a Wednesday
    let day = (days_of(time) + 2).rem_euclid(7) as usize;
    match locale() {
        Locale::Fr => ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"][day],
        Locale::En => ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"][day],
    }
}

fn left_out<'a>(app: &'a Atrium, question: &str) -> Option<&'a BTreeSet<String>> {
    let (of, waiting) = &app.questions.limits.waiting;
    (of == question).then_some(waiting)
}

fn toggle(app: &mut Atrium, question: &str, session: &str) {
    let (of, waiting) = &mut app.questions.limits.waiting;
    if of != question {
        (*of, *waiting) = (question.to_owned(), BTreeSet::new());
    }
    if !waiting.remove(session) {
        waiting.insert(session.to_owned());
    }
}

fn answer(app: &mut Atrium, id: &str, choice: &str, tx: &mut Tx) {
    // who goes on is read now: a session may have left since the button was drawn
    let sessions = lines(app).into_iter().find(|line| line.question.id == id).and_then(|line| {
        let away = line.question.direction == LimitDirection::Away && line.sessions.len() > 1 && choice != "wait";
        let out = left_out(app, id).filter(|_| away)?;
        let going: Vec<String> = line.sessions.iter().map(|session| session.id.clone()).filter(|session| !out.contains(session)).collect();
        (going.len() < line.sessions.len()).then_some(going)
    });
    if sessions.as_ref().is_some_and(Vec::is_empty) {
        return;
    }
    let message = ClientMessage::LimitAnswer { question_id: id.to_owned(), choice: choice.to_owned(), sessions };
    app.act(tx, |desk| desk.send(&message));
}

fn button(id: &str, choice: &str, name: impl Into<String>) -> Button {
    let (question, answered) = (id.to_owned(), choice.to_owned());
    Button::new(format!("limit-{choice}"), name).on_press(move |app: &mut Atrium, tx: &mut Tx| answer(app, &question, &answered, tx))
}

fn logo(agent: &str) -> El {
    icons::marks::agent_logo(agent, sizes::ICON_SM)
}

/// What to do at a limit, as a notice. Nothing when nobody could take over.
pub fn limit_card(app: &Atrium, id: &str, cx: &mut Cx<Atrium>) -> El {
    let Some(line) = lines(app).into_iter().find(|line| line.question.id == id) else { return el() };
    let machine = line.sessions[0].machine.as_deref();
    let preferences = app.state.store.home(machine).preferences.as_deref().or(app.state.store.preferences());
    if line.question.direction == LimitDirection::Back { back(app, &line, preferences, cx) } else { away(app, &line, preferences, cx) }
}

fn away(app: &Atrium, line: &LimitQuestionLine, preferences: Option<&Preferences>, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let said = &t().session.status;
    let LimitQuestionLine { question, sessions } = line;
    let id = question.id.as_str();
    let now = now();
    let (relays, accounts) = (relays(app, sessions, now), accounts(app, question, now));
    if relays.is_empty() && accounts.is_empty() {
        return el();
    }
    let alone = sessions.len() == 1;
    let out = |session: &Session| !alone && left_out(app, id).is_some_and(|out| out.contains(&session.id));
    let held = sessions.iter().filter(|session| out(session)).count();
    let nobody = held == sessions.len();
    let until = question.resets_at.map(|at| until(LocalTime::at(at as i64), LocalTime::at(now as i64)));
    let said_of_it = if alone {
        (said.limit_stopped_one)(display_name(&sessions[0].name, sessions[0].title.as_deref()))
    } else if held > 0 {
        (said.limit_held)(held as f64, until.as_deref())
    } else {
        (said.limit_stopped)(sessions.len() as f64)
    };
    let list = (!alone).then(|| {
        let lines = sessions.iter().map(|session| stopped(id, session, !out(session), theme)).collect::<Vec<_>>();
        let list = col().key("limit-sessions").w_full().ml(-8.0);
        if sessions.len() > MANY { list.max_h(154.0).scroll(ScrollSpec::default()).children(lines) } else { list.children(lines) }
    });
    let mut buttons = vec![];
    for (at, agent) in relays.iter().enumerate() {
        let name = agent_name(agent, preferences);
        let name = if relays.len() == 1 { (said.limit_go_on)(&name) } else { name };
        buttons.push(button(id, agent, name).icon(logo(agent)).tone(if at == 0 { Tone::Primary } else { Tone::Secondary }).disabled(nobody));
    }
    for account in accounts {
        let name = if account.name.is_empty() { t().common.accounts.main } else { &account.name };
        let icon = if account.api.is_some() { icons::cost() } else { logo("claude") };
        let to = button(id, &format!("account:{}", account.id), name).icon(icon).disabled(nobody);
        buttons.push(if account.api.is_some() { to.help(said.limit_key_title) } else { to });
    }
    buttons.push(button(id, "wait", until.map_or(said.limit_wait_plain.to_owned(), |until| (said.limit_wait)(&until))));
    let agent = agent_name(question.agent.as_deref().unwrap_or("claude"), preferences);
    notice(app, icons::pause(), (said.limit_title)(&agent), said_of_it, list, buttons, cx)
}

/// A session the limit stopped, ticked when it goes on.
fn stopped(question: &str, session: &Session, goes: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    let name = display_name(&session.name, session.title.as_deref());
    let tick = row().size(16.0, 16.0).shrink_by(0.0).items_center().justify_center().radius(sizes::RADIUS_XS);
    let tick = if goes { tick.fill(c.accent).child(icons::sized(icons::check(), sizes::ICON_XS).color(c.accent_text)) } else { tick.border(1.5, c.tint_4) };
    let (of, id) = (question.to_owned(), session.id.clone());
    let line = row().w_full().h(sizes::HEIGHT).px(sizes::SPACE_2).gap(sizes::SPACE_2).items_center().radius(sizes::RADIUS_SM).hover_fill(c.tint_1).cursor(rune::Cursor::Pointer);
    let line = line.child(tick).child(text(name.to_owned()).font(sizes::SMALL).color(if goes { c.text } else { c.text_muted }).truncate().shrink().a11y_hidden());
    let line = ring(line, theme).key(format!("limit-session-{}", session.id)).role("checkbox").label(name).checked(goes).focusable(true);
    line.on_press(move |app: &mut Atrium, _: &mut Tx| toggle(app, &of, &id))
}

fn back(app: &Atrium, line: &LimitQuestionLine, preferences: Option<&Preferences>, cx: &mut Cx<Atrium>) -> El {
    let said = &t().session.status;
    let LimitQuestionLine { question, sessions } = line;
    let id = question.id.as_str();
    let home = question.agent.as_deref().unwrap_or("claude");
    let mut running: Vec<String> = vec![];
    for session in sessions {
        let name = agent_name(session.provider.as_deref().unwrap_or("claude"), preferences);
        if !running.contains(&name) {
            running.push(name);
        }
    }
    let alone = (sessions.len() == 1).then(|| display_name(&sessions[0].name, sessions[0].title.as_deref()));
    let name = agent_name(home, preferences);
    let stay = if let [one] = running.as_slice() { (said.limit_stay_on)(one) } else { said.limit_stay.to_owned() };
    let buttons = vec![button(id, home, (said.limit_back_yes)(&name)).icon(logo(home)).tone(Tone::Primary), button(id, "stay", stay)];
    notice(app, icons::refresh(), (said.limit_back_title)(&name), (said.limit_back_text)(&running, sessions.len() as f64, alone), None, buttons, cx)
}

fn notice(app: &Atrium, icon: El, title: String, said: String, list: Option<El>, buttons: Vec<Button>, cx: &mut Cx<Atrium>) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let head = row().w_full().min_h(sizes::HEIGHT_SMALL).gap(sizes::SPACE_2).items_center().child(icons::sized(icon, sizes::ICON_SM).color(c.permission));
    let head = head.child(text(title.clone()).font(sizes::STRONG).color(c.text).wrap_anywhere().grow(1.0).min_w(0.0));
    let buttons = buttons.into_iter().map(|button| button.build(theme));
    let body = col()
        .w_full()
        .gap(6.0)
        .child(head)
        .child(text(said).font(sizes::SMALL).color(c.text_secondary).wrap_anywhere().w_full().pr(sizes::SPACE_2))
        .children(list)
        .child(row().w_full().flex_wrap().gap(sizes::SPACE_2).pt(6.0).children(buttons));
    card(app, body, cx).key("limit-card").role("complementary").label(title)
}

#[cfg(test)]
mod tests {
    use atrium_core::words;
    use rune::time::LocalTime;

    use super::until;

    #[test]
    fn a_time_says_its_day_once_that_is_not_today() {
        words::follow(Some("en"));
        // Thursday 24 December 2026, 10:00
        let now = 1_798_106_400_000;
        let at = |hours: i64| until(LocalTime::at_offset(now + hours * 3_600_000, 0), LocalTime::at_offset(now, 0));
        assert_eq!(at(9), "19:00");
        assert_eq!(at(22), "tomorrow at 08:00");
        assert_eq!(at(48), "Saturday at 10:00");
        assert_eq!(at(24 * 10), atrium_core::help::format::TimeWords::at(&super::Words, &atrium_core::help::format::TimeWords::on_date(&super::Words, 3, "01"), "10:00"));
    }
}
