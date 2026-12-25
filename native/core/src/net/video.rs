//! The live screen of a device as a video (`src/lib/live-video.ts`): H.264 over a WebSocket, asked again when it ends, and
//! handed frame by frame to what decodes and draws it. The stream is a series of envelopes: a length on four bytes, a tag,
//! then the content.

use std::io::ErrorKind;
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tungstenite::{Error, Message, WebSocket};

use super::link::Link;
use crate::state::workspace::picture::{Frame, Source, Stop, Watch, decode, lock};

/// What an envelope holds: how to decode, a frame whole or told from the one before, a JPEG to show meanwhile.
const DESCRIPTION: u8 = 1;
const KEYFRAME: u8 = 2;
const DELTA: u8 = 3;
const SEED: u8 = 4;
const MAX_ENVELOPE: usize = 32 << 20;
/// Envelopes waiting to be decoded beyond which the picture is too late: it starts again from now.
const TOO_LATE: usize = 30;
/// Starts in a row that showed nothing: this computer does not do it.
const MAX_FAILURES: u32 = 3;

#[derive(Clone, Copy)]
struct Times {
    /// before a video that ended is asked again
    again: Duration,
    /// a frame comes at once to who starts watching: none by then means that none is encoded
    first: Duration,
}

const TIMES: Times = Times { again: Duration::from_millis(800), first: Duration::from_secs(5) };

/// The stream, or a frame of it, is not a video that can be shown here.
#[derive(Debug, PartialEq)]
pub struct NotAVideo;

#[derive(Debug, PartialEq)]
struct Envelope {
    tag: u8,
    content: Vec<u8>,
}

/// Puts together the envelopes of a stream that comes in pieces of any size.
#[derive(Default)]
struct Envelopes {
    held: Vec<u8>,
}

impl Envelopes {
    /// The envelopes that ended with these bytes.
    fn push(&mut self, piece: &[u8]) -> Result<Vec<Envelope>, NotAVideo> {
        self.held.extend_from_slice(piece);
        let (mut found, mut at) = (vec![], 0);
        while let Some((length, rest)) = self.held[at..].split_first_chunk() {
            let length = usize::try_from(u32::from_be_bytes(*length)).map_err(|_| NotAVideo)?;
            if !(1..=MAX_ENVELOPE).contains(&length) {
                return Err(NotAVideo);
            }
            let Some((tag, content)) = rest.get(..length).and_then(<[u8]>::split_first) else { break };
            found.push(Envelope { tag: *tag, content: content.to_vec() });
            at += 4 + length;
        }
        self.held.drain(..at);
        Ok(found)
    }
}

/// How to decode a video, as an MP4 says it (avcC): the sets of parameters of the stream, and on how many bytes the length
/// of each part of a frame is written.
#[derive(Debug, PartialEq)]
pub struct Description<'a> {
    pub sets: Vec<&'a [u8]>,
    pub length_size: u8,
}

/// None when `avcc` is no description of an H.264 video.
pub fn read_description(avcc: &[u8]) -> Option<Description<'_>> {
    let (&[1, _, _, _, lengths, sequences], mut rest) = avcc.split_first_chunk()? else { return None };
    let mut sets = vec![];
    // the sets of the sequence, then those of the pictures, whose count comes after them
    let mut count = sequences & 31;
    for of_pictures in [false, true] {
        if of_pictures {
            (count, rest) = rest.split_first().map(|(count, rest)| (*count, rest))?;
        }
        for _ in 0..count {
            let (length, after) = rest.split_first_chunk()?;
            let set;
            (set, rest) = after.split_at_checked(usize::from(u16::from_be_bytes(*length)))?;
            sets.push(set);
        }
    }
    Some(Description { sets, length_size: (lengths & 3) + 1 })
}

/// What decodes the video and draws it, on a thread of its own.
pub trait Player: Send + 'static {
    /// a picture to show until the first frame
    fn seed(&mut self, picture: Frame);
    /// how to decode what follows (avcC)
    fn describe(&mut self, description: &[u8]) -> Result<(), NotAVideo>;
    /// decodes and draws the next frame; false when the decoder gives no picture for it
    fn frame(&mut self, frame: &[u8]) -> Result<bool, NotAVideo>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Told {
    Shown,
    /// it cannot be shown here: nothing more is tried
    Failed,
}

/// Plays the live video of the device `id` until what it returns is dropped.
pub fn play(link: Link, id: String, player: impl Player, told: impl FnMut(Told) + Send + 'static) -> Watch {
    play_timed(link, id, player, told, TIMES)
}

fn play_timed(link: Link, id: String, mut player: impl Player, mut told: impl FnMut(Told) + Send + 'static, times: Times) -> Watch {
    let stop = Arc::new(Mutex::new(Stop::default()));
    let playing = stop.clone();
    std::thread::spawn(move || {
        let path = Source::Simulator { id }.path().and_then(|path| Some(format!("{}live", path.strip_suffix("view")?)));
        let mut failures = 0;
        while let Some(path) = path.as_deref().filter(|_| failures <= MAX_FAILURES) {
            if start(&link, path, &playing, &mut player, &mut told, times.first) {
                failures = 0;
            }
            failures += 1;
            if failures <= MAX_FAILURES {
                std::thread::sleep(times.again);
            }
            if lock(&playing).stopped {
                return;
            }
        }
        told(Told::Failed);
    });
    Watch(stop)
}

/// Plays the video until it ends, or is stopped; whether a frame of it was shown. It is read on this thread and decoded on
/// another, to know when the decoding falls behind.
fn start(link: &Link, path: &str, stop: &Mutex<Stop>, player: &mut impl Player, told: &mut (impl FnMut(Told) + Send), first: Duration) -> bool {
    let until = Instant::now() + first;
    let Some(mut socket) = link.cookie().ok().and_then(|cookie| link.upgrade(&cookie, path)) else { return false };
    let Ok(wire) = socket.get_ref().try_clone() else { return false };
    {
        let mut stop = lock(stop);
        if stop.stopped {
            return false;
        }
        stop.socket = socket.get_ref().try_clone().ok();
    }
    let (shown, late) = (AtomicBool::new(false), AtomicBool::new(false));
    let (give, envelopes) = sync_channel(TOO_LATE);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let over = || late.load(Ordering::Relaxed) || lock(stop).stopped;
            // a frame that cannot be decoded ends the stream too: it is asked again
            let _ = show(envelopes, player, told, &shown, over);
            let _ = wire.shutdown(Shutdown::Both);
        });
        read(&mut socket, &give, &shown, &late, until);
        drop(give);
    });
    shown.into_inner()
}

/// Passes on the envelopes of the stream until it ends, or nothing of it was shown by `until`.
fn read(socket: &mut WebSocket<TcpStream>, give: &SyncSender<Envelope>, shown: &AtomicBool, late: &AtomicBool, until: Instant) {
    let mut envelopes = Envelopes::default();
    loop {
        // a screen that stands still sends nothing: silence is not an end once it shows
        let wait = (!shown.load(Ordering::Relaxed)).then(|| until.saturating_duration_since(Instant::now()));
        // a wait of nothing is refused
        if socket.get_ref().set_read_timeout(wait).is_err() {
            return;
        }
        match socket.read() {
            Ok(Message::Binary(piece)) => {
                let Ok(found) = envelopes.push(&piece) else { return };
                for envelope in found {
                    if give.try_send(envelope).is_err() {
                        late.store(true, Ordering::Relaxed);
                        return;
                    }
                }
            }
            Ok(_) => {}
            Err(Error::Io(error)) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
    }
}

/// Hands the player what it can use, until the stream ends or is `over`.
fn show(envelopes: Receiver<Envelope>, player: &mut impl Player, told: &mut impl FnMut(Told), shown: &AtomicBool, over: impl Fn() -> bool) -> Result<(), NotAVideo> {
    // nothing is decoded before it is known how, nor a frame told from one that never came
    let (mut described, mut follows) = (false, false);
    for Envelope { tag, content } in envelopes {
        if over() {
            break;
        }
        match tag {
            SEED if !shown.load(Ordering::Relaxed) => {
                if let Ok(picture) = decode(&content, vec![]) {
                    player.seed(picture);
                    told(Told::Shown);
                }
            }
            DESCRIPTION => {
                player.describe(&content)?;
                (described, follows) = (true, false);
            }
            KEYFRAME | DELTA if described && (follows || tag == KEYFRAME) => {
                follows = true;
                if player.frame(&content)? {
                    shown.store(true, Ordering::Relaxed);
                    told(Told::Shown);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, Sender, channel};

    const AVCC: &[u8] = &[1, 0x64, 0, 0x33];
    const JPEG: &[u8] = include_bytes!("../state/workspace/picture_test.jpg");
    const QUICK: Times = Times { again: Duration::from_millis(20), first: Duration::from_millis(300) };
    /// Nothing is said in the time a start takes.
    const QUIET: Duration = Duration::from_millis(500);
    const SOON: Duration = Duration::from_secs(20);

    fn envelope(tag: u8, content: &[u8]) -> Vec<u8> {
        [&u32::try_from(content.len() + 1).unwrap().to_be_bytes()[..], &[tag], content].concat()
    }

    /// are the same whatever the pieces they come in
    #[test]
    fn envelopes_are_the_same_whatever_the_pieces_they_come_in() {
        let all = [envelope(1, AVCC), envelope(2, &[7, 8, 9]), envelope(3, &[])].concat();
        for size in [1, 3, 6, all.len()] {
            let mut envelopes = Envelopes::default();
            let found: Vec<(u8, Vec<u8>)> = all.chunks(size).flat_map(|piece| envelopes.push(piece).unwrap()).map(|one| (one.tag, one.content)).collect();
            assert_eq!(found, [(1, AVCC.to_vec()), (2, vec![7, 8, 9]), (3, vec![])], "by {size}");
        }
    }

    /// are refused when they are none, rather than waited for without end
    #[test]
    fn what_is_no_envelope_is_refused_rather_than_waited_for() {
        assert_eq!(Envelopes::default().push(b"<html>"), Err(NotAVideo));
        assert_eq!(Envelopes::default().push(&[0; 5]), Err(NotAVideo));
    }

    /// say how to decode
    #[test]
    fn a_description_says_how_to_decode() {
        let whole = [1, 0x64, 0, 0x33, 0xff, 0xe1, 0, 3, 0x67, 1, 2, 1, 0, 2, 0x68, 3];
        assert_eq!(read_description(&whole), Some(Description { sets: vec![&[0x67, 1, 2], &[0x68, 3]], length_size: 4 }));
        for cut in 0..whole.len() {
            assert_eq!(read_description(&whole[..cut]), None, "cut at {cut}");
        }
        assert_eq!(read_description(&[2, 0x64, 0, 0x33, 0xff, 0xe0, 0]), None, "of another version");
    }

    /// What the player was asked, in order.
    struct Decoder {
        said: Sender<String>,
        /// a frame that cannot be decoded
        broken: u8,
        slow: Duration,
    }

    impl Player for Decoder {
        fn seed(&mut self, picture: Frame) {
            let _ = self.said.send(format!("seed {} × {}", picture.width, picture.height));
        }

        fn describe(&mut self, description: &[u8]) -> Result<(), NotAVideo> {
            let _ = self.said.send(format!("described by {}", description.len()));
            Ok(())
        }

        fn frame(&mut self, frame: &[u8]) -> Result<bool, NotAVideo> {
            std::thread::sleep(self.slow);
            let _ = self.said.send(format!("frame {frame:?}"));
            if frame == [self.broken] { Err(NotAVideo) } else { Ok(true) }
        }
    }

    impl Drop for Decoder {
        fn drop(&mut self) {
            let _ = self.said.send("let go of".into());
        }
    }

    enum Answer {
        Refused,
        /// sent, then the server waits for the other side to leave
        Held(Vec<u8>),
        /// sent, then the server leaves
        Cut(Vec<u8>),
    }

    struct Fake {
        link: Link,
        /// the head of each request for the video
        asked: Receiver<String>,
        left: Receiver<()>,
    }

    /// A server that pairs, and gives the answers one a start, then refuses.
    fn serve(answers: Vec<Answer>) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = Link::parse(Some(&format!("http://127.0.0.1:{}/pair?secret=made-up", listener.local_addr().unwrap().port()))).unwrap();
        let ((ask, asked), (leave, left)) = (channel(), channel());
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for mut stream in listener.incoming().flatten() {
                let mut head = [0; 2048];
                let read = stream.peek(&mut head).unwrap_or(0);
                let text = String::from_utf8_lossy(&head[..read]).into_owned();
                if text.starts_with("GET /pair") {
                    let _ = stream.read(&mut head);
                    let _ = write!(stream, "HTTP/1.1 303 See Other\r\nset-cookie: poste_session=k; Path=/\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let _ = ask.send(text);
                let (sent, held) = match answers.next().unwrap_or(Answer::Refused) {
                    Answer::Refused => continue,
                    Answer::Held(sent) => (sent, true),
                    Answer::Cut(sent) => (sent, false),
                };
                let mut socket = tungstenite::accept(stream).unwrap();
                socket.send(Message::binary(sent)).unwrap();
                if held {
                    let leave = leave.clone();
                    std::thread::spawn(move || {
                        while socket.read().is_ok() {}
                        let _ = leave.send(());
                    });
                }
            }
        });
        Fake { link, asked, left }
    }

    fn watch(fake: &Fake, slow: Duration) -> (Watch, Receiver<String>, Receiver<Told>) {
        let ((said, heard), (tell, told)) = (channel(), channel());
        let watch = play_timed(fake.link.clone(), "a.2".into(), Decoder { said, broken: 99, slow }, move |one| tell.send(one).unwrap_or_default(), QUICK);
        (watch, heard, told)
    }

    fn next(heard: &Receiver<String>, count: usize) -> Vec<String> {
        (0..count).map(|_| heard.recv_timeout(SOON).unwrap()).collect()
    }

    /// is drawn at the size it shows, and let go of at once when it is no longer watched
    // the size: `video::mac` draws the frame as it is, and Rune reduces it to the one it shows
    #[test]
    fn a_video_is_drawn_and_let_go_of_at_once_when_it_is_no_longer_watched() {
        let stream = [envelope(3, &[1]), envelope(1, AVCC), envelope(3, &[2]), envelope(2, &[3]), envelope(3, &[4])].concat();
        let fake = serve(vec![Answer::Held(stream)]);
        let (watch, heard, told) = watch(&fake, Duration::ZERO);
        assert_eq!(next(&heard, 3), ["described by 4", "frame [3]", "frame [4]"], "nothing before it is known how, then nothing before a whole frame");
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Shown));
        let asked = fake.asked.recv_timeout(SOON).unwrap();
        for line in ["GET /simulator/a.2/live HTTP/1.1", "poste_session=k", &format!("http://127.0.0.1:{}", fake.link.port)] {
            assert!(asked.contains(line), "{line} in {asked}");
        }
        drop(watch);
        fake.left.recv_timeout(SOON).unwrap();
        assert_eq!(next(&heard, 1), ["let go of"]);
        assert!(!told.iter().any(|one| one == Told::Failed));
        assert!(fake.asked.recv_timeout(QUIET).is_err(), "it is not asked again");
    }

    /// starts again, then gives up for pictures when nothing ever shows
    #[test]
    fn a_video_starts_again_then_gives_up_for_pictures_when_nothing_ever_shows() {
        let fake = serve(vec![]);
        let (_watch, _heard, told) = watch(&fake, Duration::ZERO);
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Failed));
        assert_eq!(told.recv_timeout(SOON).ok(), None, "once");
        assert_eq!(fake.asked.try_iter().count(), 4);
    }

    /// gives up on a computer that sends no frame, and never after it was stopped
    #[test]
    fn a_video_with_no_frame_is_given_up_and_never_after_it_was_stopped() {
        let silent = || Answer::Held(envelope(1, AVCC));
        let fake = serve(vec![silent(), silent(), silent(), silent()]);
        let (first, _heard, told) = watch(&fake, Duration::ZERO);
        fake.left.recv_timeout(SOON).unwrap();
        drop(first);
        assert_eq!(told.recv_timeout(SOON).ok(), None, "its thread ended without a word");
        assert!(fake.asked.try_iter().count() <= 2);

        let fake = serve(vec![silent(), silent(), silent(), silent()]);
        let (_watch, _heard, told) = watch(&fake, Duration::ZERO);
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Failed));
        assert_eq!(fake.asked.try_iter().count(), 4);
    }

    #[test]
    fn a_video_that_showed_is_asked_again_each_time_it_is_cut() {
        let whole = |frame| Answer::Cut([envelope(1, AVCC), envelope(2, &[frame])].concat());
        let fake = serve((1..=6).map(whole).collect());
        let (_watch, heard, told) = watch(&fake, Duration::ZERO);
        let frames: Vec<String> = next(&heard, 12).into_iter().filter(|said| said.starts_with("frame")).collect();
        assert_eq!(frames, (1..=6).map(|frame| format!("frame [{frame}]")).collect::<Vec<_>>());
        // the server is gone for good
        assert!(told.iter().any(|one| one == Told::Failed));
        assert_eq!(fake.asked.try_iter().count(), 9, "the three starts after the last one that showed");
    }

    #[test]
    fn a_frame_that_cannot_be_decoded_and_a_stream_that_is_no_video_start_again() {
        let answers = vec![
            Answer::Held([envelope(1, AVCC), envelope(2, &[99]), envelope(3, &[1])].concat()),
            Answer::Held(b"<html>".to_vec()),
            Answer::Held([envelope(1, AVCC), envelope(2, &[5])].concat()),
        ];
        let fake = serve(answers);
        let (_watch, heard, told) = watch(&fake, Duration::ZERO);
        assert_eq!(next(&heard, 4), ["described by 4", "frame [99]", "described by 4", "frame [5]"]);
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Shown));
        assert_eq!(fake.asked.try_iter().count(), 3);
    }

    #[test]
    fn a_seed_shows_until_the_first_frame_only() {
        let stream = [envelope(4, b"no picture"), envelope(4, JPEG), envelope(1, AVCC), envelope(2, &[1]), envelope(4, JPEG), envelope(3, &[2])].concat();
        let fake = serve(vec![Answer::Held(stream)]);
        let (_watch, heard, told) = watch(&fake, Duration::ZERO);
        assert_eq!(next(&heard, 4), ["seed 8 × 8", "described by 4", "frame [1]", "frame [2]"]);
        assert_eq!(told.recv_timeout(SOON), Ok(Told::Shown));
    }

    #[test]
    fn a_picture_that_is_too_late_starts_again_from_now() {
        let many: Vec<u8> = (0..60).flat_map(|_| envelope(3, &[1])).collect();
        let fake = serve(vec![Answer::Held([envelope(1, AVCC), envelope(2, &[0]), many].concat()), Answer::Held([envelope(1, AVCC), envelope(2, &[7])].concat())]);
        let (_watch, heard, _told) = watch(&fake, Duration::from_millis(5));
        let heard: Vec<String> = std::iter::from_fn(|| heard.recv_timeout(SOON).ok()).take_while(|said| said != "frame [7]").collect();
        assert!(heard.len() < 40, "{} were decoded", heard.len());
        assert_eq!(fake.asked.try_iter().count(), 2);
    }

    // not carried: leaves to its page what to do when it is told to be too slow
    // because: the server only says so to a linked phone that lets it choose the quality; this window always has the sharp one
}
