//! The film of a simulator's screen, made by simctl: an MP4 of the device upright, turned for the player when the device
//! was.

use std::fs::OpenOptions;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{mpsc, oneshot};
use tokio::task::spawn_local;

const START: Duration = Duration::from_secs(15);
const KILL: Duration = Duration::from_secs(10);
/// the largest header of a film read in memory: a film of ten minutes has a few hundred kilobytes
const MAX_HEADER: u64 = 32 * 1024 * 1024;

/// A film being made.
pub struct Film {
    /// once the first picture is in it; Err when it does not start
    pub started: LocalBoxFuture<'static, Result<(), String>>,
    /// once simctl is over, asked or not: whether the file is whole
    pub ended: LocalBoxFuture<'static, bool>,
    /// asks for its end, once however many times it is called
    pub stop: Box<dyn Fn()>,
}

/// SIGINT: simctl finishes the file on it.
#[cfg(unix)]
fn interrupt(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|pid| i32::try_from(pid).ok()) {
        // SAFETY: a signal to a child not yet waited for
        unsafe { libc::kill(pid, libc::SIGINT) };
    }
}

/// simctl is a Mac's: elsewhere no film is made.
#[cfg(not(unix))]
fn interrupt(_pid: Option<u32>) {}

pub fn film_screen(udid: &str, file: &Path, display: Option<&str>) -> Film {
    let mut command = Command::new("/usr/bin/xcrun");
    command.args(["simctl", "io", udid, "recordVideo", "--codec=h264", "--force"]).args(display.map(|display| format!("--display={display}"))).arg(file);
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    let (started, start) = oneshot::channel();
    let (ended, end) = oneshot::channel();
    let (stop, mut stopping) = mpsc::unbounded_channel::<()>();
    spawn_local(async move {
        let mut started = Some(started);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                if let Some(started) = started {
                    let _ = started.send(Err(error.to_string()));
                }
                let _ = ended.send(false);
                return;
            }
        };
        let mut stderr = child.stderr.take();
        let (mut said, mut piece) = (String::new(), [0; 1024]);
        let late = tokio::time::sleep(START);
        let kill = tokio::time::sleep(KILL);
        tokio::pin!(late, kill);
        let (mut asked, mut heard) = (false, true);
        let status = loop {
            tokio::select! {
                read = async { match stderr.as_mut() { Some(stderr) => stderr.read(&mut piece).await, None => Ok(0) } }, if heard => match read {
                    Ok(read) if read > 0 => {
                        said.push_str(&String::from_utf8_lossy(&piece[..read]));
                        if said.contains("Recording started") && let Some(started) = started.take() {
                            let _ = started.send(Ok(()));
                        }
                        // its end is what tells why it did not start
                        let cut = said.len().saturating_sub(2000);
                        said.drain(..(cut..said.len()).find(|at| said.is_char_boundary(*at)).unwrap_or(0));
                    }
                    _ => heard = false,
                },
                _ = stopping.recv(), if !asked => {
                    asked = true;
                    kill.as_mut().reset(tokio::time::Instant::now() + KILL);
                    interrupt(child.id());
                }
                () = &mut kill, if asked => { let _ = child.start_kill(); }
                () = &mut late, if started.is_some() => {
                    let _ = child.start_kill();
                    if let Some(started) = started.take() {
                        let _ = started.send(Err("simctl recordVideo did not start".to_owned()));
                    }
                }
                status = child.wait() => break status,
            }
        };
        if let Some(started) = started {
            let why = said.trim();
            let _ = started.send(Err(if why.is_empty() { "simctl recordVideo".to_owned() } else { why.to_owned() }));
        }
        let _ = ended.send(status.is_ok_and(|status| status.success()));
    });
    Film {
        started: async move { start.await.unwrap_or_else(|_| Err("simctl recordVideo".to_owned())) }.boxed_local(),
        ended: async move { end.await.unwrap_or(false) }.boxed_local(),
        stop: Box::new(move || {
            // one already over has nothing to stop
            let _ = stop.send(());
        }),
    }
}

/// Turns the header of an MP4 a quarter clockwise by its track's matrix alone, which every player follows: no picture is
/// made again. The bytes are changed in place; false when they hold no video track of a known form.
pub fn turn_film(header: &mut [u8]) -> bool {
    let tracks: Vec<usize> = header.windows(4).enumerate().filter(|(_, found)| *found == b"tkhd").map(|(at, _)| at).collect();
    for at in tracks {
        let matrix = at + 4 + if header.get(at + 4) == Some(&1) { 52 } else { 40 };
        if matrix + 44 > header.len() {
            return false;
        }
        let word = |place: usize| u32::from_be_bytes([header[place], header[place + 1], header[place + 2], header[place + 3]]);
        let height = word(matrix + 40);
        if height == 0 || word(matrix) != 0x10000 {
            continue;
        }
        let turned: [u32; 9] = [0, 0x10000, 0, 0x10000_u32.wrapping_neg(), 0, 0, height, 0, 0x4000_0000];
        for (place, value) in turned.into_iter().enumerate() {
            header[matrix + place * 4..matrix + place * 4 + 4].copy_from_slice(&value.to_be_bytes());
        }
        return true;
    }
    false
}

/// The same on a file, whose header (moov) alone is read, wherever it is among its pictures.
pub fn turn_file(file: &Path) -> io::Result<bool> {
    let mut film = OpenOptions::new().read(true).write(true).open(file)?;
    let size = film.metadata()?.len();
    let mut at = 0;
    while at + 8 <= size {
        let mut start = [0; 16];
        film.seek(SeekFrom::Start(at))?;
        let read = film.read(&mut start)?;
        let short = u32::from_be_bytes([start[0], start[1], start[2], start[3]]);
        let length = match short {
            1 if read == 16 => u64::from_be_bytes([start[8], start[9], start[10], start[11], start[12], start[13], start[14], start[15]]),
            0 => size - at,
            short => short.into(),
        };
        if length < 8 {
            return Ok(false);
        }
        if &start[4..8] == b"moov" {
            if length > MAX_HEADER.min(size - at) {
                return Ok(false);
            }
            let mut header = vec![0; usize::try_from(length).map_err(io::Error::other)?];
            film.seek(SeekFrom::Start(at))?;
            film.read_exact(&mut header)?;
            if !turn_film(&mut header) {
                return Ok(false);
            }
            film.seek(SeekFrom::Start(at))?;
            film.write_all(&header)?;
            return Ok(true);
        }
        at = at.saturating_add(length);
    }
    Ok(false)
}
