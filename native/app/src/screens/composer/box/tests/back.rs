//! What did not reach a machine, a draft filled from elsewhere, and files on their way while another session shows.

use super::*;

const THERE: &str = "ab12cd34_s";

fn studio(desk: &mut Desk) {
    desk.hears(&json!({ "t": "machines", "machines": [{ "id": "ab12cd34", "name": "Studio", "state": "online" }] }));
    desk.hears(&json!({ "t": "machine", "id": "ab12cd34", "sessions": [session(THERE, &json!({ "machine": "ab12cd34" }))], "hello": {} }));
}

fn lost(texts: &[&str]) -> Value {
    let back: Vec<Value> = texts.iter().map(|text| json!({ "sessionId": THERE, "text": text })).collect();
    json!({ "t": "toast", "kind": "error", "text": "Studio is gone", "machine": "ab12cd34", "back": back })
}

#[test]
fn what_did_not_reach_a_machine_comes_back_once_above_what_was_typed_since() {
    let mut desk = Desk::two();
    studio(&mut desk);
    desk.at(THERE);
    for words in ["first", "second"] {
        desk.types(words);
        desk.key(Key::Enter);
    }
    desk.types("since");
    desk.hears(&lost(&["first", "second"]));
    assert_eq!(desk.text(THERE), "first\nsecond\nsince");
    desk.window.rt.state.message_box.age(Duration::from_secs(61));
    desk.gone();
    assert_eq!(desk.text(THERE), "first\nsecond\nsince", "never twice");
}

#[test]
fn what_this_window_did_not_send_comes_back_too_even_to_a_session_not_shown() {
    let mut desk = Desk::two();
    studio(&mut desk);
    desk.hears(&lost(&["from before"]));
    desk.at(THERE);
    assert_eq!(desk.text(THERE), "from before");
    desk.hears(&lost(&["and this"]));
    assert_eq!(desk.text(THERE), "and this\nfrom before");
}

#[test]
fn what_comes_back_with_the_words_of_another_window_is_not_doubled() {
    let mut desk = Desk::two();
    studio(&mut desk);
    desk.at(THERE);
    desk.types("mine");
    desk.key(Key::Enter);
    let mut news = lost(&["not mine", "mine"]);
    // said without an error: only what is given back tells
    news["kind"] = json!("info");
    desk.hears(&news);
    desk.gone();
    assert_eq!(desk.text(THERE), "mine\nnot mine");
}

#[test]
fn a_draft_filled_from_elsewhere_goes_after_what_is_typed_and_takes_the_keyboard() {
    let mut desk = Desk::two();
    let fill = |desk: &mut Desk, id: &'static str, words: &'static str| {
        desk.window.rt.update(move |app, tx| crate::screens::composer::r#box::fill(app, id, words, tx));
        desk.window.frame();
    };
    fill(&mut desk, "a", "look at this");
    assert_eq!(desk.text("a"), "look at this");
    desk.types(" now  ");
    fill(&mut desk, "a", "and that");
    assert_eq!(desk.text("a"), "look at this now\n\nand that");
    fill(&mut desk, "a", "");
    assert_eq!(desk.text("a"), "look at this now\n\nand that");
    desk.types("!");
    assert_eq!(desk.text("a"), "look at this now\n\nand that!");
}

/// those on their way are counted for a field that comes back, another one or the same
/// one that arrives while its field is hidden is there when the field shows again, in its order
/// a list with nothing late is the same one, and an emptied field keeps nothing
#[test]
fn a_file_of_50_mb_on_its_way_goes_with_the_message_of_its_own_session() {
    let folder = std::env::temp_dir().join(format!("snowkite-box-{}-away", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("film.bin");
    std::fs::File::create(&file).unwrap().set_len(50 << 20).unwrap();
    let (link, uploads, answers) = takes_uploads("200 OK");
    let mut desk = Desk::two();
    desk.window.rt.state.link = Some(link);
    desk.types("for a");
    desk.window.rt.paste_content(ClipboardContent::new("film.bin").with_files([file]));
    desk.window.frame();
    assert_eq!(uploads.recv().unwrap().1, 50 << 20);
    // a picture, added after it and ready before it
    desk.window.rt.paste_content(ClipboardContent::default().with_image(ClipboardImage::from_rgba(2, 2, &[255; 16]).unwrap()));
    desk.window.frame();
    desk.at("b");
    desk.types("for b");
    desk.key(Key::Enter);
    assert_eq!(desk.sent(), message("b", "for b"));
    let boxes = |desk: &Desk| {
        let draft = &desk.window.rt.state.message_box;
        (draft.files("a").len(), draft.preparing("a"), draft.files("b").len(), draft.preparing("b"))
    };
    desk.until("the picture", |desk| boxes(desk).0 == 1);
    assert_eq!(boxes(&desk), (1, true, 0, false), "the film is still awaited");
    answers.store(true, Ordering::SeqCst);
    desk.until("the film", |desk| boxes(desk) == (2, false, 0, false));
    assert!(desk.window.rt.state.message_box.files("a").is_sorted(), "in the order they were added");
    desk.at("a");
    desk.key(Key::Enter);
    let sent = desk.sent();
    assert_eq!((sent.len(), &sent[0]["sessionId"], &sent[0]["text"], &sent[0]["files"]), (1, &json!("a"), &json!("for a"), &json!(["up-1"])));
    assert_eq!(sent[0]["images"].as_array().map(Vec::len), Some(1));
    assert_eq!(boxes(&desk), (0, false, 0, false), "nothing is kept");
    std::fs::remove_dir_all(folder).unwrap();
}
