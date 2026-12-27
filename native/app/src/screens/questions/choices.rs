//! The questions of an AskUserQuestion call, one at a time as in Claude Code: a tab per question and a last one to send
//! them, Previous and Next (or the arrow keys) in between. Picking the one choice of a question goes on to the next; a
//! question with several choices, or an answer of one's own, goes on with Next.

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use rune::{Cursor, El, Key, KeyEvent, LiveRegion, Mods, Shadow, TextStyle, Tx, col, el, row, text};
use rune_kit::headless;
use rune_kit::headless::text_field::TextField;
use snowkite_core::protocol::{PermissionDecision, PermissionPrompt, Question, Session};
use snowkite_core::rules::js;
use snowkite_core::rules::session_names::display_name;
use snowkite_core::state::thread::questions::question_answers;
use snowkite_core::words::t;

use super::permission::padded;
use super::{Asked, asked, asked_mut, decide, give, held, key, lens_of, now, on, words};
use crate::Snowkite;
use crate::kit::shown::kbd;
use crate::kit::{Button, Tone, ring};
use crate::screens::composer::dictation;
use crate::screens::shared::marks::session_pin;
use crate::theme::{Theme, sizes};

/// How long a picked choice stays in view before the next question comes.
const ADVANCE: Duration = Duration::from_millis(220);

fn questions(prompt: &PermissionPrompt) -> &[Question] {
    prompt.questions.as_deref().unwrap_or_default()
}

fn answers(questions: &[Question], asked: Option<&Asked>) -> BTreeMap<String, String> {
    let Some(asked) = asked else { return BTreeMap::new() };
    let other = asked.other.iter().map(|(question, edit)| (question.clone(), edit.text.clone())).collect();
    question_answers(questions, &asked.chosen, &other)
}

/// One question with one choice: the click answers it.
fn is_direct(questions: &[Question]) -> bool {
    matches!(questions, [only] if !only.multi_select)
}

/// The last step: with several questions, the summary where they are sent.
fn last(questions: &[Question]) -> usize {
    if questions.len() > 1 { questions.len() } else { 0 }
}

fn go(app: &mut Snowkite, id: &str, request: &str, to: impl FnOnce(usize) -> usize) {
    let Some(last) = super::prompt(app, id, request).map(|prompt| last(questions(prompt))) else { return };
    if let Some(asked) = asked_mut(app, id, request) {
        (asked.next, asked.step) = (None, to(asked.step).min(last));
    }
}

fn current(app: &Snowkite, id: &str, request: &str) -> Option<Question> {
    questions(super::prompt(app, id, request)?).get(asked(app, id, request)?.step).cloned()
}

fn pick(app: &mut Snowkite, id: &str, request: &str, label: &str, direct: bool, tx: &mut Tx) {
    let Some(question) = current(app, id, request) else { return };
    if direct {
        let given = BTreeMap::from([(question.question, label.to_owned())]);
        give(app, id, request, tx, |desk| desk.answer_questions(id, request, given, now()));
        return;
    }
    let Some(many) = super::prompt(app, id, request).map(|prompt| questions(prompt).len() > 1) else { return };
    let Some(asked) = asked_mut(app, id, request) else { return };
    let step = asked.step;
    let chosen = asked.chosen.entry(question.question.clone()).or_default();
    if question.multi_select {
        match chosen.iter().position(|each| each == label) {
            Some(at) => drop(chosen.remove(at)),
            None => chosen.push(label.to_owned()),
        }
        return;
    }
    let another = *chosen != [label];
    *chosen = vec![label.to_owned()];
    if let Some(edit) = asked.other.get_mut(&question.question) {
        edit.clear();
    }
    if many {
        asked.next = Some((asked.step + 1, super::clock() + ADVANCE));
        tx.wake_after(ADVANCE);
    }
    // it takes the place of what is being said
    if another {
        dictation::cancel(app, &answer_id(id, request, step), tx);
    }
}

fn answer_id(id: &str, request: &str, step: usize) -> String {
    format!("{}-{request}-{step}", other_key(id))
}

/// What dictation writes the answer of the question shown into. Its request gone, the words are for the message box.
pub(super) fn answer(app: &Snowkite, id: &str, request: &str) -> Option<dictation::Field> {
    let (asks, step) = (current(app, id, request)?, asked(app, id, request)?.step);
    let question = asks.question;
    let (of, by, name) = (id.to_owned(), request.to_owned(), question.clone());
    let several = asks.multi_select;
    let (whose, what) = (id.to_owned(), request.to_owned());
    let write = move |app: &mut Snowkite, words: &str, caret: usize, _: &mut Tx| {
        let Some(asked) = asked_mut(app, &whose, &what) else { return };
        let edit = asked.other.entry(question.clone()).or_default();
        // an undo away
        edit.set_selection(0, edit.text.len());
        edit.insert(words);
        edit.set_caret(caret);
        if !several && !js::trim(words).is_empty() {
            asked.chosen.remove(&question);
        }
    };
    let field = other_key(id);
    Some(dictation::Field {
        id: answer_id(id, request, step),
        form: key(id),
        edit: Rc::new(move |app| asked(app, &of, &by)?.other.get(&name)),
        write: Rc::new(write),
        keep: dictation::message(id).keep,
        send: Rc::new(on(id, request, submit)),
        focus: Rc::new(move |_, tx| tx.focus(field.clone(), false)),
    })
}

/// An answer of one's own takes the place of the one choice.
fn written(app: &mut Snowkite, id: &str, request: &str) {
    let Some(question) = current(app, id, request) else { return };
    let Some(asked) = asked_mut(app, id, request) else { return };
    // words typed right after a choice belong to this question: it stays
    asked.next = None;
    if !question.multi_select && asked.other.get(&question.question).is_some_and(|edit| !js::trim(&edit.text).is_empty()) {
        asked.chosen.remove(&question.question);
    }
}

/// Next, or the answers sent once there is one to each question.
fn submit(app: &mut Snowkite, id: &str, request: &str, tx: &mut Tx) {
    if asked(app, id, request).map(|asked| answer_id(id, request, asked.step)).is_some_and(|answer| dictation::sends_later(app, &answer, tx)) {
        return;
    }
    let Some(prompt) = super::prompt(app, id, request) else { return };
    let list = questions(prompt);
    let given = answers(list, asked(app, id, request));
    if list.len() > 1 && asked(app, id, request).is_some_and(|asked| asked.step < list.len()) {
        go(app, id, request, |step| step + 1);
    } else if list.iter().all(|question| given.contains_key(&question.question)) {
        give(app, id, request, tx, |desk| desk.answer_questions(id, request, given, now()));
    }
}

fn other_key(id: &str) -> String {
    format!("{}-other", key(id))
}

/// A digit picks a choice, the arrows move between the questions. What is typed in the field stays the field's.
fn pressed(app: &mut Snowkite, id: &str, request: &str, direct: bool, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(question) = current(app, id, request) else { return moved(app, id, request, event) };
    // Shift is let through: the digits of the top row need it on some keyboards
    let Mods { cmd, ctrl, alt, logo, .. } = event.mods;
    if cmd || ctrl || alt || logo || tx.focused() == Some(&other_key(id)) {
        return false;
    }
    if let Key::Text(digit) = &event.key
        && let Some(at) = digit.parse::<usize>().ok().filter(|at| (1..=9).contains(at))
    {
        if let Some(option) = question.options.get(at - 1) {
            pick(app, id, request, &option.label, direct, tx);
            return true;
        }
        if at == question.options.len() + 1 {
            tx.focus(other_key(id), false);
        }
        return at == question.options.len() + 1;
    }
    moved(app, id, request, event)
}

fn moved(app: &mut Snowkite, id: &str, request: &str, event: &KeyEvent) -> bool {
    let many = super::prompt(app, id, request).is_some_and(|prompt| questions(prompt).len() > 1);
    match event.key {
        Key::Right if many && event.mods == Mods::default() => go(app, id, request, |step| step + 1),
        Key::Left if many && event.mods == Mods::default() => go(app, id, request, |step| step.saturating_sub(1)),
        _ => return false,
    }
    true
}

/// `in_card`: beside its row of the list, where one question with one choice is answered by the click.
pub(super) fn prompt(app: &Snowkite, session: &Session, prompt: &PermissionPrompt, in_card: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.question;
    let (id, request) = (session.id.as_str(), prompt.request_id.as_str());
    let base = key(id);
    let list = questions(prompt);
    let state = asked(app, id, request);
    let answers = answers(list, state);
    let step = state.map_or(0, |asked| asked.step);
    let many = list.len() > 1;

    let head = (!in_card).then(|| {
        let name = (said.asks)(display_name(&session.name, session.title.as_deref()));
        row()
            .w_full()
            .gap(sizes::SPACE_2)
            .items_start()
            .mb(sizes::SPACE_2)
            .child(session_pin(&format!("{base}-pin"), session, app.state.store.seen(), false, None, false, theme))
            .child(words(name, sizes::SMALL, c.text_muted).shrink().min_w(0.0))
    });
    let direct = in_card && is_direct(list);
    // what a server says of its form
    let intro = (prompt.declinable && !prompt.detail.is_empty())
        .then(|| col().w_full().gap(sizes::SPACE_1).mb(sizes::SPACE_2).child(topic(&prompt.tool, theme)).child(words(prompt.detail.clone(), sizes::READING, c.text)));
    let keys = {
        let (id, request) = (id.to_owned(), request.to_owned());
        move |app: &mut Snowkite, event: &KeyEvent, tx: &mut Tx| pressed(app, &id, &request, direct, event, tx)
    };
    let body = match list.get(step) {
        Some(question) => one(app, id, request, question, state, direct),
        None => summary(id, request, list, &answers, theme),
    };
    let foot = (!direct || !answers.is_empty()).then(|| foot(app, id, prompt, &answers, step, theme));
    padded(col().key(base.clone()).w_full(), in_card)
        .role("form")
        .label(said.form_label)
        .focusable(true)
        .no_focus_ring()
        .on_key(keys)
        .children(head)
        .children(intro)
        .children(many.then(|| tabs(id, request, list, &answers, step, theme)))
        .child(body)
        .children(foot)
}

/// The name of a question, with the dot of what waits for the user.
fn topic(name: &str, theme: &Theme) -> El {
    let c = &theme.colors;
    let halo = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 3.0, color: c.permission_soft, inset: false };
    row()
        .gap(sizes::SPACE_2)
        .items_center()
        .child(el().size(7.0, 7.0).radius(3.5).fill(c.permission).box_shadow(halo))
        .child(text(name.to_owned()).font(TextStyle::new(sizes::TEXT_XS, sizes::SEMIBOLD)).color(c.permission).truncate().shrink())
}

fn header(question: &Question, at: usize) -> String {
    if question.header.is_empty() { (t().composer.question.numbered)(at as f64 + 1.0) } else { question.header.clone() }
}

fn tabs(id: &str, request: &str, list: &[Question], answers: &BTreeMap<String, String>, step: usize, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.question;
    let tab = |at: usize, name: String, answered: Option<bool>| {
        let on_it = at == step;
        let ink = if on_it || answered.is_none() { c.text } else { c.text_muted };
        let ring_of = Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 2.0, color: c.field, inset: true };
        let mark = answered.map(|answered| {
            let mark = el().size(12.8, 12.8).shrink_by(0.0).radius(6.4);
            if answered {
                mark.fill(c.accent).border(1.5, c.accent).child(el().absolute(1.5, 1.5).size(9.8, 9.8).radius(4.9).box_shadow(ring_of))
            } else {
                mark.border(1.5, ink).opacity(0.6)
            }
        });
        let face = row().h(sizes::HEIGHT_SMALL).px(sizes::SPACE_2).gap(sizes::SPACE_1).items_center().radius(sizes::RADIUS_SM).cursor(Cursor::Pointer).children(mark);
        let face = face.child(text(name.clone()).font(sizes::LABEL).color(ink).truncate().shrink().a11y_hidden());
        let face = if on_it { face.fill(c.tint_2) } else { face };
        let open = on(id, request, move |app, id, request, _| go(app, id, request, |_| at));
        ring(face, theme).key(format!("{}-tab-{at}", key(id))).role("tab").label(name).a11y_selected(on_it).focusable(true).on_press(open)
    };
    let all = list.iter().enumerate().map(|(at, question)| tab(at, header(question, at), Some(answers.contains_key(&question.question))));
    let all: Vec<El> = all.chain([tab(list.len(), said.send.to_owned(), None)]).collect();
    row().w_fit().max_w_full().flex_wrap().gap(1.0).padding(2.0).mb(10.0).radius(sizes::RADIUS_MD).fill(c.shade_2).role("tablist").label(said.tabs).children(all)
}

/// One question: its text, its choices (one, or several), and an answer of one's own at the end of the list.
fn one(app: &Snowkite, id: &str, request: &str, question: &Question, state: Option<&Asked>, direct: bool) -> El {
    let theme = &app.look.theme;
    let c = &theme.colors;
    let said = &t().composer.question;
    let picked = state.and_then(|asked| asked.chosen.get(&question.question)).map(Vec::as_slice).unwrap_or_default();
    let hint = |words_: &str| words(words_, sizes::CAPTION, c.text_muted).pl(2.0).mb(6.0);
    let options = question.options.iter().enumerate().map(|(at, option)| {
        let label = option.label.clone();
        let chosen = picked.contains(&label);
        let ink = if chosen { c.text } else { c.text_secondary };
        let about =
            (!option.description.is_empty()).then(|| words(option.description.clone(), TextStyle::new(sizes::TEXT_XS, sizes::REGULAR).lh(sizes::TEXT_XS * 1.4), c.text_muted));
        let named = words(label.clone(), TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM).lh(sizes::TEXT_SM * 1.4), ink);
        let line = choice_row(at + 1, chosen, theme).hover_fill(if chosen { c.tint_2 } else { c.tint_1 }).cursor(Cursor::Pointer);
        // its number stands by its name, not between the two lines
        let line = if about.is_some() { line.items_start() } else { line };
        let line = line.child(col().grow(1.0).min_w(0.0).child(named).children(about).a11y_hidden());
        let press = on(id, request, {
            let label = label.clone();
            move |app, id, request, tx| pick(app, id, request, &label, direct, tx)
        });
        let mut button = headless::Button::new(ring(line, theme).key(format!("{}-option-{at}", key(id)))).label(label).pressed(chosen).on_press(press);
        if !option.description.is_empty() {
            button = button.description(option.description.clone());
        }
        button.build()
    });
    let options: Vec<El> = options.collect();
    let dictated = answer(app, id, request);
    let mut own = own(id, request, question, state, theme);
    if let Some(field) = &dictated {
        // the field and the wave share the line, or have one each where it is narrow
        let control = row().min_w(0.0);
        let control = if dictation::busy(app, &field.id) { control.grow(1.0).flex_basis(208.0).max_w(320.0) } else { control.shrink_by(0.0).ml(-6.0) };
        own = own.child(control.child(dictation::control(app, field)));
    }
    col()
        .key(format!("question-{}", question.question))
        .w_full()
        .role("tabpanel")
        .label(if question.header.is_empty() { said.question } else { &question.header })
        .child(words(question.question.clone(), TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * 1.4), c.text).pl(2.0).mb(6.0))
        .children(question.hint.as_deref().filter(|words| !words.is_empty()).map(|words| hint(words).mt(-4.0)))
        .children(question.multi_select.then(|| hint(said.several).mt(-4.0)))
        .children(options)
        .child(own)
        .children(dictated.map(|field| dictation::note_under(app, &field)))
}

fn choice_row(number: usize, chosen: bool, theme: &Theme) -> El {
    let c = &theme.colors;
    // the key of a choice made is filled, as a button's
    let cap = if chosen {
        let number = text(number.to_string()).font(TextStyle::new(sizes::TEXT_2XS, sizes::MEDIUM)).color(c.accent_text);
        row().size(sizes::HEIGHT_TAG, sizes::HEIGHT_TAG).items_center().justify_center().radius(sizes::RADIUS_SM).fill(c.accent).child(number)
    } else {
        kbd(&number.to_string(), false, theme)
    };
    let line = row().w_full().min_h(sizes::CONTROL).px(sizes::SPACE_2).py(6.0).gap(10.0).items_center().radius(sizes::RADIUS_SM).child(cap.shrink_by(0.0).a11y_hidden());
    if chosen { line.fill(c.tint_2) } else { line }
}

fn own(id: &str, request: &str, question: &Question, state: Option<&Asked>, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.question;
    let empty = rune::TextEdit::default();
    let edit = state.and_then(|asked| asked.other.get(&question.question)).unwrap_or(&empty);
    let filled = !js::trim(&edit.text).is_empty();
    let lens = {
        let (id, request, question) = (id.to_owned(), request.to_owned(), question.question.clone());
        lens_of(move |app| asked_mut(app, &id, &request).map(|asked| asked.other.entry(question.clone()).or_default()))
    };
    let input = TextField::input(edit, sizes::SMALL)
        .key(other_key(id))
        .label(said.other)
        .placeholder(said.other_placeholder, c.text_faint)
        .on_edit_opt(lens)
        .on_change(on(id, request, |app, id, request, _| written(app, id, request)))
        .on_submit(on(id, request, submit))
        .build()
        .color(c.text)
        .no_focus_ring();
    let field = row()
        .role("textbox")
        .grow(1.0)
        .flex_basis(128.0)
        .min_w(0.0)
        .h(sizes::HEIGHT_SMALL)
        .px(sizes::SPACE_2)
        .items_center()
        .radius(sizes::RADIUS_SM)
        .fill(c.shade_1)
        .border(1.0, c.tint_2);
    let field = field.focus_within_ring(1.0, -1.0, c.accent.alpha(0.6)).child(input.grow(1.0).min_w(0.0));
    choice_row(question.options.len() + 1, filled, theme).flex_wrap().py(2.0).child(field)
}

fn summary(id: &str, request: &str, list: &[Question], answers: &BTreeMap<String, String>, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.question;
    let lines = list.iter().enumerate().map(|(at, question)| {
        let name = header(question, at);
        let given = answers.get(&question.question);
        let answer = given.cloned().unwrap_or(said.unanswered.to_owned());
        let line = col().w_full().gap(2.0).px(sizes::SPACE_3).py(sizes::SPACE_2).radius(sizes::RADIUS_SM).fill(c.tint_1).hover_fill(c.tint_2).cursor(Cursor::Pointer);
        let ink = if given.is_some() { c.text } else { c.text_muted };
        let line = line.child(topic(&name, theme).a11y_hidden()).child(words(answer.clone(), sizes::READING, ink).a11y_hidden());
        let open = on(id, request, move |app, id, request, _| go(app, id, request, |_| at));
        headless::Button::new(ring(line, theme).key(format!("{}-recap-{at}", key(id)))).label(format!("{name} {answer}")).on_press(open).build()
    });
    col()
        .w_full()
        .gap(sizes::SPACE_1)
        .role("tabpanel")
        .label(said.summary)
        .child(text(said.summary).font(TextStyle::new(sizes::TEXT_MD, sizes::SEMIBOLD).lh(sizes::TEXT_MD * 1.4)).color(c.text).pl(2.0).mb(6.0))
        .children(lines.collect::<Vec<_>>())
}

fn foot(app: &Snowkite, id: &str, prompt: &PermissionPrompt, answers: &BTreeMap<String, String>, step: usize, theme: &Theme) -> El {
    let c = &theme.colors;
    let said = &t().composer.question;
    let request = prompt.request_id.as_str();
    let base = key(id);
    let off = held(app, id, request);
    let list = questions(prompt);
    let many = list.len() > 1;
    let current = list.get(step);
    let missing = list.iter().filter(|question| !answers.contains_key(&question.question)).count();
    let status = match (current, many, missing) {
        (Some(_), true, _) => (said.step_of)(step as f64 + 1.0, list.len() as f64),
        (_, _, 0) => said.ready.to_owned(),
        (_, true, _) => (said.still_missing)(missing as f64),
        _ => said.pick_one.to_owned(),
    };
    let previous = many.then(|| {
        let back = on(id, request, |app, id, request, _| go(app, id, request, |step| step.saturating_sub(1)));
        Button::new(format!("{base}-previous"), said.previous).disabled(step == 0).on_press(back)
    });
    let decline = prompt.declinable.then(|| {
        Button::new(format!("{base}-decline"), said.decline).disabled(off).on_press(on(id, request, |app, id, request, tx| decide(app, id, request, PermissionDecision::Deny, tx)))
    });
    let on_goes = match current.filter(|_| many) {
        Some(question) => {
            let tone = if answers.contains_key(&question.question) { Tone::Primary } else { Tone::Secondary };
            Button::new(format!("{base}-next"), said.next).tone(tone)
        }
        None => {
            let name = if many { said.send_answers } else { said.answer };
            Button::new(format!("{base}-send"), name).tone(Tone::Primary).disabled(missing > 0 || off)
        }
    };
    let words = text(status.clone()).font(sizes::CAPTION).color(c.text_muted).truncate().shrink().a11y_hidden();
    let status = row().grow(1.0).min_w(0.0).role("status").label(status).live_region(LiveRegion::Polite).child(words);
    row()
        .w_full()
        .mt(sizes::SPACE_2)
        .gap(sizes::SPACE_2)
        .items_center()
        .children(previous.into_iter().chain(decline).map(|button| button.build(theme)))
        .child(status)
        .child(on_goes.on_press(on(id, request, submit)).build(theme))
}
