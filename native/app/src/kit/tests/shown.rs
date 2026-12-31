use super::{Bench, Desk, page};
use crate::icons;
use crate::kit::Button;
use crate::kit::autosave::Status;
use crate::kit::shown::{THERE_AND_BACK, copy_button, count, meter, progress, save_note, scrolling_name, skeleton_rows};
use crate::theme::sizes;
use rune::{CopyError, Cx, El, Key, col, row};
use snowkite_core::words::t;

fn copying(desk: &Desk, _: &mut Cx<Desk>) -> El {
    page([copy_button("copy", "https://exemple.fr/crochet", &desk.copied, |desk: &mut Desk| &mut desk.copied).build(&desk.theme)])
}

/// It says so once the clipboard has it, for a moment, and never before.
#[test]
fn a_copy_button_says_so_once_it_is_copied() {
    let mut bench = Bench::of(Desk::default(), copying);
    let clipboard = rune::clipboard::memory();
    bench.rt.use_clipboard(&clipboard);
    bench.key(Key::Tab);
    bench.key(Key::Enter);
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("https://exemple.fr/crochet"));
    bench.heard("button", t().automata.triggers.copied);
    bench.wait(1.6);
    bench.draw();
    bench.heard("button", t().automata.triggers.copy);
}

#[test]
fn a_copy_that_fails_does_not_say_it_is_done() {
    let mut bench = Bench::of(Desk::default(), copying);
    bench.click("copy");
    bench.heard("button", t().automata.triggers.copy);
    let write = bench.rt.take_copy_request().expect("a copy");
    bench.rt.complete_copy(write.id().expect("an answer is waited for"), Err(CopyError::Superseded));
    bench.draw();
    bench.heard("button", t().automata.triggers.copy);
}

#[test]
fn the_save_note_is_an_icon_and_writes_only_what_is_wrong() {
    let note = |status: Status, ticked: bool| {
        let mut bench = Bench::of(Desk { status: Some(status), on: ticked, ..Desk::default() }, |desk, _| {
            page([save_note("note", desk.status.as_ref().expect("a status"), desk.on, &desk.theme)])
        });
        bench.draw();
        let written: Vec<String> = bench.rt.elements().into_iter().filter_map(|one| one.text).filter(|text| !text.is_empty()).collect();
        (bench.element("note").layer_opacity * bench.element("note").opacity, written, bench)
    };
    let (seen, written, bench) = note(Status::Pending, false);
    assert!(seen > 0.9 && written.is_empty(), "{written:?}");
    bench.heard("status", t().common.save.pending);
    let (seen, written, _) = note(Status::Saved, true);
    assert!(seen > 0.9 && written.is_empty());
    let (seen, _, _) = note(Status::Saved, false);
    assert!(seen < 0.1, "gone after a moment: {seen}");
    let (seen, written, _) = note(Status::Blocked("Donne un prénom".into()), false);
    assert!(seen > 0.9);
    assert_eq!(written, ["Donne un prénom"]);
}

/// A name too long for its row runs to its end and back while its row is pointed at, and rests otherwise.
#[test]
fn a_long_name_runs_to_its_end_when_its_row_is_pointed_at() {
    fn view(desk: &Desk, cx: &mut Cx<Desk>) -> El {
        let name = scrolling_name("name", "Refaire la page des réglages et tout ce qui va avec", sizes::BODY, desk.theme.colors.text, desk.on, cx);
        let short = scrolling_name("short", "Court", sizes::BODY, desk.theme.colors.text, desk.on, cx);
        page([col().w(140.0).children([name, short])])
    }
    let mut bench = Bench::of(Desk::default(), view);
    let [_, _, whole, _] = bench.element("name-words").rect;
    assert!(whole > 180.0, "too long: {whole}");
    assert_eq!(bench.element("name").rect[2], 140.0);
    let run = |bench: &Bench, key: &str| bench.element(key).loop_phase;
    bench.wait(0.5);
    let still = run(&bench, "name-words");
    bench.wait(0.5);
    assert_eq!(run(&bench, "name-words"), still, "it rests");
    bench.rt.update(|desk, _| desk.on = true);
    bench.wait(2.0);
    let halfway = run(&bench, "name-words").expect("it runs");
    assert!(halfway > 0.0 && halfway < 1.0, "{halfway}");
    assert_eq!(run(&bench, "short-words"), None, "one that fits does not move");
    bench.wait(12.0);
    assert_eq!(THERE_AND_BACK.first().map(|at| at[1]), THERE_AND_BACK.last().map(|at| at[1]), "it ends where it began");
    let end = run(&bench, "name-words");
    bench.wait(1.0);
    assert_eq!(run(&bench, "name-words"), end, "and once only");
    bench.rt.update(|desk, _| desk.on = false);
    bench.wait(0.5);
    bench.rt.update(|desk, _| desk.on = true);
    bench.wait(2.0);
    let again = run(&bench, "name-words").expect("it runs");
    assert!(again > 0.0 && again < 1.0, "again when its row is pointed at again: {again}");
    bench.heard("label", "Refaire la page des réglages et tout ce qui va avec");
}

#[test]
fn a_long_name_rests_when_motion_is_reduced() {
    let mut bench = Bench::of(Desk { on: true, ..Desk::default() }, |desk, cx| {
        cx.reduced_motion(true);
        page([col().w(140.0).child(scrolling_name("name", "Refaire la page des réglages et tout ce qui va avec", sizes::BODY, desk.theme.colors.text, desk.on, cx))])
    });
    bench.wait(1.0);
    assert_eq!(bench.element("name-words").loop_phase, None);
}

#[test]
fn a_meter_and_a_progress_say_how_far_they_are() {
    let bench = Bench::of(Desk::default(), |desk, _| {
        let t = &desk.theme;
        let parts =
            [meter("quota", "Cinq heures", 0.8, t), meter("over", "Semaine", 7.0, t), progress("load", "Mise à jour", Some(0.25), t), progress("wait", "Mise en route", None, t)];
        page([col().w(200.0).gap(8.0).children(parts), row().children([count("3", false, t), count("12", true, t)])])
    });
    let heard = |name| bench.heard("meter", name).to_string();
    assert!(heard("Cinq heures").contains("[80.0,0.0,100.0") && heard("Semaine").contains("[100.0,0.0,100.0"));
    assert_eq!(bench.element("quota-part").rect[2], 160.0);
    assert_eq!(bench.element("over-part").rect[2], 200.0, "never past its end");
    bench.heard("progress-indicator", "Mise à jour");
    bench.heard("progress-indicator", "Mise en route");
}

/// A window that is not the active one is often still in sight: what loads would look stuck.
#[test]
fn what_loads_keeps_moving_behind_another_window() {
    let mut bench = Bench::of(Desk::default(), |desk, _| {
        let busy = Button::new("busy", "Envoyer").busy(true).build(&desk.theme);
        page([skeleton_rows("wait", "Chargement", 1, None, &desk.theme), icons::starting().key("circle"), progress("start", "Mise en route", None, &desk.theme), busy])
    });
    bench.rt.window_focus(false);
    bench.wait(0.5);
    let moving = |bench: &Bench| bench.rt.elements().into_iter().filter_map(|one| one.loop_phase).collect::<Vec<_>>();
    let before = moving(&bench);
    bench.wait(0.2);
    let after = moving(&bench);
    assert_eq!(before.len(), after.len());
    assert!(before.len() >= 5 && before.iter().zip(&after).all(|(before, after)| before != after), "{before:?} {after:?}");
}

#[test]
fn a_skeleton_says_that_it_loads_and_nothing_else() {
    let bench = Bench::of(Desk::default(), |desk, _| page([skeleton_rows("wait", "Chargement des sessions", 3, Some(36.0), &desk.theme)]));
    let heard = bench.heard("status", "Chargement des sessions");
    assert!(heard["children"].as_array().is_none_or(Vec::is_empty), "{heard}");
}
