//! The live picture of what a session looks at (its browser, its simulator, or the Mac app it uses): the stream, its decoding,
//! where the pointer is on it, and what the user does over it. No user interface here.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_png::PngDecoder;

use crate::net::link::Link;
use crate::rules::simulator::{place_of_simulator, session_of_simulator, simulator_id};

/// Which picture of a session.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// its browser, or the one of its nth tester (lane n)
    Browser { session: String, lane: u32 },
    /// the app of the Mac its agent uses: looked at only
    Computer { session: String },
    /// the screen of a phone, by its device's id (`rules::simulator::simulator_id`)
    Simulator { id: String },
}

impl Source {
    /// Where the server streams it; None for what is no session id, which would be written into the request.
    pub fn path(&self) -> Option<String> {
        let session = match self {
            Self::Browser { session, .. } | Self::Computer { session } => session,
            Self::Simulator { id } => session_of_simulator(id),
        };
        if session.is_empty() || !session.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            return None;
        }
        Some(match self {
            Self::Browser { lane, .. } => format!("/browser/{session}/view?lane={lane}"),
            Self::Computer { .. } => format!("/computer/{session}/view"),
            Self::Simulator { id } => format!("/simulator/{}/view", simulator_id(session, place_of_simulator(id))),
        })
    }

    /// The message that carries what the user did over the picture of a browser.
    pub fn input(&self, input: Value) -> Option<Value> {
        match self {
            Self::Browser { session, lane } => Some(json!({ "t": "browserInput", "sessionId": session, "lane": lane, "input": input })),
            Self::Computer { .. } | Self::Simulator { .. } => None,
        }
    }
}

/// The pointer over the page, as fractions of it, from `at` counted from the corner of an area that shows the
/// picture whole and centred, with bands around it; None over a band or before the first picture.
pub fn fraction(area: (f64, f64), picture: (u32, u32), at: (f64, f64)) -> Option<(f64, f64)> {
    let (x, y) = unclamped(area, picture, at)?;
    ((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)).then_some((x, y))
}

fn unclamped(area: (f64, f64), picture: (u32, u32), at: (f64, f64)) -> Option<(f64, f64)> {
    let (width, height) = (f64::from(picture.0), f64::from(picture.1));
    let scale = (area.0 / width).min(area.1 / height);
    if !(scale > 0.0 && scale.is_finite()) {
        return None;
    }
    let along = |at: f64, area: f64, side: f64| (at - (area - side * scale) / 2.0) / (side * scale);
    Some((along(at.0, area.0, width), along(at.1, area.1, height)))
}

/// The most that is held while a picture has not ended: a screen's is under 2 MB.
const LARGEST_PART: usize = 64 << 20;
const BOUNDARY: &[u8] = b"\r\n--frame\r\n";
const HEAD_END: &[u8] = b"\r\n\r\n";

/// Cuts the pictures out of the server's multipart stream. A picture told with its length ends there: the next one may be
/// long to come. Without one it ends where the headers of the next one start, and the server writes both at once.
#[derive(Default)]
pub struct Parts {
    buffer: Vec<u8>,
    /// where the search for the end of the picture goes on
    searched: usize,
    in_picture: bool,
    /// of the picture, when its headers told it
    length: Option<usize>,
}

fn length_in(head: &[u8]) -> Option<usize> {
    let head = std::str::from_utf8(head).ok()?;
    let (_, length) = head.lines().filter_map(|line| line.split_once(':')).find(|(name, _)| name.eq_ignore_ascii_case("content-length"))?;
    length.trim().parse().ok()
}

impl Parts {
    /// The pictures that ended with these bytes.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
        self.buffer.extend_from_slice(bytes);
        let mut pictures = Vec::new();
        loop {
            if let Some(length) = self.length {
                if self.buffer.len() < length {
                    break;
                }
                pictures.push(self.buffer.drain(..length).collect());
                (self.length, self.in_picture) = (None, false);
            }
            let needle = if self.in_picture { BOUNDARY } else { HEAD_END };
            let Some(found) = self.buffer[self.searched..].windows(needle.len()).position(|window| window == needle) else {
                self.searched = self.buffer.len().saturating_sub(needle.len() - 1);
                break;
            };
            let end = self.searched + found;
            if self.in_picture {
                pictures.push(self.buffer[..end].to_vec());
                // what follows is the next headers
                self.buffer.drain(..end + 2);
            } else {
                self.length = length_in(&self.buffer[..end]);
                self.buffer.drain(..end + needle.len());
            }
            self.in_picture = !self.in_picture;
            self.searched = 0;
        }
        if self.buffer.len() >= LARGEST_PART {
            return Err("the stream is not one of pictures");
        }
        Ok(pictures)
    }
}

/// A picture ready to draw: straight RGBA, rows top first.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The largest side of a picture: the server asks Chrome for 1920, a Mac's screen is under this.
const LARGEST_SIDE: usize = 8192;
const UNREADABLE: &str = "a picture that cannot be read";

/// A JPEG or a PNG, known by its first bytes (the server's Content-Type may be the one of the picture before).
/// `into` is a buffer to decode in, so that a stream reuses the same ones.
pub fn decode(bytes: &[u8], mut into: Vec<u8>) -> Result<Frame, &'static str> {
    let options = DecoderOptions::default().set_max_width(LARGEST_SIDE).set_max_height(LARGEST_SIDE);
    let (width, height);
    if bytes.starts_with(&[0xff, 0xd8]) {
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options.jpeg_set_out_colorspace(ColorSpace::RGBA));
        decoder.decode_headers().map_err(|_| UNREADABLE)?;
        (width, height) = decoder.dimensions().ok_or(UNREADABLE)?;
        into.resize(decoder.output_buffer_size().ok_or(UNREADABLE)?, 0);
        decoder.decode_into(&mut into).map_err(|_| UNREADABLE)?;
    } else if bytes.starts_with(b"\x89PNG") {
        let mut decoder = PngDecoder::new_with_options(ZCursor::new(bytes), options.png_set_strip_to_8bit(true).png_set_add_alpha_channel(true));
        decoder.decode_headers().map_err(|_| UNREADABLE)?;
        (width, height) = decoder.dimensions().ok_or(UNREADABLE)?;
        into.resize(decoder.output_buffer_size().ok_or(UNREADABLE)?, 0);
        decoder.decode_into(&mut into).map_err(|_| UNREADABLE)?;
        // a grey picture comes as grey and alpha
        if into.len() == width * height * 2 {
            into = into.as_chunks::<2>().0.iter().flat_map(|&[grey, alpha]| [grey, grey, grey, alpha]).collect();
        }
    } else {
        return Err(UNREADABLE);
    }
    let side = |side| u32::try_from(side).map_err(|_| UNREADABLE);
    if into.len() != width * height * 4 {
        return Err(UNREADABLE);
    }
    Ok(Frame { width: side(width)?, height: side(height)?, rgba: into })
}

/// What a watch sees.
pub enum Seen {
    Picture(Frame),
    /// a picture came that cannot be read: the one before stays
    Unreadable,
    /// there will be no more, and why
    Ended(String),
}

#[derive(Default)]
pub(crate) struct Stop {
    pub(crate) stopped: bool,
    pub(crate) socket: Option<TcpStream>,
}

/// A view being watched. Dropping it leaves the server, and nothing more is seen.
pub struct Watch(pub(crate) Arc<Mutex<Stop>>);

impl Drop for Watch {
    fn drop(&mut self) {
        let mut stop = lock(&self.0);
        stop.stopped = true;
        if let Some(socket) = &stop.socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Reads the view on one thread and decodes on another, so that a slow decoding or drawing skips pictures instead
/// of piling them up. `seen` is called on the decoding thread and gives back a buffer to decode the next one in
/// (empty when it has none). Nothing is tried again: what ended stays ended until it is watched again.
pub fn watch(link: Link, source: Source, mut seen: impl FnMut(Seen) -> Vec<u8> + Send + 'static) -> Watch {
    let stop = Arc::new(Mutex::new(Stop::default()));
    let (parts, read) = channel();
    let reading = stop.clone();
    std::thread::spawn(move || {
        let why = follow(&link, &source, &reading, &parts);
        let _ = parts.send(Err(why));
    });
    let decoding = stop.clone();
    std::thread::spawn(move || {
        let mut spare = Vec::new();
        while let Ok(mut next) = read.recv() {
            // only the last one is worth decoding; the end is kept for after it
            let mut ended = None;
            while let Ok(newer) = read.try_recv() {
                match newer {
                    Ok(part) => next = Ok(part),
                    Err(why) => ended = Some(why),
                }
            }
            let one = match next {
                Ok(part) => match decode(&part, std::mem::take(&mut spare)) {
                    Ok(frame) => Seen::Picture(frame),
                    Err(_) => Seen::Unreadable,
                },
                Err(why) => Seen::Ended(why),
            };
            if lock(&decoding).stopped {
                return;
            }
            spare = seen(one);
            if let Some(why) = ended {
                if !lock(&decoding).stopped {
                    seen(Seen::Ended(why));
                }
                return;
            }
        }
    });
    Watch(stop)
}

/// Chrome is started by the first look at a browser: the answer may take a while.
const FIRST_ANSWER: Duration = Duration::from_secs(60);

/// Passes on the pictures of the view until it ends; why it did.
fn follow(link: &Link, source: &Source, stop: &Mutex<Stop>, parts: &Sender<Result<Vec<u8>, String>>) -> String {
    const GONE: &str = "The server is not there.";
    let mac = matches!(source, Source::Computer { .. });
    let ended = match source {
        Source::Browser { .. } => "The picture stopped: the browser closed, or the server went.",
        Source::Computer { .. } => "The picture stopped: the Mac apps were turned off, or the server went.",
        Source::Simulator { .. } => "The picture stopped: the device went off, or the server went.",
    };
    let Some(path) = source.path() else { return "There is no such session.".into() };
    let Ok(cookie) = link.cookie() else { return GONE.into() };
    let Ok(mut stream) = link.dial() else { return GONE.into() };
    {
        let mut stop = lock(stop);
        if stop.stopped {
            return ended.into();
        }
        stop.socket = stream.try_clone().ok();
    }
    // HTTP/1.0: the server then sends the stream as it is, not in chunks
    let request = format!("GET {path} HTTP/1.0\r\nHost: {}:{}\r\nCookie: {cookie}\r\n\r\n", link.host, link.port);
    if stream.write_all(request.as_bytes()).is_err() || stream.set_read_timeout(Some(FIRST_ANSWER)).is_err() {
        return GONE.into();
    }
    let mut chunk = vec![0; 64 << 10];
    let mut head = Vec::new();
    let body = loop {
        if let Some(end) = head.windows(HEAD_END.len()).position(|window| window == HEAD_END) {
            break head.split_off(end + HEAD_END.len());
        }
        match stream.read(&mut chunk) {
            Ok(read) if read > 0 && head.len() < 16 << 10 => head.extend_from_slice(&chunk[..read]),
            _ => return "The server did not give the picture.".into(),
        }
    };
    let status = String::from_utf8_lossy(&head).split_whitespace().nth(1).unwrap_or("nothing").to_owned();
    // the view of the Mac apps is only there while the session has them on
    if status == "404" && mac {
        return "The session is not using the Mac apps.".into();
    }
    if status != "200" {
        return format!("The server has no picture to show (HTTP {status}).");
    }
    // a page that stands still sends nothing: silence is not an end
    if stream.set_read_timeout(None).is_err() {
        return ended.into();
    }
    let mut cut = Parts::default();
    let mut bytes = body;
    loop {
        match cut.push(&bytes) {
            Ok(pictures) => {
                if let Some(last) = pictures.into_iter().next_back()
                    && parts.send(Ok(last)).is_err()
                {
                    return ended.into();
                }
            }
            Err(why) => return format!("The picture stopped: {why}."),
        }
        match stream.read(&mut chunk) {
            Ok(read) if read > 0 => {
                bytes.clear();
                bytes.extend_from_slice(&chunk[..read]);
            }
            _ => return ended.into(),
        }
    }
}

/// Where a picture is drawn: the size of its area, in points, and of the picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    pub area: (f64, f64),
    pub picture: (u32, u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Middle => "middle",
            Self::Right => "right",
        }
    }
}

/// Pointer moves are sent at most this often, in seconds: enough for hovers, without flooding the socket.
const MOVE_EVERY: f64 = 0.04;

/// What the user holds over the picture, and what that sends (shared/browser.ts, BrowserInput). `modifiers` are
/// the bits of CDP: alt 1, ctrl 2, meta 4, shift 8.
#[derive(Default)]
pub struct Hands {
    /// the button held, and where on the page it was last
    pressed: Option<(Button, (f64, f64))>,
    /// the keys held: their name and code
    keys: Vec<(String, String)>,
    moved: Option<f64>,
}

fn mouse(kind: &str, (x, y): (f64, f64), button: &str, clicks: u32, modifiers: u8) -> Value {
    json!({ "kind": "mouse", "type": kind, "x": x, "y": y, "button": button, "clicks": clicks, "modifiers": modifiers })
}

fn key(kind: &str, name: &str, code: &str, modifiers: u8) -> Value {
    json!({ "kind": "key", "type": kind, "key": name, "code": code, "modifiers": modifiers })
}

impl Hands {
    fn due(&mut self, now: f64) -> bool {
        let due = self.moved.is_none_or(|moved| now - moved >= MOVE_EVERY);
        if due {
            self.moved = Some(now);
        }
        due
    }

    /// The point of the page under `at`, held at its edge when out of it: what is pressed must be let go.
    fn held_at(&self, stage: &Stage, at: (f64, f64)) -> Option<(f64, f64)> {
        let (x, y) = unclamped(stage.area, stage.picture, at)?;
        Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
    }

    pub fn press(&mut self, stage: &Stage, at: (f64, f64), button: Button, clicks: u32, modifiers: u8) -> Option<Value> {
        let on = fraction(stage.area, stage.picture, at)?;
        self.pressed = Some((button, on));
        // the first move of a drag is never held back
        self.moved = None;
        Some(mouse("mousePressed", on, button.name(), clicks, modifiers))
    }

    pub fn drag(&mut self, stage: &Stage, at: (f64, f64), modifiers: u8, now: f64) -> Option<Value> {
        let (button, _) = self.pressed?;
        let on = self.held_at(stage, at)?;
        self.pressed = Some((button, on));
        self.due(now).then(|| mouse("mouseMoved", on, button.name(), 0, modifiers))
    }

    pub fn release(&mut self, stage: &Stage, at: (f64, f64), clicks: u32, modifiers: u8) -> Option<Value> {
        let (button, last) = self.pressed.take()?;
        let on = self.held_at(stage, at).unwrap_or(last);
        Some(mouse("mouseReleased", on, button.name(), clicks, modifiers))
    }

    /// The pointer over the page with no button held.
    pub fn hover(&mut self, stage: &Stage, at: (f64, f64), modifiers: u8, now: f64) -> Option<Value> {
        if self.pressed.is_some() {
            return None;
        }
        let on = fraction(stage.area, stage.picture, at)?;
        self.due(now).then(|| mouse("mouseMoved", on, "none", 0, modifiers))
    }

    /// `delta`: by how much the page scrolls, as a browser counts it (down and right are positive).
    pub fn wheel(&self, stage: &Stage, at: (f64, f64), delta: (f64, f64)) -> Option<Value> {
        let (x, y) = fraction(stage.area, stage.picture, at)?;
        Some(json!({ "kind": "wheel", "x": x, "y": y, "dx": delta.0, "dy": delta.1 }))
    }

    /// A key is the one of its code, which shift does not change; one without a code is the one of its name.
    fn held(&self, name: &str, code: &str) -> Option<usize> {
        self.keys.iter().position(|(held_name, held_code)| if code.is_empty() { held_code.is_empty() && held_name == name } else { held_code == code })
    }

    pub fn key_down(&mut self, name: &str, code: &str, modifiers: u8) -> Value {
        if self.held(name, code).is_none() {
            self.keys.push((name.into(), code.into()));
        }
        key("keyDown", name, code, modifiers)
    }

    /// None for a key that was not pressed over the picture. It goes up under the name it went down with, which shift
    /// may have changed since: a page that remembers the keys held finds it again.
    pub fn key_up(&mut self, name: &str, code: &str, modifiers: u8) -> Option<Value> {
        let held = self.held(name, code)?;
        let (name, code) = self.keys.remove(held);
        Some(key("keyUp", &name, &code, modifiers))
    }

    /// Releases what is held: the user left, and the page must not stay with a button or a key down.
    pub fn let_go(&mut self) -> Vec<Value> {
        let button = self.pressed.take().map(|(button, on)| mouse("mouseReleased", on, button.name(), 1, 0));
        button.into_iter().chain(self.keys.drain(..).map(|(name, code)| key("keyUp", &name, &code, 0))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    /// 2 × 1: a red pixel, a blue one.
    const PNG: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0, 123, 64, 232, 221, 0, 0, 0, 13, 73, 68, 65, 84, 120, 218, 99, 248,
        207, 0, 4, 255, 1, 7, 0, 1, 255, 61, 125, 140, 73, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    const JPEG: &[u8] = include_bytes!("eight_by_eight.jpg");

    fn browser() -> Source {
        Source::Browser { session: "ab-1".into(), lane: 2 }
    }

    #[test]
    fn each_source_has_its_address_and_only_a_browser_takes_input() {
        assert_eq!(browser().path().as_deref(), Some("/browser/ab-1/view?lane=2"));
        assert_eq!(Source::Computer { session: "ab-1".into() }.path().as_deref(), Some("/computer/ab-1/view"));
        for session in ["", "a b", "a\r\nHost: x", "../a", "a?b"] {
            assert_eq!(Source::Computer { session: session.into() }.path(), None, "{session:?}");
        }
        assert_eq!(
            browser().input(json!({ "kind": "text", "text": "é" })),
            Some(json!({ "t": "browserInput", "sessionId": "ab-1", "lane": 2, "input": { "kind": "text", "text": "é" } }))
        );
        assert_eq!(Source::Computer { session: "a".into() }.input(json!({})), None);
        let phone = |id: &str| Source::Simulator { id: id.into() }.path();
        assert_eq!((phone("ab-1").as_deref(), phone("ab-1.2").as_deref()), (Some("/simulator/ab-1/view"), Some("/simulator/ab-1.2/view")));
        assert_eq!((phone("a b.1"), phone("../a")), (None, None));
    }

    /// The cases of src/state/browser.test.ts, the pointer counted from the corner of the box.
    #[test]
    fn the_point_of_the_page_under_the_pointer_is_found() {
        let (area, page) = ((800.0, 600.0), (1280, 800));
        // 800 wide: the picture is 800 × 500, with 50 px bands above and under it
        assert_eq!(fraction(area, page, (400.0, 300.0)), Some((0.5, 0.5)));
        assert_eq!(fraction(area, page, (0.0, 50.0)), Some((0.0, 0.0)));
        assert_eq!(fraction(area, page, (400.0, 10.0)), None, "over a band");
        assert_eq!(fraction(area, (0, 0), (400.0, 300.0)), None, "before the first picture");
        assert_eq!(fraction((0.0, 0.0), page, (0.0, 0.0)), None, "before the first layout");
        // a phone's page in the same box: bands on the sides
        assert_eq!(fraction((800.0, 600.0), (390, 780), (250.0, 0.0)), Some((0.0, 0.0)));
        assert_eq!(fraction((800.0, 600.0), (390, 780), (100.0, 300.0)), None);
    }

    #[test]
    fn at_any_size_and_ratio_the_corners_of_the_picture_are_the_corners_of_the_page() {
        for area in [(100.0, 900.0), (1600.0, 90.0), (333.0, 217.0), (1920.0, 1080.0)] {
            for picture in [(1920_u32, 1080_u32), (390, 844), (640, 640), (1, 7)] {
                let scale = f64::min(area.0 / f64::from(picture.0), area.1 / f64::from(picture.1));
                let (width, height) = (f64::from(picture.0) * scale, f64::from(picture.1) * scale);
                let (left, top) = ((area.0 - width) / 2.0, (area.1 - height) / 2.0);
                for (fx, fy) in [(0.001, 0.001), (0.5, 0.5), (0.999, 0.999), (0.25, 0.75)] {
                    let (x, y) = fraction(area, picture, (left + fx * width, top + fy * height)).unwrap_or_else(|| panic!("{area:?} {picture:?}"));
                    assert!((x - fx).abs() < 1e-9 && (y - fy).abs() < 1e-9, "{area:?} {picture:?}: {x} {y} for {fx} {fy}");
                }
                if left > 0.5 {
                    assert_eq!(fraction(area, picture, (left - 0.5, area.1 / 2.0)), None);
                }
                if top > 0.5 {
                    assert_eq!(fraction(area, picture, (area.0 / 2.0, top - 0.5)), None);
                }
            }
        }
    }

    const HEAD: &[u8] = b"--frame\r\nContent-Type: image/jpeg\r\n\r\n";

    /// As the server writes a picture: its bytes, then the next one's headers.
    fn part(data: &[u8]) -> Vec<u8> {
        [data, b"\r\n", HEAD].concat()
    }

    #[test]
    fn pictures_are_cut_out_of_the_stream_however_it_arrives() {
        let stream = [HEAD.to_vec(), part(b"one\r\n--fra"), part(b"two")].concat();
        let want = vec![b"one\r\n--fra".to_vec(), b"two".to_vec()];
        assert_eq!(Parts::default().push(&stream).unwrap(), want, "all at once");
        let mut parts = Parts::default();
        let got: Vec<Vec<u8>> = stream.iter().flat_map(|byte| parts.push(&[*byte]).unwrap()).collect();
        assert_eq!(got, want, "a byte at a time");
        // a cut picture is not one
        assert!(Parts::default().push(&stream[..HEAD.len() + 3]).unwrap().is_empty());
    }

    #[test]
    fn a_picture_told_with_its_length_does_not_wait_for_the_next_one() {
        // as an Android screen comes: another one only once it changes
        let told = |data: &[u8]| [format!("--frame\r\nContent-Type: image/png\r\ncontent-length: {}\r\n\r\n", data.len()).as_bytes(), data, b"\r\n"].concat();
        let (one, two) = (b"one\r\n--frame\r\n".to_vec(), b"two".to_vec());
        let mut parts = Parts::default();
        assert_eq!(parts.push(&told(&one)).unwrap(), std::slice::from_ref(&one));
        assert_eq!(parts.push(&told(&two)).unwrap(), std::slice::from_ref(&two));
        let mut parts = Parts::default();
        let got: Vec<Vec<u8>> = [told(&one), told(&two)].concat().iter().flat_map(|byte| parts.push(&[*byte]).unwrap()).collect();
        assert_eq!(got, [one, two], "a byte at a time");
    }

    #[test]
    fn a_stream_that_never_ends_a_picture_is_given_up() {
        let mut parts = Parts::default();
        parts.push(HEAD).unwrap();
        let chunk = vec![0; 1 << 20];
        let failed = (0..200).find(|_| parts.push(&chunk).is_err());
        assert_eq!(failed, Some(63), "given up at 64 MB held");
    }

    #[test]
    fn a_png_and_a_jpeg_are_decoded_whatever_the_server_calls_them() {
        let png = decode(PNG, Vec::new()).unwrap();
        assert_eq!((png.width, png.height, png.rgba), (2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]));
        let jpeg = decode(JPEG, vec![7; 3]).unwrap();
        assert_eq!((jpeg.width, jpeg.height, jpeg.rgba.len()), (8, 8, 8 * 8 * 4));
        let pixel = &jpeg.rgba[..4];
        assert!(pixel[0] < 10 && (118..=138).contains(&pixel[1]) && pixel[2] < 10 && pixel[3] == 255, "{pixel:?}");
    }

    #[test]
    fn what_is_not_a_picture_is_refused_without_a_panic() {
        for bytes in [&b""[..], b"GIF89a", b"not a picture", &JPEG[..100], &PNG[..30], &[0xff, 0xd8, 0xff, 0x00, 1, 2, 3], b"\x89PNG\r\n\x1a\n\0\0"] {
            assert!(decode(bytes, Vec::new()).is_err(), "{bytes:?}");
        }
    }

    /// A server that pairs, then answers the view with `status` and writes what the test gives; the request it was
    /// sent, and whether the other side closed, come back.
    fn server(status: &'static str, writes: Receiver<Vec<u8>>) -> (Link, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let (told, asked) = channel();
        std::thread::spawn(move || {
            let mut head = [0; 2048];
            let (mut pair, _) = listener.accept().unwrap();
            assert!(pair.read(&mut head).unwrap() > 0);
            write!(pair, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n").unwrap();
            drop(pair);
            let (mut view, _) = listener.accept().unwrap();
            let read = view.read(&mut head).unwrap();
            told.send(String::from_utf8_lossy(&head[..read]).into_owned()).unwrap();
            write!(view, "HTTP/1.1 {status}\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\nConnection: close\r\n\r\n").unwrap();
            view.write_all(HEAD).unwrap();
            let mut closed = view.try_clone().unwrap();
            let gone = told.clone();
            std::thread::spawn(move || {
                while closed.read(&mut [0; 64]).is_ok_and(|read| read > 0) {}
                let _ = gone.send("closed".into());
            });
            for bytes in writes {
                if view.write_all(&bytes).is_err() {
                    return;
                }
            }
            let _ = view.shutdown(std::net::Shutdown::Write);
        });
        (link, asked)
    }

    /// What was seen, as words.
    fn watching(link: Link, slow: Duration) -> (Watch, Receiver<String>) {
        let (send, seen) = channel();
        let watch = watch(link, browser(), move |one| {
            std::thread::sleep(slow);
            let words = match one {
                Seen::Picture(frame) => format!("{}x{}", frame.width, frame.height),
                Seen::Unreadable => "unreadable".into(),
                Seen::Ended(why) => why,
            };
            let _ = send.send(words);
            Vec::new()
        });
        (watch, seen)
    }

    fn next(seen: &Receiver<String>) -> String {
        seen.recv_timeout(Duration::from_secs(10)).expect("something")
    }

    #[test]
    fn the_pictures_of_the_view_are_shown_until_it_ends() {
        let (write, writes) = channel();
        let (link, asked) = server("200 OK", writes);
        let (_watch, seen) = watching(link, Duration::ZERO);
        let request = next(&asked);
        assert!(request.starts_with("GET /browser/ab-1/view?lane=2 HTTP/1.0\r\n") && request.contains("\r\nCookie: poste_session=k\r\n"), "{request}");
        write.send(part(PNG)).unwrap();
        assert_eq!(next(&seen), "2x1");
        write.send(part(b"spoilt")).unwrap();
        assert_eq!(next(&seen), "unreadable");
        write.send(part(JPEG)).unwrap();
        assert_eq!(next(&seen), "8x8");
        // half a picture, then the browser closes
        write.send(JPEG[..50].to_vec()).unwrap();
        drop(write);
        assert_eq!(next(&seen), "The picture stopped: the browser closed, or the server went.");
    }

    #[test]
    fn a_slow_drawing_is_given_the_last_picture_only() {
        let (write, writes) = channel();
        let (link, _asked) = server("200 OK", writes);
        let (_watch, seen) = watching(link, Duration::from_millis(200));
        write.send(part(PNG)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        for _ in 0..20 {
            write.send(part(PNG)).unwrap();
        }
        write.send(part(JPEG)).unwrap();
        drop(write);
        let mut shown = vec![];
        while shown.last().is_none_or(|last: &String| !last.starts_with("The picture stopped")) {
            shown.push(next(&seen));
        }
        assert!(shown.len() <= 5, "{shown:?}");
        assert_eq!(shown[shown.len() - 2], "8x8", "{shown:?}");
    }

    #[test]
    fn a_server_that_says_no_or_is_not_there_is_said() {
        let (_write, writes) = channel();
        let (link, _asked) = server("404 Not Found", writes);
        let (_watch, seen) = watching(link, Duration::ZERO);
        assert_eq!(next(&seen), "The server has no picture to show (HTTP 404).");
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{port}/pair?secret=a"))).unwrap();
        let (_watch, seen) = watching(link, Duration::ZERO);
        assert_eq!(next(&seen), "The server is not there.");
    }

    #[test]
    fn the_mac_apps_that_are_off_are_said_in_their_own_words() {
        let (_write, writes) = channel();
        let (link, _asked) = server("404 Not Found", writes);
        let (send, seen) = channel();
        let _watch = watch(link, Source::Computer { session: "a".into() }, move |one| {
            if let Seen::Ended(why) = one {
                let _ = send.send(why);
            }
            Vec::new()
        });
        assert_eq!(next(&seen), "The session is not using the Mac apps.");
        let (write, writes) = channel();
        let (link, _asked) = server("200 OK", writes);
        let (send, seen) = channel();
        let _watch = watch(link, Source::Computer { session: "a".into() }, move |one| {
            if let Seen::Ended(why) = one {
                let _ = send.send(why);
            }
            Vec::new()
        });
        drop(write);
        assert_eq!(next(&seen), "The picture stopped: the Mac apps were turned off, or the server went.");
    }

    #[test]
    fn a_watch_that_is_dropped_leaves_the_server_and_says_nothing_more() {
        let (write, writes) = channel();
        let (link, asked) = server("200 OK", writes);
        let (watch, seen) = watching(link, Duration::ZERO);
        next(&asked);
        write.send(part(PNG)).unwrap();
        next(&seen);
        drop(watch);
        assert_eq!(next(&asked), "closed");
        let _ = write.send(part(PNG));
        // the thread ends, and with it the sender of what was seen
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            match seen.recv_timeout(Duration::from_millis(100)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(words) => panic!("{words}"),
                Err(_) => assert!(Instant::now() < until, "still watching"),
            }
        }
    }

    const AREA: Stage = Stage { area: (800.0, 600.0), picture: (1280, 800) };
    const MIDDLE: (f64, f64) = (400.0, 300.0);

    fn mouse(kind: &str, x: f64, y: f64, button: &str, clicks: u32, modifiers: u8) -> Value {
        json!({ "kind": "mouse", "type": kind, "x": x, "y": y, "button": button, "clicks": clicks, "modifiers": modifiers })
    }

    #[test]
    fn a_click_a_double_click_and_a_right_click_are_sent_where_they_are() {
        let mut hands = Hands::default();
        assert_eq!(hands.press(&AREA, MIDDLE, Button::Left, 1, 8), Some(mouse("mousePressed", 0.5, 0.5, "left", 1, 8)));
        assert_eq!(hands.release(&AREA, MIDDLE, 1, 8), Some(mouse("mouseReleased", 0.5, 0.5, "left", 1, 8)));
        assert_eq!(hands.press(&AREA, MIDDLE, Button::Left, 2, 0), Some(mouse("mousePressed", 0.5, 0.5, "left", 2, 0)));
        assert_eq!(hands.release(&AREA, MIDDLE, 2, 0), Some(mouse("mouseReleased", 0.5, 0.5, "left", 2, 0)));
        assert_eq!(hands.press(&AREA, MIDDLE, Button::Right, 1, 0), Some(mouse("mousePressed", 0.5, 0.5, "right", 1, 0)));
        assert_eq!(hands.release(&AREA, MIDDLE, 1, 0), Some(mouse("mouseReleased", 0.5, 0.5, "right", 1, 0)));
        // a press on a band is no press, and neither is its release
        assert_eq!(hands.press(&AREA, (400.0, 10.0), Button::Left, 1, 0), None);
        assert_eq!(hands.release(&AREA, MIDDLE, 1, 0), None);
    }

    #[test]
    fn a_drag_stays_on_the_page_and_is_always_let_go() {
        let mut hands = Hands::default();
        hands.press(&AREA, MIDDLE, Button::Left, 1, 0);
        assert_eq!(hands.drag(&AREA, (600.0, 300.0), 0, 1.0), Some(mouse("mouseMoved", 0.75, 0.5, "left", 0, 0)));
        assert_eq!(hands.drag(&AREA, (601.0, 300.0), 0, 1.01), None, "40 ms between two moves");
        // out of the picture: held at its edge, so the page is not left with its button down
        assert_eq!(hands.drag(&AREA, (900.0, 0.0), 0, 2.0), Some(mouse("mouseMoved", 1.0, 0.0, "left", 0, 0)));
        assert_eq!(hands.hover(&AREA, MIDDLE, 0, 3.0), None, "a move while held is the drag's");
        assert_eq!(hands.release(&AREA, (-10.0, 700.0), 1, 0), Some(mouse("mouseReleased", 0.0, 1.0, "left", 1, 0)));
        assert_eq!(hands.drag(&AREA, MIDDLE, 0, 4.0), None);
    }

    #[test]
    fn a_hover_and_a_wheel_are_sent_over_the_page_only() {
        let mut hands = Hands::default();
        assert_eq!(hands.hover(&AREA, MIDDLE, 0, 1.0), Some(mouse("mouseMoved", 0.5, 0.5, "none", 0, 0)));
        assert_eq!(hands.hover(&AREA, MIDDLE, 0, 1.039), None);
        assert!(hands.hover(&AREA, MIDDLE, 0, 1.05).is_some());
        assert_eq!(hands.hover(&AREA, (400.0, 10.0), 0, 2.0), None);
        assert_eq!(hands.wheel(&AREA, MIDDLE, (3.0, 120.0)), Some(json!({ "kind": "wheel", "x": 0.5, "y": 0.5, "dx": 3.0, "dy": 120.0 })));
        assert_eq!(hands.wheel(&AREA, (400.0, 10.0), (0.0, 1.0)), None);
    }

    #[test]
    fn a_key_is_let_go_once_and_only_if_it_was_pressed() {
        let key = |kind: &str, key: &str, code: &str, modifiers: u8| json!({ "kind": "key", "type": kind, "key": key, "code": code, "modifiers": modifiers });
        let mut hands = Hands::default();
        assert_eq!(hands.key_down("A", "KeyA", 8), key("keyDown", "A", "KeyA", 8));
        // shift let go first: the key would come back up as another one, and the page keeps the one it was given
        assert_eq!(hands.key_up("a", "KeyA", 0), Some(key("keyUp", "A", "KeyA", 0)));
        assert_eq!(hands.key_up("a", "KeyA", 0), None);
        assert_eq!(hands.key_up("e", "KeyE", 0), None, "the letter that ended a dead key was never pressed");
        // two keys without a code are two keys
        hands.key_down("é", "", 0);
        assert_eq!(hands.key_up("à", "", 0), None);
        assert_eq!(hands.key_up("é", "", 0), Some(key("keyUp", "é", "", 0)));
    }

    #[test]
    fn what_is_held_is_let_go_when_the_user_leaves() {
        let mut hands = Hands::default();
        hands.press(&AREA, MIDDLE, Button::Left, 1, 0);
        hands.drag(&AREA, (600.0, 300.0), 0, 1.0);
        hands.key_down("Shift", "ShiftLeft", 8);
        assert_eq!(
            hands.let_go(),
            [mouse("mouseReleased", 0.75, 0.5, "left", 1, 0), json!({ "kind": "key", "type": "keyUp", "key": "Shift", "code": "ShiftLeft", "modifiers": 0 })]
        );
        assert!(hands.let_go().is_empty());
        assert_eq!(hands.release(&AREA, MIDDLE, 1, 0), None);
    }
}
