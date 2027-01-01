//! What waits for the user in a run, over the message box: a go to give, an agent that asks, is blocked, gave a KO or
//! was interrupted. One at a time, the others behind two arrows.

use rune::{Cursor, Cx, El, LiveRegion, ScrollSpec, TextEdit, Tx, col, el, row, text};
use rune_kit::headless;
use snowkite_core::protocol::{ClientMessage, MemberStep, Session, TeamRun};
use snowkite_core::rules::js;
use snowkite_core::rules::teams::MAX_RECRUIT_KOS;
use snowkite_core::state::list::session_line::plain;
use snowkite_core::state::teams::runs::{handed_in, script_end};
use snowkite_core::words::t;

use super::people::{Person, can_send_back};
use super::thread::face;
use super::{Shown, View, allowed, open_person, script};
use crate::icons::marks::MarkSize;
use crate::kit::{Button, Field, Tone, cut, digits, icon_button};
use crate::screens::questions;
use crate::screens::shared::marks::session_pin;
use crate::screens::shared::media::Prose;
use crate::theme::sizes;
use crate::{Snowkite, icons};

/// The most of a word said with a go.
const WORD: usize = 2000;
/// How tall what was handed in, or what is to be done, may be before it scrolls.
const HANDED: f32 = 160.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    Ask,
    Blocked,
    Ko,
    Go,
    Interrupted,
}

struct Request<'a> {
    what: What,
    id: String,
    person: &'a Person,
    own: Option<&'a Session>,
}

impl Request<'_> {
    /// Another request of the same agent is another one: it is not put aside with the last.
    fn mark(&self) -> String {
        let asked = self.own.filter(|_| self.what == What::Ask).and_then(|own| own.permissions.first());
        asked.map_or_else(|| self.id.clone(), |asked| asked.request_id.clone())
    }

    /// Its first words, for its line.
    fn about(&self) -> String {
        match self.what {
            What::Ask => self.own.and_then(|own| own.permissions.first()).map(|prompt| questions::fold::summary(prompt).1).unwrap_or_default(),
            What::Blocked => self.person.blocked.join(" · "),
            What::Ko => self.person.ko.clone().unwrap_or_default(),
            What::Go => self.person.part.clone(),
            What::Interrupted => String::new(),
        }
    }

    /// Its title says it all: what to do about it stands on the same line, without a card.
    fn bare(&self) -> bool {
        self.what == What::Interrupted || self.what == What::Blocked && self.person.blocked.is_empty()
    }
}

/// Those that need an answer first come first. One for each session that asks: its card goes through its own questions.
fn requests<'a>(app: &'a Snowkite, run: &TeamRun, view: &'a View) -> Vec<Request<'a>> {
    if run.ended == Some(true) {
        return vec![];
    }
    let halted = run.halted == Some(true);
    let relaunches = allowed(app, "relaunchTeamMember") && !halted;
    let is = |what: What, person: &Person, own: Option<&Session>| match what {
        What::Ask => own.is_some_and(|own| !own.permissions.is_empty()),
        What::Blocked => person.is(MemberStep::Blocked),
        What::Ko => !person.holds.is_empty() || person.worn_out,
        What::Go => !halted && person.asks_go,
        What::Interrupted => relaunches && (person.is(MemberStep::Interrupted) || (person.skippable && person.is(MemberStep::Failed))),
    };
    let mut all = vec![];
    for (what, name) in [(What::Ask, "ask"), (What::Blocked, "blocked"), (What::Ko, "ko"), (What::Go, "go"), (What::Interrupted, "stop")] {
        for person in &view.people {
            let own = person.own(app.state.sessions());
            if is(what, person, own) {
                all.push(Request { what, id: format!("{name}:{}", person.id), person, own });
            }
        }
    }
    all
}

/// What was put aside and is no longer asked may be asked again.
pub(super) fn unfold_gone(app: &mut Snowkite, id: &str) {
    let Some(run) = app.state.teams.pipelines().runs.iter().find(|run| run.id == id) else { return };
    let Some(view) = app.room.views.get(id).filter(|view| !view.folded.is_empty()) else { return };
    let there: Vec<String> = requests(app, run, view).iter().map(Request::mark).collect();
    if let Some(view) = app.room.views.get_mut(id) {
        view.folded.retain(|mark| there.contains(mark));
    }
}

pub(super) fn draw(app: &Snowkite, shown: &Shown, cx: &mut Cx<Snowkite>) -> Option<El> {
    let (run, view) = (shown.run, shown.view);
    let all = requests(app, run, view);
    let at = all.iter().position(|one| Some(&one.id) == view.chosen.as_ref()).unwrap_or(0);
    let one = all.get(at)?;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let id = &run.id;
    let words = &t().teams.salon;
    let name = &one.person.name;
    let title = match one.what {
        What::Go => one.person.pause.clone().unwrap_or_else(|| (words.go_title)(name)),
        What::Blocked => (words.blocked_title)(name),
        What::Ko => (words.ko_title)(name),
        What::Interrupted if one.person.is(MemberStep::Failed) => (words.failed_title)(name),
        What::Interrupted => (words.interrupted_title)(name),
        What::Ask => {
            let first = one.own.and_then(|own| own.permissions.first());
            if first.is_some_and(|first| first.secrets.is_some()) { (words.asks_key)(name) } else { (words.asks)(name, first.is_some_and(|first| first.questions.is_some())) }
        }
    };

    let mut whole = col().key(format!("requests-{id}")).role("region").label(words.requests).w_full().min_h(0.0).gap(4.0).px(12.0).pt(12.0).pb(10.0);
    let mark_of = one.mark();
    let folded = !one.bare() && view.folded.contains(&mark_of);
    let arrow = (!one.bare()).then(|| {
        let (run, mark) = (id.clone(), mark_of.clone());
        questions::fold::arrow(id, folded, false, theme, move |app, _| {
            if let Some(view) = app.room.views.get_mut(&run)
                && !view.folded.remove(&mark)
            {
                view.folded.insert(mark.clone());
            }
        })
    });
    // the card of a go says its own title
    let titled = one.what != What::Go || all.len() > 1 || folded;
    let mut arrow = arrow;
    if titled {
        let ink = if matches!(one.what, What::Interrupted | What::Ko) { c.error } else { c.permission };
        let mark = match (one.what, one.own) {
            (What::Ask, Some(own)) => session_pin(&format!("ask-pin-{id}"), own, app.state.store.seen(), false, None, false, theme),
            _ => face(&format!("ask-mark-{id}"), one.person, MarkSize::Xs, theme),
        };
        let who = row().key(format!("ask-who-{id}")).gap(6.0).items_center().shrink().min_w(0.0).radius(sizes::RADIUS_XS).focus_ring(2.0, 2.0, c.focus).child(mark);
        let said = text(title.clone()).font(sizes::LABEL).color(ink).shrink().min_w(0.0);
        // beside a button, it goes on under itself rather than being cut
        let who = who.child(if one.bare() { said.wrap() } else { said.truncate() });
        let reaches = one.person.script.is_some() || one.own.is_some();
        let who = if reaches {
            headless::Button::new(who.cursor(Cursor::Pointer).help(one.person.opens()))
                .label(title)
                .description(one.person.opens())
                .on_press(open_person(id, &one.person.id))
                .build()
        } else {
            who.role("heading").label(title)
        };
        let mut head = row().w_full().gap(8.0).items_center().child(who);
        let about = folded.then(|| plain(&one.about())).filter(|about| !about.is_empty());
        head = head.child(match about {
            Some(about) => text(about).font(sizes::SMALL).color(c.text_muted).truncate().grow(1.0).flex_basis(0.0).min_w(0.0),
            None => el().grow(1.0),
        });
        if one.bare() {
            head = head.child(row().shrink_by(0.0).gap(8.0).child(act(id, one).build(theme)).children(skip(app, run, one).map(|skip| skip.build(theme))));
        }
        if all.len() > 1 {
            head = head.child(pager(app, id, &all, at));
        }
        head = head.children(arrow.take());
        whole = whole.child(head);
    }
    if one.bare() || folded {
        return Some(whole);
    }
    let body = match one.what {
        What::Go => go_card(app, shown, one.person, arrow),
        What::Ask => one.own.map(|own| questions::in_room(app, &own.id, cx)).unwrap_or_else(el),
        What::Blocked if one.person.blocked_again && !one.person.blocked.is_empty() => again(app, run, one, view.again.as_ref() == Some(&one.id)),
        _ => stuck_card(app, run, one),
    };
    Some(
        whole.child(
            col()
                .key(format!("request-{id}-{}", one.id))
                .w_full()
                .min_h(0.0)
                .shrink()
                .pt(if one.what == What::Ask { 6.0 } else { 0.0 })
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(12.0)
                .child(body),
        ),
    )
}

/// "1 of 2", and the arrows to the others.
fn pager(app: &Snowkite, id: &str, all: &[Request], at: usize) -> El {
    let theme = &app.look.theme;
    let words = &t().teams.salon;
    let to = |key: &str, label: &str, icon: El, by: usize| {
        let (id, next) = (id.to_owned(), all[(at + by) % all.len()].id.clone());
        let icon = row().center().child(icons::sized(icon, sizes::ICON_SM).color(theme.colors.text_muted).group_color(theme.colors.text));
        icon_button(format!("{key}-{id}"), label, icon).small().on_press(move |app: &mut Snowkite, _: &mut Tx| {
            if let Some(view) = app.room.views.get_mut(&id) {
                view.chosen = Some(next.clone());
            }
        })
    };
    let said = (words.request_count)((at + 1) as f64, all.len() as f64);
    let count = digits(text(said.clone()).font(sizes::SMALL).color(theme.colors.text_muted));
    row()
        .gap(2.0)
        .items_center()
        .child(to("ask-previous", words.previous_request, icons::chevron_left(), all.len() - 1).build(theme))
        .child(el().role("status").label(said).live_region(LiveRegion::Polite).child(count.a11y_hidden()))
        .child(to("ask-next", words.next_request, icons::chevron_right(), 1).build(theme))
}

/// A block the user was told before: one line, and its card once pressed.
fn again(app: &Snowkite, run: &TeamRun, one: &Request, open: bool) -> El {
    let id = &run.id;
    let c = &app.look.theme.colors;
    let said = one.person.blocked.join(" · ");
    let chevron = icons::sized(if open { icons::chevron_down() } else { icons::chevron_right() }, sizes::ICON_XS).color(c.text_muted);
    let line = row().key(format!("ask-again-{id}")).w_full().min_h(20.0).gap(4.0).items_center().radius(sizes::RADIUS_XS).cursor(Cursor::Pointer).focus_ring(2.0, 0.0, c.focus);
    // open, the card says it
    let line = line.child(chevron).children((!open).then(|| text(said.clone()).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0)));
    let (view_of, request) = (id.to_owned(), one.id.clone());
    let line = headless::Button::new(line).label(said).on_press(move |app: &mut Snowkite, _: &mut Tx| {
        if let Some(view) = app.room.views.get_mut(&view_of) {
            view.again = (!open).then(|| request.clone());
        }
    });
    col().w_full().gap(sizes::SPACE_2).child(line.build().expanded(open)).children(open.then(|| stuck_card(app, run, one)))
}

/// The one thing to do about an agent that is blocked, gave a KO or was interrupted.
fn act(id: &str, one: &Request) -> Button {
    let person = one.person;
    let key = format!("ask-act-{id}");
    let talk = |label: String| Button::new(key.clone(), label).icon(icons::message()).tone(Tone::Primary).on_press(open_person(id, &person.id));
    match one.what {
        What::Blocked if one.bare() => talk(t().teams.run.answer.to_owned()).disabled(one.own.is_none()),
        What::Blocked => talk((t().teams.salon.answer)(&person.name)).disabled(one.own.is_none()),
        What::Ko => talk(person.opens()).disabled(one.own.is_none() && person.script.is_none()),
        _ => script::relaunch(&key, t().teams.flow.relaunch, id, &person.id),
    }
}

/// What to do about an agent added during the run besides: what comes next starts without its work.
fn skip(app: &Snowkite, run: &TeamRun, one: &Request) -> Option<Button> {
    let stopped = matches!(one.what, What::Blocked | What::Interrupted) && one.person.skippable;
    if !stopped || run.halted == Some(true) || !allowed(app, "skipTeamMember") {
        return None;
    }
    let words = &t().teams.salon;
    let message = ClientMessage::SkipTeamMember { run_id: run.id.clone(), member_id: one.person.id.clone() };
    Some(Button::new(format!("ask-skip-{}", run.id), words.skip).icon(icons::next()).help(words.skip_hint).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
        app.act(tx, |desk| desk.send(&message));
    }))
}

/// Blocked or a KO: why, and the one thing to do about it.
fn stuck_card(app: &Snowkite, run: &TeamRun, one: &Request) -> El {
    let id = &run.id;
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.salon;
    let person = one.person;
    let label = if one.what == What::Ko { (words.ko_title)(&person.name) } else { (words.blocked_title)(&person.name) };
    let why = if one.what == What::Blocked { person.blocked.join("\n") } else { person.ko.clone().unwrap_or_default() };
    let mut card = col().role("group").label(label).w_full().gap(4.0).pt(4.0);
    if !why.is_empty() {
        let why = text(why).font(sizes::BODY).color(c.text).wrap_anywhere().w_full().selectable(true);
        card = card.child(col().key("why").w_full().max_h(HANDED).scroll(ScrollSpec::default()).child(why));
    }
    if one.what == What::Ko && person.worn_out {
        card = card.child(text((words.ko_worn)(MAX_RECRUIT_KOS as f64)).font(sizes::SMALL).color(c.text_muted).wrap());
    }
    if one.what == What::Ko && !person.holds.is_empty() {
        card = card.child(text((words.ko_holds)(&person.holds.join(", "))).font(sizes::SMALL).color(c.text_muted).wrap());
    }
    card.child(row().w_full().pt(6.0).justify_end().gap(8.0).children(skip(app, run, one).map(|skip| skip.build(theme))).child(act(id, one).build(theme)))
}

/// The user's go: what was handed in or what is to be done, a word to add, and the answer.
fn go_card(app: &Snowkite, shown: &Shown, person: &Person, arrow: Option<El>) -> El {
    let (run, view) = (shown.run, shown.view);
    let theme = &app.look.theme;
    let c = &theme.colors;
    let words = &t().teams.salon;
    let own = &t().teams.pipes;
    let id = &run.id;
    let name = &person.name;
    let previous = person.after.iter().filter_map(|id| view.people.iter().find(|each| each.id == *id && each.is(MemberStep::Done))).next_back();
    let back = previous.and_then(|previous| run.members.iter().find(|member| member.member_id == previous.id));

    let part = |label: String, body: El| {
        let label = text(label).font(sizes::LABEL).color(c.text_muted).wrap();
        col().w_full().gap(4.0).child(label).child(body)
    };
    let scrolled = |key: &str, words: &str| {
        col().key(key.to_owned()).w_full().max_h(HANDED).scroll(ScrollSpec::default()).child(Prose::new(&format!("{key}-{id}"), words).run_in(&shown.lead.id).build(app))
    };
    let handed = previous.and_then(|previous| {
        if previous.script.is_none() {
            let told = || previous.own(app.state.sessions()).map(|session| session.last_words.as_ref().unwrap_or(&session.last_message).as_str());
            let said = handed_in(run, &previous.id).or_else(told).filter(|said| !said.is_empty())?;
            return Some(scrolled("handed", said));
        }
        Some(script::result(&format!("handed-{id}"), script_end(back)?, vec![], false, theme))
    });

    let title = row().w_full().gap(8.0).items_center().child(face(&format!("go-mark-{id}"), person, MarkSize::Sm, theme));
    let mut card = col().role("group").label((words.go_label)(name)).w_full().gap(8.0);
    card = card.child(title.child(text((words.go_title)(name)).font(sizes::STRONG).color(c.text).truncate().shrink().min_w(0.0)).child(el().grow(1.0)).children(arrow));
    card = match (handed, previous) {
        (Some(handed), Some(previous)) => card.child(part((words.go_from)(&previous.name), handed)),
        _ if !person.part.is_empty() => card.child(part((words.go_task)(name), scrolled("task", &person.part))),
        _ => card,
    };
    if let Some(command) = person.script.as_ref().filter(|command| !command.is_empty()) {
        card = card.child(part((words.go_task)(name), script::written("go-command", command, vec![], false, theme)));
    }

    let mut actions = row().w_full().flex_wrap().justify_end().gap(8.0);
    if let (Some(previous), Some(_)) = (previous, back.filter(|back| can_send_back(back))) {
        let (run, member, step) = (id.clone(), previous.id.clone(), person.id.clone());
        let send = Button::new(format!("send-back-{id}"), (own.send_back_to)(&previous.name)).icon(icons::turn_left()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
            let note = word(app, &run, &step);
            answer(app, &run, &step, ClientMessage::SendBackTeamMember { run_id: run.clone(), member_id: member.clone(), note }, tx);
        });
        actions = actions.child(send.build(theme));
    }
    let go = |go: bool| {
        let (run, step) = (id.clone(), person.id.clone());
        move |app: &mut Snowkite, tx: &mut Tx| {
            let words = Some(word(app, &run, &step)).filter(|word| !word.is_empty());
            answer(app, &run, &step, ClientMessage::ApproveTeamMember { run_id: run.clone(), member_id: step.clone(), go: (!go).then_some(false), words }, tx);
        }
    };
    let no = Button::new(format!("no-go-{id}"), own.no_go).help(own.no_go_hint).on_press(go(false));
    // as wide as a main button is there
    let yes = Button::new(format!("go-{id}"), t().teams.flow.go).icon(icons::play()).tone(Tone::Primary).on_press(go(true)).build(theme).min_w(80.0);
    actions = actions.child(no.build(theme)).child(yes);

    let empty = TextEdit::default();
    let (run, step) = (id.clone(), person.id.clone());
    let label = (own.go_word)(name);
    let (typed, kept) = ((run.clone(), step.clone()), (run, step));
    let field = Field::new(format!("go-word-{id}"), label.clone(), view.words.get(&person.id).unwrap_or(&empty)).placeholder(label);
    let field = field.on_edit(move |app: &mut Snowkite| app.room.edit(&typed.0, |view| Some(view.words.entry(typed.1.clone()).or_default())));
    let field = field.on_change(move |app: &mut Snowkite, _| cut(app.room.edit(&kept.0, |view| Some(view.words.entry(kept.1.clone()).or_default())), WORD)).on_submit(go(true));
    card.child(field.build(theme)).child(actions)
}

/// What was written beside the go of this step.
fn word(app: &Snowkite, run: &str, step: &str) -> String {
    app.room.views.get(run).and_then(|view| view.words.get(step)).map(|word| js::trim(&word.text).to_owned()).unwrap_or_default()
}

/// Sends an answer. What was written goes with it, or stays when it cannot leave.
fn answer(app: &mut Snowkite, run: &str, step: &str, message: ClientMessage, tx: &mut Tx) {
    if app.act(tx, |desk| desk.send(&message))
        && let Some(word) = app.room.views.get_mut(run).and_then(|view| view.words.get_mut(step))
    {
        word.clear();
    }
}
