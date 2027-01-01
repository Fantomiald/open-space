//! What the notch draws: black, joined to the edge of the screen where there is a notch, a pill elsewhere.

use rune::{Anim, Color, Cursor, Cx, El, Icon, ScrollSpec, Shadow, TextStyle, Transition, Tx, col, el, icon, row, text};
use rune_kit::headless;
use snowkite_core::help::format::{duration, folder_name};
use snowkite_core::protocol::{PermissionDecision, PermissionPrompt, Question};
use snowkite_core::state::list::labels::{Words, request_title, state_label};
use snowkite_core::state::list::queue::attention_kind;
use snowkite_core::state::list::session_line::{from_sentence, plain};
use snowkite_core::state::list::status::Status;
use snowkite_core::words::t;

use super::lines::{Agent, Line, Need, counts, last_words, lines};
use super::{COUNT_GAP, EAR_SIDE, LOGO, MARK, NUMBER_GAP, SHOULDER, View, choose, decide, left, line, moved, number_width, open, send, show, start, typed};
use crate::kit::{self, Button, Field, Tone, digits, icon_button, ring};
use crate::screens::accounts::claude::usual_usage;
use crate::screens::new_session;
use crate::screens::shared::marks::status_mark;
use crate::theme::{Theme, sizes};
use crate::{Snowkite, icons};

pub const REPLY: &str = "notch-reply";
pub const TASK: &str = "notch-task";

const FOLDERS: usize = 4;
const ROUND: f32 = 20.0;
const TITLE: TextStyle = TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD);
const NAME: TextStyle = TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM);
const LOOSE: f32 = sizes::TEXT_SM * 1.5;

static KITE: Icon = Icon::svg("kite", include_str!("../../../assets/notch/kite.svg"));
static CORNER: Icon = Icon::svg("notch-corner", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="currentColor"><path d="M0 0H10V10A10 10 0 0 0 0 0Z"/></svg>"#);
static OTHER_CORNER: Icon =
    Icon::svg("notch-other-corner", r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="currentColor"><path d="M10 0H0V10A10 10 0 0 1 10 0Z"/></svg>"#);

pub fn view(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    drawn(app, app.notch.is_open() && app.notch.drawn, app.notch.drawn, true, cx)
}

/// As it is closed, whatever it shows.
pub fn behind(app: &Snowkite, cx: &mut Cx<Snowkite>) -> El {
    let behind = drawn(app, false, true, false, cx);
    // read out in the place of the empty one in front
    if app.notch.drawn { behind.a11y_hidden() } else { behind }
}

/// `seen`: not one that lets the one behind be seen; `glides`: the one that opens and closes.
fn drawn(app: &Snowkite, shown: bool, seen: bool, glides: bool, cx: &mut Cx<Snowkite>) -> El {
    let theme = &app.notch.theme;
    kit::dress(theme, cx);
    if app.look.choice().still() {
        cx.reduced_motion(true);
    }
    let Some(spot) = app.notch.spot else { return el() };
    let draw = Draw { app, theme, now: cx.unix_ms(), shown, glides };
    let all = lines(app);
    let open = app.notch.open_width(spot);
    let (_, closed_height) = spot.size(app.notch.ear, app.notch.scale);
    let head = if shown { app.notch.head(spot) } else { closed_height };
    let round = if shown { ROUND } else { spot.notch.map_or(closed_height / 2.0, |_| 10.0) };
    let corners = if spot.notch.is_some() { [0.0, 0.0, round, round] } else { [round; 4] };
    let still = cx.is_reduced_motion();
    app.notch.still.set(still);

    let page = shown.then(|| {
        let page = draw.page(&all).on_layout_tx(|app: &mut Snowkite, [_, _, _, height]: [f32; 4], tx: &mut Tx| {
            if (app.notch.height - height).abs() >= 0.5 {
                app.notch.height = height;
                tx.animated();
            }
        });
        let page = col().key("notch-page").absolute(0.0, head).w(open).shrink_by(0.0).child(page);
        page.transition(Transition::opacity()).transition_motion(sizes::ease(0.24), sizes::ease(0.1)).enter_delay(if still { 0.0 } else { 0.08 }).enter_in_instant()
    });
    let body = col()
        .key("notch")
        .role("region")
        .label(t().common.notch.label)
        .shrink_by(0.0)
        .corners(corners)
        .clip_corners(corners)
        .fill(Color::BLACK)
        .child(draw.ears(&all, head))
        .children(page);
    let body = if shown { body.box_shadow(Shadow { x: 0.0, y: 10.0, blur: 24.0, spread: 0.0, color: Color::BLACK.alpha(0.4), inset: false }) } else { body };
    // where the open one starts, in its window, then how far from there this one does
    let start = (spot.center - f64::from(open) / 2.0 - spot.left(cx.window_width())) as f32;
    let inward = el().key("notch-inward").h(1.0).shrink_by(0.0);
    let (body, inward) = if glides {
        let [width, height, from] = &app.notch.moves.drawn;
        (body.live_width(width).live_height(height), inward.live_width(from))
    } else {
        let closed = app.notch.shape(spot, 0.0, closed_height);
        (body.w(closed.width).h(closed.height), inward.w(closed.inward))
    };
    let corner = |shape: &'static Icon| icon(shape, SHOULDER).color(Color::BLACK).shrink_by(0.0).a11y_hidden();
    let joined = spot.notch.is_some() && (shown || app.notch.ear > 0.0);
    let whole = row().key("notch-whole").items_start().shrink_by(0.0).opacity(if seen { 1.0 } else { 0.0 }).opacity_motion(Anim::INSTANT);
    let whole = if joined { whole.ml(-SHOULDER).child(corner(&CORNER)).child(body).children(shown.then(|| corner(&OTHER_CORNER))) } else { whole.child(body) };
    let top = if spot.notch.is_none() { 4.0 } else { 0.0 };
    let placed = row()
        .key("notch-placed")
        .absolute(start, top)
        .items_start()
        .child(inward)
        .child(el().shrink_by(0.0).on_hover_change(left).on_pointer_move_local(|app: &mut Snowkite, _, tx: &mut Tx| moved(app, tx)).child(whole));
    el().w_full().h_full().child(placed)
}

struct Draw<'a> {
    app: &'a Snowkite,
    theme: &'a Theme,
    now: i64,
    /// open
    shown: bool,
    /// the one in front
    glides: bool,
}

impl Draw<'_> {
    /// Each side of the notch: the logo, and how many agents are in each state.
    fn ears(&self, all: &[Line], height: f32) -> El {
        let c = &self.theme.colors;
        let shown = self.shown;
        let counts = if self.app.connected { counts(all) } else { vec![] };
        let said = if !self.app.connected {
            t().common.notch.away.to_owned()
        } else if counts.is_empty() {
            t().common.notch.idle.to_owned()
        } else {
            counts.iter().map(|(_, _, said)| said.as_str()).collect::<Vec<_>>().join(", ")
        };
        let logo = if self.app.connected { c.text } else { c.text_faint };
        let kite = icon(&KITE, if shown { 18.0 } else { LOGO }).color(logo).shrink_by(0.0).key("notch-kite").enter_in_instant().a11y_hidden();
        let count = |(status, count, said): (Status, usize, String)| {
            let number = digits(text(count.min(99).to_string()).font(sizes::LABEL).color(c.text));
            let mark = match status {
                Status::Working => self.under_way(),
                _ => status_mark("notch-state", Some(status), &said, self.theme),
            };
            let key = format!("notch-count-{status:?}-{shown}");
            row()
                .key(key)
                .enter_in_instant()
                .gap(NUMBER_GAP)
                .shrink_by(0.0)
                .items_center()
                .child(mark)
                .child(el().w(number_width(count)).shrink_by(0.0).child(number))
                .a11y_hidden()
        };
        let numbers = row().gap(COUNT_GAP).items_center().shrink_by(0.0).children(counts.into_iter().map(count));
        let ears = row().w_full().h(height).shrink_by(0.0).px(if shown { 16.0 } else { EAR_SIDE }).items_center().cursor(Cursor::Pointer);
        let ears = if shown {
            ears.child(kite).child(el().grow(1.0)).child(numbers)
        } else if self.app.notch.ear > 0.0 {
            ears.gap(COUNT_GAP).child(kite).child(numbers)
        } else {
            ears
        };
        let press = |app: &mut Snowkite, tx: &mut Tx| {
            let to = if app.notch.view == View::List { View::Closed } else { View::List };
            show(app, to, tx);
        };
        headless::Button::new(ears.key("notch-ears")).label(said).expanded(shown).on_press(press).build()
    }

    /// The state of a line: at work, the circle of the list of sessions.
    fn mark(&self, status: Option<Status>) -> El {
        match status {
            Some(Status::Working | Status::Compacting) => self.circle(),
            _ => status_mark("state", status, "", self.theme).a11y_hidden(),
        }
    }

    fn circle(&self) -> El {
        el().size(MARK, MARK).shrink_by(0.0).child(icons::sized(icons::starting(), MARK).color(self.theme.colors.working)).a11y_hidden()
    }

    /// The circle beside the number of those at work. The system turns the one of the closed notch, always in sight, where it can.
    fn under_way(&self) -> El {
        if self.shown || cfg!(not(target_os = "macos")) {
            return self.circle();
        }
        let place = el().size(MARK, MARK).shrink_by(0.0);
        if self.glides {
            return if self.app.notch.drawn { self.circle() } else { place };
        }
        let place = place.key("notch-under-way").on_layout_tx(|app: &mut Snowkite, [x, y, _, _]: [f32; 4], _: &mut Tx| {
            app.notch.under_way = Some([x, y]);
            if let Some(wake) = &app.waker {
                wake();
            }
        });
        if self.app.notch.still.get() { place.child(self.circle()) } else { place }
    }

    fn page(&self, all: &[Line]) -> El {
        let page = col().w_full().px(16.0).pt(8.0).pb(16.0);
        if !self.app.connected {
            return page.child(self.said(t().common.notch.away, sizes::BODY, self.theme.colors.text_muted));
        }
        let app = self.app;
        match &self.app.notch.view {
            View::Closed => page,
            View::List => page.child(self.list(all)).child(self.foot()),
            View::New => page.child(self.new_one()),
            View::Ask(id) => page.children(line(app, id).map(|line| self.ask(&line))),
            View::Talk(id) => page.children(line(app, id).map(|line| self.talk(&line))),
        }
    }

    fn said(&self, words: &str, font: TextStyle, color: Color) -> El {
        text(words.to_owned()).font(font).color(color).wrap_anywhere().w_full()
    }

    fn back(&self) -> El {
        let back = icon_button("notch-back", t().common.notch.back, icons::back());
        el().ml(-6.0).shrink_by(0.0).child(back.on_press(|app: &mut Snowkite, tx: &mut Tx| show(app, View::List, tx)).build(self.theme))
    }

    fn head(&self, line: &Line, back: bool) -> El {
        let id = line.session.id.clone();
        let c = &self.theme.colors;
        let name = text(line.name.to_owned()).font(TITLE).color(c.text).truncate().shrink().min_w(0.0);
        let place = text(line.speaker().unwrap_or_else(|| folder_name(&line.session.cwd)).to_owned()).font(sizes::SMALL).color(c.text_muted).truncate().max_w(140.0);
        let opens = icon_button("notch-open", t().common.notch.open, icons::external_link()).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx));
        let words = row().grow(1.0).min_w(0.0).gap(8.0).items_baseline().child(name).child(place);
        row().w_full().h(28.0).gap(8.0).items_center().children(back.then(|| self.back())).child(words).child(el().mr(-6.0).shrink_by(0.0).child(opens.build(self.theme)))
    }

    fn list(&self, all: &[Line]) -> El {
        let c = &self.theme.colors;
        if all.is_empty() {
            return self.said(t().common.notch.idle, sizes::BODY, c.text_muted).py(8.0);
        }
        let rows = all.iter().map(|line| self.row(line));
        let rows = col().w_full().role("list").label(t().common.notch.label).children(rows);
        col().key("notch-list").mx(-8.0).max_h(self.app.notch.scale.list).scroll(ScrollSpec::default()).scroll_edge_fade(24.0).child(rows)
    }

    fn row(&self, line: &Line) -> El {
        let c = &self.theme.colors;
        let id = line.id.to_owned();
        let said = line.said(self.app);
        let said = line.speaker().map_or_else(|| said.clone(), |speaker| format!("{speaker}: {said}"));
        let ink = match line.status {
            _ if line.asks() => c.permission,
            Some(Status::Error) => c.error,
            _ => c.text_muted,
        };
        let status = if line.need.is_some() && !matches!(line.status, Some(Status::Question)) { Some(Status::Permission) } else { line.status };
        let mark = self.mark(status);
        let since = digits(text(duration(&Words, self.now - line.session.state_since as i64)).font(sizes::SMALL).color(c.text_muted).nowrap());
        let words = col().grow(1.0).min_w(0.0).child(self.name(line)).child(text(said.clone()).font(sizes::SMALL).color(ink).truncate().w_full());
        let body = row().key(format!("notch-row-{id}")).w_full().px(8.0).py(7.0).gap(12.0).items_center().radius(sizes::RADIUS_MD).cursor(Cursor::Pointer).hover_fill(c.tint_2);
        let body = body.child(mark).child(words).child(since);
        let there = line.opens_snowkite().then(|| line.session.id.clone());
        let press = move |app: &mut Snowkite, tx: &mut Tx| match &there {
            Some(session) => open(app, session, tx),
            None => show(app, View::Talk(id.clone()), tx),
        };
        headless::Button::new(ring(body, self.theme)).label(format!("{}, {said}", line.name)).on_press(press).build()
    }

    /// Its name, after the mark of a pipeline for one.
    fn name(&self, line: &Line) -> El {
        let c = &self.theme.colors;
        let mark = (!line.agents.is_empty()).then(|| icons::sized(icons::pipeline(), sizes::ICON_XS).color(c.text_muted).shrink_by(0.0));
        let name = text(line.name.to_owned()).font(NAME).color(c.text).truncate().shrink().min_w(0.0);
        row().w_full().gap(6.0).items_center().children(mark).child(name)
    }

    /// The agents of a pipeline, each with what it last said or where it is.
    fn agents(&self, line: &Line) -> El {
        let c = &self.theme.colors;
        let agent = |agent: &Agent| {
            let mark = self.mark(agent.status);
            let speaks = agent.session.is_some_and(|session| session.id == line.session.id);
            let said = match agent.session {
                Some(session) if agent.status.is_some() || agent.step.is_empty() => last_words(session, self.app),
                _ => agent.step.clone(),
            };
            let name = text(agent.name.clone()).font(NAME).color(if speaks { c.text } else { c.text_secondary }).truncate().max_w(130.0).shrink_by(0.0);
            let said = text(said).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0);
            row().w_full().h(28.0).gap(10.0).items_center().child(mark).child(name).child(said)
        };
        let agents = col().w_full().role("list").children(line.agents.iter().map(|one| agent(one).role("listitem")));
        col().key(format!("notch-agents-{}", line.id)).w_full().max_h(self.app.notch.scale.message).scroll(ScrollSpec::default()).scroll_edge_fade(24.0).child(agents)
    }

    /// A new session, and what is left of the usage.
    fn foot(&self) -> El {
        let c = &self.theme.colors;
        let words = &t().common.notch;
        let new = Button::new("notch-new", t().focus.new_session).icon(icons::plus()).on_press(|app: &mut Snowkite, tx: &mut Tx| show(app, View::New, tx));
        let used = |name: &str, percent: Option<f64>| {
            let percent = percent?;
            let ink = if percent >= 90.0 { c.permission } else { c.text_secondary };
            let number = digits(text(format!("{percent} %")).font(sizes::LABEL).color(ink));
            Some(row().gap(4.0).items_center().child(text(name.to_owned()).font(sizes::SMALL).color(c.text_muted)).child(number))
        };
        let usage = usual_usage(self.app, self.now as f64).map(|(five, longer)| row().gap(14.0).children(used(words.five_hours, five)).children(used(words.longer, longer)));
        let line = row().w_full().pt(12.0).items_center().justify_between().child(new.build(self.theme)).children(usage);
        col().w_full().pt(8.0).child(el().w_full().h(1.0).fill(c.tint_2)).child(line)
    }

    fn ask(&self, line: &Line) -> El {
        col().key(format!("notch-ask-{}", line.session.id)).w_full().child(self.head(line, true)).children(self.need(line, true))
    }

    /// What it waits for. `own`: with a field for an answer in one's own words, which a conversation has already.
    fn need(&self, line: &Line, own: bool) -> Option<El> {
        let id = line.session.id.as_str();
        Some(match line.need.as_ref()? {
            Need::Permission(prompt) => self.permission(id, prompt),
            Need::Choice(prompt, question) => self.choice(id, prompt, question, own),
            Need::There(why) => {
                let id = id.to_owned();
                let opens = Button::new("notch-there", t().common.notch.open).tone(Tone::Primary).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &id, tx));
                let why = self.said(why, sizes::BODY.lh(LOOSE), self.theme.colors.text_secondary);
                col().w_full().pt(4.0).gap(12.0).items_start().child(why).child(opens.build(self.theme))
            }
        })
    }

    fn permission(&self, id: &str, prompt: &PermissionPrompt) -> El {
        let c = &self.theme.colors;
        let words = &t().composer.permission;
        let why = prompt.reason.as_deref().filter(|why| !why.is_empty()).unwrap_or(request_title(&prompt.tool));
        let cause = prompt.cause.as_ref().filter(|cause| !cause.is_empty()).map(|cause| self.said(cause, sizes::SMALL, c.text_muted));
        let command = text(prompt.detail.clone()).font(sizes::SMALL.mono()).color(c.text).wrap_anywhere().w_full();
        let command = el().w_full().px(12.0).py(9.0).radius(sizes::RADIUS_MD).fill(c.node).child(command);
        let off = self.app.notch.answered.contains(&prompt.request_id);
        let button = |name: &str, words: &str, decision: PermissionDecision| {
            let (session, request) = (id.to_owned(), prompt.request_id.clone());
            Button::new(format!("notch-{name}"), words).disabled(off).on_press(move |app: &mut Snowkite, tx: &mut Tx| decide(app, &session, &request, decision.clone(), tx))
        };
        let rules = prompt.always.as_ref().filter(|rules| prompt.can_always && !rules.is_empty()).map(|rules| (words.always_scope)(rules));
        let always = prompt.can_always.then(|| button("always", words.always, PermissionDecision::Always).tone(Tone::Quiet));
        let allow = button("allow", words.yes, PermissionDecision::Allow).tone(Tone::Primary);
        let buttons = [allow, button("deny", words.no, PermissionDecision::Deny)].into_iter().chain(always).map(|button| button.build(self.theme));
        let asks = col().w_full().pt(4.0).child(self.said(why, sizes::BODY.lh(LOOSE), c.text_secondary)).children(cause);
        let scope = rules.map(|rules| self.said(&rules, sizes::CAPTION, c.text_muted));
        asks.child(el().w_full().py(12.0).child(command)).child(row().w_full().gap(8.0).items_center().children(buttons)).children(scope.map(|scope| scope.pt(8.0)))
    }

    fn choice(&self, id: &str, prompt: &PermissionPrompt, question: &Question, own: bool) -> El {
        let c = &self.theme.colors;
        let off = self.app.notch.answered.contains(&prompt.request_id);
        let options = question.options.iter().enumerate().map(|(at, option)| {
            let (session, request, asked, label) = (id.to_owned(), prompt.request_id.clone(), question.question.clone(), option.label.clone());
            let about = (!option.description.is_empty()).then(|| self.said(&option.description, sizes::SMALL, c.text_muted));
            let body = col().key(format!("notch-option-{at}")).w_full().px(12.0).py(8.0).radius(sizes::RADIUS_MD).fill(c.node);
            let body = body.child(self.said(&option.label, NAME, c.text)).children(about);
            let body = if off { body.opacity(0.6) } else { body.cursor(Cursor::Pointer).hover_fill(c.field) };
            let press = move |app: &mut Snowkite, tx: &mut Tx| {
                choose(app, &session, &request, &asked, &label, tx);
            };
            headless::Button::new(ring(body, self.theme)).label(option.label.clone()).description(option.description.clone()).disabled(off).on_press(press).build()
        });
        let options = col().w_full().gap(6.0).children(options);
        let asked = self.said(&question.question, sizes::BODY.lh(LOOSE), c.text_secondary);
        let hint = question.hint.as_ref().filter(|hint| !hint.is_empty()).map(|hint| self.said(hint, sizes::SMALL, c.text_muted));
        let field = own.then(|| self.answer(id, prompt, question));
        let whole = col().w_full().gap(8.0).child(asked).children(hint).child(options).children(field);
        col().key("notch-choice").w_full().pt(4.0).max_h(self.app.notch.scale.list + 60.0).scroll(ScrollSpec::default()).child(whole)
    }

    /// An answer in one's own words.
    fn answer(&self, id: &str, prompt: &PermissionPrompt, question: &Question) -> El {
        let (session, request, asked) = (id.to_owned(), prompt.request_id.clone(), question.question.clone());
        self.field(REPLY, id, t().recap.other_answer, t().recap.send, move |app, tx| {
            let said = typed(app, &session);
            if !said.is_empty() && choose(app, &session, &request, &asked, &said, tx) {
                app.notch.typed.remove(&session);
            }
        })
    }

    fn field(&self, key: &str, of: &str, label: &str, sends: &str, submit: impl Fn(&mut Snowkite, &mut Tx) + Clone + 'static) -> El {
        let nothing = rune::TextEdit::default();
        let edit = self.app.notch.typed.get(of).unwrap_or(&nothing);
        let (owner, press) = (of.to_owned(), submit.clone());
        let field = Field::new(key, label, edit).placeholder(label).rows(1, 4);
        let field = field.on_edit(move |app: &mut Snowkite| app.notch.typed.entry(owner.clone()).or_default()).on_submit(submit);
        let button = icon_button(format!("{key}-send"), sends, icons::send_up()).disabled(typed(self.app, of).is_empty()).on_press(press);
        row().w_full().gap(6.0).items_end().child(col().grow(1.0).min_w(0.0).child(field.build(self.theme))).child(button.build(self.theme))
    }

    /// The last words of an agent, what it waits for, and an answer.
    fn talk(&self, line: &Line) -> El {
        let c = &self.theme.colors;
        let id = &line.session.id;
        if !line.agents.is_empty() {
            let session = id.clone();
            let opens = || Button::new("notch-there", t().common.notch.open).on_press(move |app: &mut Snowkite, tx: &mut Tx| open(app, &session, tx));
            let end = if line.need.is_some() { self.need(line, true) } else { Some(row().child(opens().build(self.theme))) };
            let whole = col().key(format!("notch-talk-{}", line.id)).w_full().gap(10.0);
            return whole.child(self.head(line, true)).child(self.agents(line)).children(end);
        }
        let last = plain(&line.session.last_message);
        let last = from_sentence(&last);
        let last = (!last.is_empty()).then(|| {
            let words = self.said(last, sizes::BODY.lh(LOOSE), c.text_secondary).selectable(true);
            col().key(format!("notch-last-{id}")).w_full().max_h(self.app.notch.scale.message).scroll(ScrollSpec::default()).child(words)
        });
        let state = line.need.is_none().then(|| {
            let mark = line.status.map(|status| self.mark(Some(status)));
            let said = line.error().unwrap_or_else(|| state_label(line.session, attention_kind(line.session, self.app.state.store.seen()))).to_owned();
            row().w_full().gap(8.0).items_center().children(mark).child(text(said).font(sizes::SMALL).color(c.text_muted).truncate().shrink().min_w(0.0))
        });
        let session = id.clone();
        let end =
            if line.need.is_some() { self.need(line, true) } else { Some(self.field(REPLY, id, t().common.notch.reply, t().recap.send, move |app, tx| send(app, &session, tx))) };
        col().key(format!("notch-talk-{id}")).w_full().gap(10.0).child(self.head(line, true)).children(last).children(state).children(end)
    }

    fn new_one(&self) -> El {
        let c = &self.theme.colors;
        let folders = folders(self.app);
        let chosen = self.app.notch.folder.clone().filter(|folder| folders.contains(folder)).or_else(|| folders.first().cloned()).unwrap_or_default();
        let choices = folders.iter().map(|folder| {
            let own = folder.clone();
            let choice = Button::new(format!("notch-folder-{folder}"), folder_name(folder)).pressed(*folder == chosen).help(folder.clone());
            let choice = choice.tone(if *folder == chosen { Tone::Secondary } else { Tone::Quiet });
            choice.on_press(move |app: &mut Snowkite, _: &mut Tx| app.notch.folder = Some(own.clone())).build(self.theme)
        });
        let choices = row().w_full().flex_wrap().gap(6.0).py(12.0).children(choices);
        let title = text(t().focus.new_session).font(TITLE).color(c.text);
        let field = self.field(TASK, "", t().common.notch.task, t().common.notch.start, move |app, tx| start(app, &chosen, tx));
        col().key("notch-new-one").w_full().child(row().h(28.0).gap(8.0).items_center().child(self.back()).child(title)).child(choices).child(field)
    }
}

/// Where a session would start, then where the last ones did.
fn folders(app: &Snowkite) -> Vec<String> {
    let (usual, machine, _) = new_session::offering(app);
    let mut recent: Vec<_> = app.state.sessions().iter().filter(|session| session.machine == machine && session.worktree.is_none() && session.team.is_none()).collect();
    recent.sort_by(|a, b| b.state_since.total_cmp(&a.state_since));
    let mut found: Vec<String> = vec![];
    for folder in std::iter::once(usual).chain(recent.into_iter().map(|session| session.cwd.clone())) {
        if !folder.is_empty() && !found.contains(&folder) {
            found.push(folder);
        }
    }
    found.truncate(FOLDERS);
    found
}
