//! The live screen of an Android emulator: the H.264 of its own `screenrecord`, put in the envelopes the page already
//! reads for iOS (src/lib/live-video.ts), so that nothing is encoded twice nor by this computer. A still screen sends
//! nothing.

use std::path::PathBuf;
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::spawn_local;

use crate::base::environment::Environment;

const DESCRIPTION: u8 = 1;
const KEYFRAME: u8 = 2;
const DELTA: u8 = 3;
const SLICE: u8 = 1;
const WHOLE: u8 = 5;
const SPS: u8 = 7;
const PPS: u8 = 8;
/// without anything more by then, what came is a whole frame: the next one, which would say so, may be long to come
const STILL: Duration = Duration::from_millis(25);
const MAX_HELD: usize = 16 * 1024 * 1024;
// ponytail: counted in frames, not bytes: about 1 MB of the sharp picture at 60 a second
const MAX_UNSENT: usize = 60;
const MARK: [u8; 3] = [0, 0, 1];

pub fn envelope(tag: u8, content: &[u8]) -> Vec<u8> {
    let length = u32::try_from(content.len() + 1).unwrap_or(u32::MAX);
    [&length.to_be_bytes()[..], &[tag], content].concat()
}

/// How to decode, as an MP4 says it (avcC), from the two sets of parameters of the stream.
pub fn description(sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let length = |part: &[u8]| u16::try_from(part.len()).unwrap_or(u16::MAX).to_be_bytes();
    let byte = |at| sps.get(at).copied().unwrap_or(0);
    [&[1, byte(1), byte(2), byte(3), 0xff, 0xe1][..], &length(sps), sps, &[1], &length(pps), pps].concat()
}

/// Reads a stream whose units are apart by "00 00 01", in pieces of any size, and gives the page's envelopes.
#[derive(Default)]
pub struct VideoReader {
    held: Vec<u8>,
    sps: Option<Vec<u8>>,
    /// the last unit was given though nothing had said it was whole
    whole: bool,
}

/// Where the next mark starts, from `at` on.
fn mark_from(held: &[u8], at: usize) -> Option<usize> {
    held.get(at..)?.windows(MARK.len()).position(|bytes| bytes == MARK).map(|found| found + at)
}

impl VideoReader {
    fn unit(&mut self, content: &[u8]) -> Option<Vec<u8>> {
        let end = content.iter().rposition(|byte| *byte != 0).map_or(0, |at| at + 1);
        let nal = &content[..end];
        let kind = nal.first()? & 31;
        match kind {
            SPS => self.sps = Some(nal.to_vec()),
            PPS => return self.sps.as_ref().map(|sps| envelope(DESCRIPTION, &description(sps, nal))),
            SLICE | WHOLE => {
                let length = u32::try_from(nal.len()).unwrap_or(u32::MAX).to_be_bytes();
                return Some(envelope(if kind == WHOLE { KEYFRAME } else { DELTA }, &[&length[..], nal].concat()));
            }
            _ => {}
        }
        None
    }

    pub fn read(&mut self, piece: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
        let seen = self.held.len().saturating_sub(2);
        self.held.extend_from_slice(piece);
        if self.held.len() > MAX_HELD {
            return Err("not a live video");
        }
        let first = mark_from(&self.held, 0);
        // more of a frame given as whole: those after it are told from one the page never had
        if self.whole && self.held.len() >= 3 && first.is_none_or(|at| at > 1) {
            return Err("a frame came in two parts");
        }
        let Some(first) = first else { return Ok(Vec::new()) };
        self.whole = false;
        let held = std::mem::take(&mut self.held);
        let mut start = first;
        let mut found = Vec::new();
        let mut from = seen.saturating_sub(first).max(3) + first;
        while let Some(next) = mark_from(&held, from) {
            found.extend(self.unit(&held[start + 3..next]));
            start = next;
            from = next + 3;
        }
        self.held = held[start..].to_vec();
        Ok(found)
    }

    /// What is held is whole.
    pub fn end(&mut self) -> Option<Vec<u8>> {
        let held = std::mem::take(&mut self.held);
        let last = held.strip_prefix(&MARK).unwrap_or_default();
        self.whole = !last.is_empty();
        self.unit(last)
    }
}

pub struct RecordOptions {
    pub adb: PathBuf,
    pub env: Environment,
    pub serial: String,
    pub size: Option<(u32, u32)>,
    pub bit_rate: u32,
    /// in seconds, 0 for none
    pub limit: u32,
}

/// The frames of a screen being filmed, until nobody reads them.
pub struct Recording {
    pub frames: mpsc::Receiver<Vec<u8>>,
    /// set when it stopped because they were not read fast enough: what was given is still a chain, none left out
    pub behind: Rc<std::cell::Cell<bool>>,
}

pub type Record = Rc<dyn Fn(RecordOptions) -> Recording>;

/// A recording, and what its frames are given to.
pub fn channel() -> (mpsc::Sender<Vec<u8>>, Recording) {
    let (sender, frames) = mpsc::channel(MAX_UNSENT);
    (sender, Recording { frames, behind: Rc::default() })
}

/// Films the screen for one who watches, until the recording is dropped or the device goes.
pub fn record(options: RecordOptions) -> Recording {
    let RecordOptions { adb, env, serial, size, bit_rate, limit } = options;
    let mut command = Command::new(adb);
    command.args(["-s", &serial, "exec-out", "screenrecord", "--output-format=h264", "--time-limit", &limit.to_string(), "--bit-rate", &bit_rate.to_string()]);
    if let Some((width, height)) = size {
        command.args(["--size", &format!("{width}x{height}")]);
    }
    command.arg("-").env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let (sender, recording) = channel();
    let behind = recording.behind.clone();
    spawn_local(async move {
        let Ok(mut child) = command.spawn() else { return };
        let Some(mut stdout) = child.stdout.take() else { return };
        let (mut reader, mut piece) = (VideoReader::default(), vec![0; 64 * 1024]);
        let mut still = false;
        loop {
            let found = tokio::select! {
                () = sender.closed() => break,
                read = stdout.read(&mut piece) => {
                    let Ok(read @ 1..) = read else { break };
                    still = false;
                    let Ok(found) = reader.read(&piece[..read]) else { break };
                    found
                }
                () = tokio::time::sleep(STILL), if !still => {
                    still = true;
                    reader.end().into_iter().collect()
                }
            };
            // a frame is told from the one before: none can be left out, so it starts again once the page has caught up
            if found.into_iter().any(|frame| sender.try_send(frame).is_err()) {
                behind.set(!sender.is_closed());
                break;
            }
        }
    });
    recording
}

/// A size the encoder takes, the shape kept: fewer pixels each way for the light picture.
pub fn light_size(width: f64, height: f64, widest: f64) -> (u32, u32) {
    let scale = (widest / width.min(height)).min(1.0);
    let even = |side: f64| ((side * scale / 16.0).round() * 16.0) as u32;
    (even(width), even(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: [u8; 5] = [0x67, 0x64, 0, 0x28, 1];
    const PPS: [u8; 3] = [0x68, 0xee, 2];
    const WHOLE: [u8; 4] = [0x65, 9, 9, 9];
    const SLICE: [u8; 3] = [0x41, 7, 7];

    fn stream() -> Vec<u8> {
        [&[0, 0, 0, 1][..], &SPS, &[0, 0, 0, 1], &PPS, &[0, 0, 0, 1], &WHOLE, &[0, 0, 1], &SLICE].concat()
    }

    fn tags(envelopes: &[Vec<u8>]) -> Vec<u8> {
        envelopes.iter().map(|each| each[4]).collect()
    }

    #[test]
    fn is_given_frame_by_frame_in_pieces_of_any_size_the_last_one_once_nothing_more_comes() {
        for size in [1, 2, 3, 5, 100] {
            let mut reader = VideoReader::default();
            let mut found = Vec::new();
            for piece in stream().chunks(size) {
                found.extend(reader.read(piece).unwrap());
            }
            assert_eq!(tags(&found), [1, 2], "by {size}");
            found.extend(reader.end());
            assert_eq!(tags(&found), [1, 2, 3]);
            assert_eq!(u32::from_be_bytes(found[0][..4].try_into().unwrap()) as usize, found[0].len() - 4);
            assert_eq!(found[0][5..], description(&SPS, &PPS));
            assert_eq!(found[1][5..], [&[0, 0, 0, 4][..], &WHOLE].concat(), "its length, then itself");
            let after = reader.read(&[&[0, 0, 1][..], &SLICE, &[0, 0, 1]].concat()).unwrap();
            assert_eq!((tags(&after), after[0].len()), (vec![3], 5 + 4 + SLICE.len()), "and goes on after");
        }
    }

    #[test]
    fn starts_again_rather_than_show_a_frame_that_came_in_two_parts() {
        let mut reader = VideoReader::default();
        reader.read(&stream()).unwrap();
        reader.end();
        assert!(reader.read(&[5, 5, 5, 5]).unwrap_err().contains("two parts"));
    }

    #[test]
    fn is_lighter_in_a_size_its_encoder_takes() {
        assert_eq!(light_size(1080.0, 2400.0, 540.0), (544, 1200));
        assert_eq!(light_size(320.0, 640.0, 540.0), (320, 640));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn films_by_adb_until_nobody_reads_and_ends_with_it() {
        use std::os::unix::fs::PermissionsExt;
        use std::time::Duration;

        // an `adb` that writes a stream, then stays as a still screen does
        let folder = tempfile::tempdir().unwrap();
        let (adb, asked, gone) = (folder.path().join("adb"), folder.path().join("asked"), folder.path().join("gone"));
        let bytes: String = stream().iter().map(|byte| format!("\\{byte:03o}")).collect();
        std::fs::write(&adb, format!("#!/bin/sh\necho \"$@ $SECRET\" > '{}'\necho $$ > '{}'\nprintf '{bytes}'\nexec sleep 60\n", asked.display(), gone.display())).unwrap();
        std::fs::set_permissions(&adb, std::fs::Permissions::from_mode(0o700)).unwrap();
        tokio::task::LocalSet::new()
            .run_until(async {
                let options = RecordOptions { adb, env: Default::default(), serial: "emulator-5554".to_owned(), size: Some((544, 1200)), bit_rate: 2_000_000, limit: 180 };
                let mut recording = record(options);
                let mut found = Vec::new();
                while found.len() < 3 {
                    found.push(tokio::time::timeout(Duration::from_secs(10), recording.frames.recv()).await.unwrap().unwrap());
                }
                assert_eq!(tags(&found), [1, 2, 3], "the last frame of a still screen too");
                assert_eq!(
                    std::fs::read_to_string(&asked).unwrap(),
                    "-s emulator-5554 exec-out screenrecord --output-format=h264 --time-limit 180 --bit-rate 2000000 --size 544x1200 - \n"
                );
                let pid: i32 = std::fs::read_to_string(&gone).unwrap().trim().parse().unwrap();
                drop(recording);
                // SAFETY: signal 0 only asks whether the process is there
                let alive = || unsafe { libc::kill(pid, 0) } == 0;
                for _ in 0..500 {
                    if !alive() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                assert!(!alive(), "nobody reads: nothing films");
            })
            .await;
    }
}
