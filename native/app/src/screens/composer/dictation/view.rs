//! What dictation shows: the microphone, the capsule that takes its place, and the note above the field.

use rune::{Color, Cursor, El, LoopSpec, Recorder, Shadow, TextStyle, Tx, canvas_with_live, col, el, row, text};
use rune_kit::headless;
use snowkite_core::help::platform::shortcut;
use snowkite_core::rules::dictation::{DictationModel, DictationProblem};
use snowkite_core::rules::js;
use snowkite_core::rules::shortcuts::ShortcutAction;
use snowkite_core::state::thread::dictation::elapsed_label;
use snowkite_core::words::t;

use super::send::Ask;
use super::{Ending, Field, Note, One, Step, back, install, laid, left, pressed, pressing, recover, retry, start, stop};
use crate::Snowkite;
use crate::icons;
use crate::keys::keys_of;
use crate::kit::{Button, Tone, digits, icon_button, ring};
use crate::theme::{Theme, sizes};

/// A bar of the wave, and what is left between two.
const BAR: f32 = 2.0;
/// The oldest bars fade once the wave is wider than its room.
const FADE_BARS: usize = 8;

/// The key of what holds the button of a field, or its capsule.
pub(super) fn frame_key(id: &str) -> String {
    format!("dictation-{id}")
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
fn microphone(app: &Snowkite, field: &Field, under: bool) -> El {
    let theme = &app.look.theme;
    let (c, words) = (&theme.colors, &t().composer.composer);
    let (down, press) = (field.clone(), field.clone());
    let icon = icons::sized(icons::mic(), sizes::ICON_MD).color(c.text_muted).group_color(c.text);
    let face = row().size(sizes::HEIGHT, sizes::HEIGHT).items_center().justify_center().radius(sizes::RADIUS_MD).hover_group().hover_fill(c.tint_2).cursor(Cursor::Pointer);
    // the field keeps the keyboard, and its caret
    let face = ring(face.child(icon), theme).key(format!("dictate-{}", field.id)).preserve_focus_on_press(true);
    let face = face.on_pressing_change(move |app: &mut Snowkite, on, tx: &mut Tx| pressing(app, &down, on, tx));
    let face = if under { face.absolute(0.0, 0.0).opacity(0.0).a11y_hidden() } else { face.help((words.dictate_hint)(&keys_of(app, ShortcutAction::Dictate)).replace("  ", " ")) };
    headless::Button::new(face).label(words.dictate).on_press(move |app: &mut Snowkite, tx: &mut Tx| pressed(app, &press, tx)).build()
}

/// A button of the capsule, which leaves the keyboard to the field.
fn ends(id: &str, key: &str, face: El, (says, keys): (&'static str, &str), on: bool, ending: Ending, theme: &Theme) -> El {
    let of = id.to_owned();
    let face = if on { face.cursor(Cursor::Pointer) } else { face.opacity(0.4) };
    let face = ring(face.help(format!("{says} {keys}")).hover_group(), theme).key(format!("dictate-{key}-{id}")).preserve_focus_on_press(true);
    headless::Button::new(face).label(says).disabled(!on).on_press(move |app: &mut Snowkite, tx: &mut Tx| stop(app, &of, ending, tx)).build()
}

fn capsule(id: &str, one: &One, theme: &Theme) -> El {
    let (c, words) = (&theme.colors, &t().composer.composer);
    let transcribing = one.transcribing();
    let recording = matches!(one.step, Step::Recording(_));
    let small = TextStyle::new(sizes::TEXT_XS, sizes::REGULAR);
    let elapsed = elapsed_label(if recording { one.seconds as f64 * 1000.0 } else { 0.0 });
    let name = if transcribing { words.transcribing.to_owned() } else { (words.dictating)(&elapsed) };
    let square = || row().size(sizes::HEIGHT_SMALL, sizes::HEIGHT_SMALL).items_center().justify_center().radius(sizes::RADIUS_SM);
    let quiet = |icon: El, on: bool| {
        let face = square().child(icons::sized(icon, sizes::ICON_SM).color(c.text_muted).group_color(if on { c.text } else { c.text_muted }));
        if on { face.hover_fill(c.tint_2) } else { face }
    };

    let first = if one.held {
        square().fill(c.error.alpha(0.14)).child(icons::sized(icons::mic(), sizes::ICON_SM).color(c.error)).a11y_hidden()
    } else {
        let says = if transcribing { words.cancel_transcription } else { words.dictate_cancel };
        ends(id, "cancel", quiet(icons::close(), true), (says, "esc"), true, Ending::Cancel, theme)
    };
    let state = if transcribing {
        let says = if one.sending { words.transcribing_to_send } else { words.transcribing };
        vec![text(says).font(small).color(c.text_secondary).nowrap().role("status")]
    } else {
        let dot = el().key("dot").size(6.0, 6.0).ml(-2.0).radius(3.0).fill(c.error);
        // it beats once the microphone is open
        let dot = if recording { dot.looping(LoopSpec::opacity(1.4, 0.0, 0.45, 1.0)) } else { dot.opacity(0.5) };
        vec![dot.a11y_hidden(), digits(text(elapsed).font(small)).color(c.text_secondary).min_w(28.0).a11y_hidden()]
    };
    let track = el().key("wave").grow(1.0).min_w(40.0).h(16.0).child(wave(one, if transcribing { c.text_faint } else { c.text_secondary }));
    let track = if transcribing { track.looping(LoopSpec::opacity(1.2, 0.0, 0.45, 1.0)) } else { track };
    let last = if transcribing {
        vec![]
    } else if one.held {
        vec![text(words.dictate_release).font(small).color(c.text_muted).truncate().shrink().pr(8.0)]
    } else {
        let light = Shadow { y: 1.0, spread: 0.0, ..hairline(c.tint_4) };
        let check = square().fill(c.accent).box_shadow(light).child(icons::sized(icons::check(), sizes::ICON_SM).color(c.accent_text));
        let check = if recording { check.hover_fill(c.accent.mix(c.accent_text, 0.06)) } else { check };
        vec![
            ends(id, "send", quiet(icons::send_up(), recording), (words.dictate_send, &shortcut(cfg!(target_os = "macos"), "↵")), recording, Ending::Send, theme),
            ends(id, "stop", check, (words.dictate_stop, "↵"), recording, Ending::Write, theme),
        ]
    };
    let edge = if one.held { c.error.alpha(0.4) } else { c.tint_2 };
    let body = row().key("capsule").grow(1.0).min_w(0.0).h(sizes::CONTROL).pl(4.0).pr(if transcribing { 12.0 } else { 4.0 }).gap(8.0).items_center();
    body.radius(sizes::RADIUS_MD).fill(c.tint_1).box_shadow(hairline(edge)).role("group").label(name).child(first).children(state).child(track).children(last)
}

pub(super) fn control(app: &Snowkite, field: &Field) -> El {
    // a system Rune cannot record on has no button, as a browser without a microphone
    if !Recorder::supported() {
        return el();
    }
    let (theme, id) = (&app.look.theme, &field.id);
    let frame = row().key(frame_key(id)).items_center().min_w(0.0);
    let Some(one) = app.dictation.boxes.get(id).filter(|one| !one.idle()) else {
        return frame.child(microphone(app, field, false));
    };
    let frame = if one.down { frame.child(microphone(app, field, true)) } else { frame };
    frame.grow(1.0).child(capsule(id, one, theme))
}

/// A line above the field: its picture, what it says, and what can be done about it.
struct Line {
    icon: El,
    ink: Color,
    title: &'static str,
    detail: String,
    role: &'static str,
    act: Option<Button>,
    /// how far the install is, out of 1, and the name of its bar
    share: Option<(f64, String)>,
}

fn megabytes(bytes: u64) -> f64 {
    js::round(bytes as f64 / 1_000_000.0)
}

/// What the model needs.
fn model(id: &str, one: &One, model: &DictationModel, theme: &Theme) -> Line {
    let (c, words) = (&theme.colors, &t().composer.composer);
    match model {
        DictationModel::Ready => {
            let field = one.field.clone();
            let act = Button::new(format!("dictate-now-{id}"), words.dictate).icon(icons::mic()).on_press(move |app: &mut Snowkite, tx: &mut Tx| {
                if let Some(field) = &field {
                    start(app, field, tx);
                }
            });
            Line { icon: icons::check(), ink: c.reply, title: words.model_ready, detail: String::new(), role: "status", act: Some(act), share: None }
        }
        DictationModel::Installing { total, can_install, received } => {
            let act = Button::new(format!("dictate-install-stop-{id}"), words.model_cancel).on_press(|app: &mut Snowkite, tx: &mut Tx| install(app, Ask::Cancel, tx));
            let share = if *total == 0 { 0.0 } else { *received as f64 / *total as f64 };
            Line {
                icon: icons::download(),
                ink: c.text_muted,
                title: words.model_installing,
                detail: (words.model_progress)(megabytes(*received), megabytes(*total)),
                role: "group",
                act: can_install.then_some(act),
                share: Some((share, format!("{}, {} %", words.model_installing, (share * 100.0).floor()))),
            }
        }
        DictationModel::Missing { total, can_install, problem } => {
            let detail = match problem {
                Some(DictationProblem::Network) => words.model_network.to_owned(),
                Some(DictationProblem::Disk) => (words.model_disk)(megabytes(*total)),
                Some(DictationProblem::Damaged) => words.model_damaged.to_owned(),
                Some(DictationProblem::Node) => words.model_node_help.to_owned(),
                None if *can_install => (words.model_help)(megabytes(*total)),
                None => words.model_elsewhere.to_owned(),
            };
            let failed = problem.is_some();
            let act = Button::new(format!("dictate-install-{id}"), if failed { words.dictation_retry } else { words.model_install });
            let act = if failed { act.icon(icons::reset()) } else { act.icon(icons::download()).tone(Tone::Primary) };
            Line {
                icon: if failed { icons::alert() } else { icons::mic() },
                ink: if failed { c.error } else { c.text_muted },
                title: match problem {
                    Some(DictationProblem::Node) => words.model_node,
                    Some(_) => words.model_failed,
                    None => words.model_missing,
                },
                detail,
                role: if failed { "alert" } else { "status" },
                act: can_install.then(|| act.on_press(|app: &mut Snowkite, tx: &mut Tx| install(app, Ask::Install, tx))),
                share: None,
            }
        }
    }
}

fn line(app: &Snowkite, id: &str, one: &One, note: Note) -> Option<Line> {
    let (c, words) = (&app.look.theme.colors, &t().composer.composer);
    let of = id.to_owned();
    let (icon, ink, title, detail, act) = match note {
        Note::Model => return Some(model(id, one, app.dictation.model.known.as_ref()?, &app.look.theme)),
        Note::Denied => (icons::mic_off(), c.permission, words.dictation_denied, words.dictation_denied_help, None),
        Note::Absent => (icons::mic_off(), c.permission, words.dictation_absent, words.dictation_absent_help, None),
        Note::Empty => (icons::mic(), c.permission, words.dictation_empty, words.dictation_empty_help, None),
        Note::Failed => {
            let again = Button::new(format!("dictate-retry-{id}"), words.dictation_retry).icon(icons::reset()).help(words.dictation_kept);
            (icons::failed(), c.error, words.dictation_failed, "", Some(again.on_press(move |app: &mut Snowkite, tx: &mut Tx| retry(app, &of, tx))))
        }
        Note::Cancelled => {
            let back = Button::new(format!("dictate-recover-{id}"), words.dictation_recover).icon(icons::reset());
            (icons::mic_off(), c.text_muted, words.dictation_cancelled, "", Some(back.on_press(move |app: &mut Snowkite, tx: &mut Tx| recover(app, &of, tx))))
        }
    };
    Some(Line { icon, ink, title, detail: detail.to_owned(), role: "alert", act, share: None })
}

/// The place of what is said of a field, `under` it or above. It is there as long as its field, also once a folded box has put its tools
/// away: it tells when the field leaves the screen, and when it is back.
pub(super) fn note(app: &Snowkite, field: &Field, under: bool) -> El {
    let (id, gone, shown) = (&field.id, field.id.clone(), field.clone());
    let place = col().key(format!("dictation-of-{id}")).w_full();
    let place = place.on_unmount(move |app: &mut Snowkite, tx: &mut Tx| left(app, &gone, tx)).on_mount(move |app: &mut Snowkite, tx: &mut Tx| back(app, &shown, tx));
    let of = id.clone();
    let place = place.on_layout_tx(move |app: &mut Snowkite, [_, _, width, _]: [f32; 4], tx: &mut Tx| laid(app, &of, width > 0.0, tx));
    place.children(said(app, id, under))
}

fn said(app: &Snowkite, id: &str, under: bool) -> Option<El> {
    let one = app.dictation.boxes.get(id)?;
    let Line { icon, ink, title, detail, role, act, share } = line(app, id, one, one.note?)?;
    let (theme, c) = (&app.look.theme, &app.look.theme.colors);
    let title = text(title).font(TextStyle::new(sizes::TEXT_SM, sizes::MEDIUM)).color(c.text).wrap().min_w(0.0);
    let said = row().key("said").grow(1.0).flex_basis(0.0).min_w(0.0).flex_wrap().gap(6.0).py(6.0).items_baseline().child(title);
    let said = if detail.is_empty() { said } else { said.child(digits(text(detail).font(sizes::BODY)).color(c.text_muted).wrap().min_w(0.0)) };
    let hidden = id.to_owned();
    let hide = icon_button(format!("dictate-hide-{id}"), t().composer.composer.dictation_hide, icons::close()).on_press(move |app: &mut Snowkite| {
        if let Some(one) = app.dictation.boxes.get_mut(&hidden) {
            one.hide();
        }
    });
    let line = row().key(format!("dictation-note-{id}")).w_full().min_h(34.0).pl(12.0).pr(4.0).gap(8.0).items_center().role(role);
    let line = if under { line.mt(4.0).radius(sizes::RADIUS_SM).fill(c.tint_1) } else { line.border_sides([0.0, 0.0, 1.0, 0.0], c.tint_2) };
    let line = line.child(icons::sized(icon, sizes::ICON_MD).color(ink)).child(said);
    let line = line.children(act.map(|button| button.small().build(theme))).child(hide.build(theme));
    let bar = share.map(|(share, name)| {
        let done = el().h_full().w_frac(share.clamp(0.0, 1.0) as f32).radius(1.0).fill(c.accent);
        let bar = el().key("progress").pin(Some(0.0), None, Some(0.0), Some(0.0)).h(2.0).child(done).inert();
        bar.role("progressbar").label(name).range_value((share * 100.0).floor(), 0.0, 100.0)
    });
    Some(line.children(bar))
}
