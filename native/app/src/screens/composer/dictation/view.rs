//! What dictation shows: the microphone, the capsule that takes its place, and the note above the field.

use atrium_core::state::thread::dictation::{elapsed_label, install_command};
use atrium_core::words::t;
use rune::{Color, Cursor, Cx, El, LiveRegion, LoopSpec, Recorder, Shadow, TextStyle, Tx, canvas_with_live, el, row, text};
use rune_kit::headless;

use super::{Dictation, Note, One, Step, cancel, pressed, pressing, retry, stop};
use crate::Atrium;
use crate::icons;
use crate::kit::{Button, digits, icon_button, ring};
use crate::theme::{Theme, sizes};

/// A bar of the wave, and what is left between two.
const BAR: f32 = 2.0;
/// The oldest bars fade once the wave is wider than its room.
const FADE_BARS: usize = 8;

pub(super) fn stop_key(id: &str) -> String {
    format!("dictate-stop-{id}")
}

fn hairline(color: Color) -> Shadow {
    Shadow { x: 0.0, y: 0.0, blur: 0.0, spread: 1.0, color, inset: true }
}

/// The wave, the newest bar at its end.
fn wave(one: &One, ink: Color) -> El {
    let samples = one.wave.clone();
    canvas_with_live(&one.drawn, move |[width, height], _, mut shape| {
        let samples = samples.borrow();
        let room = ((width + BAR) / (2.0 * BAR)).floor() as usize;
        let shown = &samples[samples.len().saturating_sub(room)..];
        for (at, &sample) in shown.iter().enumerate() {
            let bar = (sample as f32 * height).round().max(BAR);
            let seen = if samples.len() > room { ((at + 1) as f32 / FADE_BARS as f32).min(1.0) } else { 1.0 };
            shape = shape.rounded_rect([at as f32 * 2.0 * BAR, (height - bar) / 2.0, BAR, bar], BAR / 2.0, ink.alpha(ink.a * seen));
        }
        shape
    })
    .w_full()
    .h_full()
    .inert()
    .a11y_hidden()
}

/// The microphone. While it is held it stays under the capsule, out of sight: it is what hears it let go.
fn microphone(id: &str, under: bool, theme: &Theme) -> El {
    let (c, words) = (&theme.colors, &t().composer.composer);
    let (down, press) = (id.to_owned(), id.to_owned());
    let icon = icons::sized(icons::mic(), sizes::ICON_MD).color(c.text_muted).group_color(c.text);
    let face = row().size(sizes::HEIGHT, sizes::HEIGHT).items_center().justify_center().radius(sizes::RADIUS_MD).hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer);
    let face = ring(face.child(icon), theme).key(format!("dictate-{id}")).on_pressing_change(move |app: &mut Atrium, on, tx: &mut Tx| pressing(app, &down, on, tx));
    // the keys come with the shortcut (part "Main: dictation in every field")
    let face = if under { face.absolute(0.0, 0.0).opacity(0.0).a11y_hidden() } else { face.help((words.dictate_hint)("").replace("  ", " ")) };
    headless::Button::new(face).label(words.dictate).on_press(move |app: &mut Atrium, tx: &mut Tx| pressed(app, &press, tx)).build()
}

fn capsule(id: &str, one: &One, theme: &Theme) -> El {
    let (c, words) = (&theme.colors, &t().composer.composer);
    let transcribing = matches!(one.step, Step::Transcribing { .. });
    let recording = matches!(one.step, Step::Recording(_));
    let small = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR);
    let elapsed = elapsed_label(if recording { one.seconds as f64 * 1000.0 } else { 0.0 });
    let name = if transcribing { words.transcribing.to_owned() } else { (words.dictating)(&elapsed) };
    let square = || row().size(sizes::HEIGHT_SMALL, sizes::HEIGHT_SMALL).items_center().justify_center().radius(sizes::RADIUS_SM);

    let first = if one.held {
        square().fill(c.error.alpha(0.14)).child(icons::sized(icons::mic(), sizes::ICON_SM).color(c.error)).a11y_hidden()
    } else {
        let (says, id) = (if transcribing { words.cancel_transcription } else { words.dictate_cancel }, id.to_owned());
        let icon = icons::sized(icons::close(), sizes::ICON_SM).color(c.text_muted).group_color(c.text);
        let face = square().hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer).help(says).child(icon);
        headless::Button::new(ring(face, theme).key(format!("dictate-cancel-{id}"))).label(says).on_press(move |app: &mut Atrium| cancel(app, &id)).build()
    };
    let state = if transcribing {
        vec![text(words.transcribing).font(small).color(c.text_secondary).nowrap().role("status")]
    } else {
        let dot = el().key("dot").size(6.0, 6.0).ml(-2.0).radius(3.0).fill(c.error);
        // it beats once the microphone is open
        let dot = if recording { dot.looping(LoopSpec::opacity(1.4, 0.0, 0.45, 1.0)) } else { dot.opacity(0.5) };
        vec![dot.a11y_hidden(), digits(text(elapsed).font(small)).color(c.text_secondary).min_w(28.0).a11y_hidden()]
    };
    let track = el().key("wave").grow(1.0).min_w(40.0).h(16.0).child(wave(one, if transcribing { c.text_faint } else { c.text_secondary }));
    let track = if transcribing { track.looping(LoopSpec::opacity(1.2, 0.0, 0.45, 1.0)) } else { track };
    let last = if transcribing {
        None
    } else if one.held {
        Some(text(words.dictate_release).font(small).color(c.text_muted).truncate().shrink().pr(8.0))
    } else {
        let id = id.to_owned();
        let light = Shadow { y: 1.0, spread: 0.0, ..hairline(c.tint_4) };
        let face = square().fill(c.accent).box_shadow(light).child(icons::sized(icons::check(), sizes::ICON_SM).color(c.accent_text)).help(words.dictate_stop);
        let face = if recording { face.hover_fill(c.accent.mix(c.accent_text, 0.06)).cursor(Cursor::Pointer) } else { face.opacity(0.4) };
        let button = headless::Button::new(ring(face, theme).key(stop_key(&id))).label(words.dictate_stop).disabled(!recording);
        Some(button.on_press(move |app: &mut Atrium, tx: &mut Tx| stop(app, &id, tx)).build())
    };
    let edge = if one.held { c.error.alpha(0.4) } else { c.tint_2 };
    let body = row().key("capsule").grow(1.0).min_w(0.0).h(sizes::CONTROL).pl(4.0).pr(if transcribing { 12.0 } else { 4.0 }).gap(8.0).items_center();
    body.radius(sizes::RADIUS_MD).fill(c.tint_1).box_shadow(hairline(edge)).role("group").label(name).child(first).children(state).child(track).children(last)
}

pub(super) fn control(app: &Atrium, id: &str, _: &mut Cx<Atrium>) -> El {
    // a system Rune cannot record on has no button, as a browser without a microphone
    if !Recorder::supported() {
        return el();
    }
    let theme = &app.look.theme;
    let gone = id.to_owned();
    let frame = row().key(format!("dictation-{id}")).items_center().min_w(0.0).on_unmount(move |app: &mut Atrium, _: &mut Tx| cancel(app, &gone));
    let Some(one) = app.dictation.boxes.get(id).filter(|one| !one.idle()) else {
        return frame.child(microphone(id, false, theme));
    };
    let escaped = id.to_owned();
    let frame = frame.grow(1.0).on_escape(move |app: &mut Atrium, _: &mut Tx| cancel(app, &escaped));
    let frame = if one.down { frame.child(microphone(id, true, theme)) } else { frame };
    frame.child(capsule(id, one, theme))
}

pub(super) fn note(app: &Atrium, id: &str) -> El {
    let Dictation { boxes, .. } = &app.dictation;
    let Some((one, note)) = boxes.get(id).and_then(|one| Some((one, one.note.as_ref()?))) else { return el() };
    let (theme, words) = (&app.look.theme, &t().composer.composer);
    let c = &theme.colors;
    let command = if let Note::Missing(missing) = note { install_command(missing) } else { String::new() };
    let (icon, ink, title, detail) = match note {
        Note::Denied => (icons::mic_off(), c.permission, words.dictation_denied.to_owned(), words.dictation_denied_help),
        Note::Failed(_) => (icons::failed(), c.error, words.dictation_failed.to_owned(), ""),
        Note::Empty => (icons::mic(), c.permission, words.dictation_empty.to_owned(), words.dictation_empty_help),
        Note::Missing(_) => (icons::alert(), c.error, words.dictation_failed.to_owned(), ""),
    };
    let more = if command.is_empty() {
        text(detail).font(sizes::BODY).color(c.text_muted)
    } else {
        text(command.clone()).font(TextStyle::new(sizes::TEXT_2XS, sizes::REGULAR).mono()).color(c.text_secondary)
    };
    let title = text(title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).nowrap();
    let said = row().key("said").grow(1.0).min_w(0.0).gap(6.0).items_baseline().child(title);
    let detail = format!("{detail} {command}");
    let said = if detail.trim().is_empty() { said } else { said.child(more.truncate().shrink().min_w(0.0)).help(detail.trim().to_owned()) };
    let act = match note {
        Note::Failed(_) => {
            let id = id.to_owned();
            let button = Button::new(format!("dictate-retry-{id}"), words.dictation_retry).icon(icons::reset()).help(words.dictation_kept);
            Some(button.on_press(move |app: &mut Atrium, tx: &mut Tx| retry(app, &id, tx)))
        }
        Note::Missing(_) => {
            let id = id.to_owned();
            let copy = &t().session.message;
            let (name, icon) = if one.copied { (copy.copied, icons::check()) } else { (copy.copy, icons::copy()) };
            Some(Button::new(format!("dictate-copy-{id}"), name).icon(icon).on_press(move |_: &mut Atrium, tx: &mut Tx| {
                let id = id.clone();
                tx.copy_then(command.clone(), move |app: &mut Atrium, copied, tx| {
                    if copied.is_ok()
                        && let Some(one) = app.dictation.boxes.get_mut(&id)
                    {
                        one.copied = true;
                        tx.announce(t().session.message.copied, LiveRegion::Polite);
                    }
                });
            }))
        }
        Note::Denied | Note::Empty => None,
    };
    let hidden = id.to_owned();
    let hide = icon_button(format!("dictate-hide-{id}"), words.dictation_hide, icons::close()).on_press(move |app: &mut Atrium| {
        if let Some(one) = app.dictation.boxes.get_mut(&hidden) {
            one.say(None, 0.0);
        }
    });
    let line = row().key(format!("dictation-note-{id}")).w_full().min_h(34.0).pl(12.0).pr(4.0).py(4.0).gap(8.0).items_center().role("alert");
    let line = line.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2).child(icons::sized(icon, sizes::ICON_MD).color(ink)).child(said);
    line.children(act.map(|button| button.small().build(theme))).child(hide.build(theme))
}
