use std::sync::Arc;

use atrium_core::net::files::attachment;
use atrium_core::words::t;
use rune::{Key, KeyEvent, Mods, Runtime, WheelEvent, el};

use super::{FITTED, Kind, Original, Source, View, Viewed, open, video_type};
use crate::Atrium;
use crate::screens::shared::media::testing::{Server, click, draw, until, window};

/// 200 by 100 pixels.
pub const PNG: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\xc8\x00\x00\x00\x64\x08\x02\x00\x00\x00\x4c\xe4\xe8\x5c\x00\x00\x00\xcc\x49\x44\x41\x54\x78\xda\xed\xd2\x31\x0d\x00\x00\x08\x04\xb1\x97\x84\x54\xa4\x21\x09\x13\x0c\x0c\x4d\xaa\xe0\x72\xa9\x1e\x38\x17\x09\x30\x16\xc6\xc2\x58\x60\x2c\x8c\x85\xb1\xc0\x58\x18\x0b\x63\x81\xb1\x30\x16\xc6\x02\x63\x61\x2c\x8c\x05\xc6\xc2\x58\x18\x0b\x8c\x85\xb1\x30\x16\x18\x0b\x63\x61\x2c\x30\x16\xc6\xc2\x58\x60\x2c\x8c\x85\xb1\xc0\x58\x18\x0b\x63\x81\xb1\x30\x16\xc6\x02\x63\x61\x2c\x8c\x05\xc6\xc2\x58\x18\x0b\x8c\x85\xb1\x30\x16\x18\x0b\x63\x61\x2c\x30\x16\xc6\xc2\x58\x60\x2c\x8c\x85\xb1\xc0\x58\x18\x0b\x63\x81\xb1\x30\x16\xc6\x02\x63\x61\x2c\x8c\x05\xc6\xc2\x58\x18\x0b\x8c\x85\xb1\x30\x16\x18\x0b\x63\x61\x2c\x30\x16\xc6\xc2\x58\x60\x2c\x8c\x85\xb1\xc0\x58\x18\x0b\x63\x81\xb1\x30\x16\xc6\x02\x63\x61\x2c\x8c\x85\xb1\x54\xc0\x58\x18\x0b\x63\x81\xb1\x30\x16\xc6\x02\x63\x61\x2c\x8c\x05\xc6\xe2\xb7\x05\xbf\x78\x19\x27\xf0\xc7\xda\x8d\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

fn viewed(name: &str, kind: Kind) -> Viewed {
    Viewed { source: Source::Server(attachment("s", name)), name: name.into(), kind, caption: "The caption".into(), original: Original::Itself, back: "opener".into() }
}

fn show(server: Option<&Server>, what: Viewed) -> Runtime<Atrium> {
    let mut rt = window(server.map(Server::link), |_, _| el().key("opener").role("button").label("opener").focusable(true).size(10.0, 10.0));
    rt.update(|app, tx| open(app, what, tx));
    draw(&mut rt);
    rt
}

fn tree(rt: &Runtime<Atrium>) -> String {
    rt.accessibility_json().to_string()
}

fn is_open(rt: &Runtime<Atrium>) -> bool {
    rt.state.media.viewer.is_some()
}

#[test]
fn a_picture_zooms_where_the_pointer_is() {
    let near = View { scale: 2.0, x: -30.0, y: -10.0 };
    let next = near.zoomed([50.0, 20.0], 4.0);
    // the point under the pointer: 25 by 10 from the corner of the fitted picture
    assert_eq!((next.x + 25.0 * next.scale, next.y + 10.0 * next.scale), (near.x + 50.0, near.y + 20.0));
    assert_eq!(near.zoomed([50.0, 20.0], 100.0).scale, 8.0);
    assert_eq!(near.zoomed([50.0, 20.0], 0.5), FITTED);
    assert_eq!(near.zoomed([50.0, 20.0], f32::NAN).scale, 2.0);
}

#[test]
fn a_picture_opens_zooms_moves_and_closes_by_itself_escape_and_beside() {
    let server = Server::start(&[("/attachments/p.png", PNG)]);
    let mut rt = show(Some(&server), viewed("p.png", Kind::Picture));
    assert!(tree(&rt).contains("\"dialog\"") && tree(&rt).contains("The caption"));
    until(&mut rt, "the picture", |app| app.media.viewer.as_ref().is_some_and(|viewer| viewer.image.as_ref().is_some_and(|picture| picture.image.is_ready())));
    let view = |rt: &Runtime<Atrium>| rt.state.media.viewer.as_ref().unwrap().view;
    click(&mut rt, "viewer-picture");
    assert_eq!(view(&rt).scale, 2.5);
    let (x, y) = rt.find("viewer-picture").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(x + 30.0, y + 12.0);
    draw(&mut rt);
    let before = view(&rt);
    rt.pointer_up(x + 30.0, y + 12.0);
    draw(&mut rt);
    assert_eq!(view(&rt), before, "a drag is no click");
    click(&mut rt, "viewer-picture");
    assert_eq!(view(&rt), FITTED);
    let (x, y) = rt.find("viewer-picture").unwrap();
    rt.wheel_event(WheelEvent::new(0.0, 200.0).at(x, y));
    draw(&mut rt);
    assert!(view(&rt).scale > 1.2, "{:?}", view(&rt));

    rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
    draw(&mut rt);
    assert!(!is_open(&rt));
    rt.update(|app, tx| open(app, viewed("p.png", Kind::Picture), tx));
    draw(&mut rt);
    rt.pointer_down(4.0, 780.0);
    rt.pointer_up(4.0, 780.0);
    draw(&mut rt);
    assert!(!is_open(&rt), "a click beside it closes it");
    rt.update(|app, tx| open(app, viewed("p.png", Kind::Picture), tx));
    draw(&mut rt);
    click(&mut rt, "viewer-close");
    assert!(!is_open(&rt));
}

#[test]
fn a_file_that_cannot_be_had_says_so() {
    let server = Server::start(&[("/attachments/bad.png", b"not a picture")]);
    for (name, kind) in
        [("bad.png", Kind::Picture), ("gone.png", Kind::Picture), ("gone.md", Kind::Markdown), ("gone.pdf", Kind::Pdf), ("gone.html", Kind::Page), ("gone.mp4", Kind::Video)]
    {
        let mut rt = show(Some(&server), viewed(name, kind));
        until(&mut rt, name, |app| app.media.viewer.as_ref().is_some_and(super::Viewer::failed));
        assert!(tree(&rt).contains(t().session.feed.viewer.unreadable), "{name}: {}", tree(&rt));
        assert!(rt.native_views().is_empty(), "{name}");
    }
    let rt = show(None, viewed("a.png", Kind::Picture));
    assert!(tree(&rt).contains(t().session.feed.viewer.unreadable), "no server");
}

#[test]
fn a_text_is_shown_as_it_is_and_markdown_is_drawn() {
    let server = Server::start(&[("/attachments/a.md", b"# Head\n\n<b>x</b> [bad](javascript:x)"), ("/attachments/a.txt", b"\xef\xbb\xbf# not a head \xff <b>")]);
    let text = |app: &Atrium| app.media.viewer.as_ref().is_some_and(|viewer| viewer.text.is_some());
    let mut rt = show(Some(&server), viewed("a.md", Kind::Markdown));
    until(&mut rt, "the Markdown", text);
    let seen = tree(&rt);
    assert!(seen.contains("\"heading\"") && seen.contains("<b>x</b>") && !seen.contains("\"link\""), "{seen}");
    let mut rt = show(Some(&server), viewed("a.txt", Kind::Text));
    until(&mut rt, "the text", text);
    assert!(tree(&rt).contains("# not a head \u{fffd} <b>"), "{}", tree(&rt));
}

/// The web view is only ever given an address of its own, which has the file and not the cookie.
#[test]
fn a_page_and_a_pdf_are_shown_from_an_address_that_is_not_atriums() {
    let server = Server::start(&[("/attachments/a.html", b"<p>page</p>"), ("/attachments/a.pdf", b"%PDF-1.4"), ("/attachments/a.webm", b"video")]);
    let atrium = server.address();
    for (name, kind, begins) in [("a.html", Kind::Page, "<p>page</p>"), ("a.pdf", Kind::Pdf, "%PDF-1.4"), ("a.webm", Kind::Video, "<!doctype html>")] {
        let mut rt = show(Some(&server), viewed(name, kind));
        until(&mut rt, name, |app| matches!(app.media.viewer.as_ref().map(|viewer| &viewer.fetch), Some(super::Fetch::Here(_))));
        assert_eq!(rt.native_views().len(), 1, "{name} has a place for its web view");
        let viewer = rt.state.media.viewer.as_mut().unwrap();
        let url = viewer.address(None).expect("an address");
        assert!(url.starts_with("http://127.0.0.1:") && !url.contains(&atrium), "{url}");
        let answer = ureq::get(&url).call().unwrap();
        assert!(answer.headers().get("set-cookie").is_none());
        let policy = answer.headers()["content-security-policy"].to_str().unwrap().to_owned();
        assert!(!policy.contains(&atrium) && !policy.contains("allow-same-origin"), "{policy}");
        assert!(answer.into_body().read_to_string().unwrap().starts_with(begins), "{name}");
        rt.key(KeyEvent { key: Key::Escape, mods: Mods::default() });
        draw(&mut rt);
        assert!(ureq::get(&url).call().is_err(), "{name} is still served once closed");
    }
}

#[test]
fn escape_in_a_page_closes_it_and_what_else_it_says_does_nothing() {
    let server = Server::start(&[]);
    let mut rt = show(Some(&server), viewed("a.html", Kind::Page));
    let say = |rt: &mut Runtime<Atrium>, words: &str| {
        let heard = super::Heard::Said(words.to_owned());
        rt.update(|app, tx| super::hear(app, heard, tx));
    };
    for words in ["", "{", "null", "{\"videoSize\":[1,1]}", "\"escape\"", "{\"openSpace\":\"ready\"}"] {
        say(&mut rt, words);
        assert!(is_open(&rt) && rt.state.media.viewer.as_ref().unwrap().page.video.is_none(), "{words}");
    }
    say(&mut rt, super::ESCAPE);
    assert!(!is_open(&rt));

    let mut rt = show(Some(&server), viewed("a.mp4", Kind::Video));
    for words in ["{\"videoSize\":[0,-1]}", "{\"videoSize\":[1e99,3]}", "{\"videoSize\":\"x\"}"] {
        say(&mut rt, words);
        assert_eq!(rt.state.media.viewer.as_ref().unwrap().page.video, None, "{words}");
    }
    say(&mut rt, "{\"videoSize\":[640,480]}");
    assert_eq!(rt.state.media.viewer.as_ref().unwrap().page.video, Some((640.0, 480.0)));
}

#[test]
fn a_link_of_the_viewer_opens_only_the_web() {
    for (href, opened) in [("https://claude.ai/x", 1), ("javascript:alert(1)", 0), ("file:///etc/passwd", 0)] {
        let what = Viewed { source: Source::Here(Arc::from(&b"words"[..])), original: Original::Link { href: href.into(), label: "Open it".into() }, ..viewed("a", Kind::Text) };
        let mut rt = show(None, what);
        click(&mut rt, "viewer-original");
        assert_eq!(rt.take_url_requests().len(), opened, "{href}");
    }
}

#[test]
fn a_video_has_the_type_of_its_name() {
    let here = Source::Here(Arc::from(&[][..]));
    assert_eq!(video_type(&Source::Server("/files/s/a.MOV?v=3".into()), "x.webm"), "video/quicktime");
    assert_eq!(video_type(&here, "x.webm"), "video/webm");
}

#[test]
fn a_page_that_dies_says_so_and_nothing_of_it_is_left() {
    let server = Server::start(&[("/attachments/a.html", b"<p>page</p>")]);
    let mut rt = show(Some(&server), viewed("a.html", Kind::Page));
    rt.update(|app, tx| super::hear(app, super::Heard::Stopped, tx));
    draw(&mut rt);
    assert!(tree(&rt).contains(t().session.feed.viewer.unreadable) && rt.native_views().is_empty(), "{}", tree(&rt));
}

#[test]
fn the_original_of_a_picture_is_opened_as_a_picture_whatever_its_name() {
    let server = Server::start(&[("/attachments/p.command", PNG)]);
    let mut rt = show(Some(&server), viewed("p.command", Kind::Picture));
    until(&mut rt, "the picture", |app| app.media.viewer.as_ref().is_some_and(|viewer| viewer.image.is_some()));
    click(&mut rt, "viewer-original");
    let asked = rt.take_path_requests();
    let [rune::PathRequest { path: file, action: rune::PathAction::Open }] = &asked[..] else { panic!("{asked:?}") };
    assert_eq!(file.file_name().unwrap(), "picture.png");
    assert_eq!(std::fs::read(file).unwrap(), PNG);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(file.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    }
    std::fs::remove_dir_all(file.parent().unwrap()).unwrap();
}

#[test]
fn the_original_of_a_text_is_kept_where_the_user_says() {
    let server = Server::start(&[("/attachments/a.txt", b"words")]);
    let mut rt = show(Some(&server), viewed("a.txt", Kind::Text));
    click(&mut rt, "viewer-original");
    assert!(rt.take_path_requests().is_empty());
    assert_eq!(rt.file_dialog().and_then(|(_, options)| options.file_name.clone()).as_deref(), Some("a.txt"));
}

#[test]
fn a_file_with_nothing_to_open_offers_nothing_and_a_page_has_a_name() {
    let here = |bytes: &[u8], kind| Viewed { source: Source::Here(bytes.into()), ..viewed("a", kind) };
    assert!(show(None, here(b"words", Kind::Text)).find("viewer-original").is_none());
    assert!(show(None, here(PNG, Kind::Picture)).find("viewer-original").is_some());
    assert_eq!(super::saved_name(&viewed("My page", Kind::Page), "/pages/abc/"), "page.html");
}
