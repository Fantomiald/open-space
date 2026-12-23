//! Voice messages: ffmpeg makes a WAV of one, yap says what it hears.

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    rc::Rc,
    time::Duration,
};

use futures_util::future::LocalBoxFuture;
use shared::lists::js::squeeze;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
};

use crate::base::environment::DELIMITER;

pub const VOICE_TOOLS: [&str; 2] = ["ffmpeg", "yap"];

#[derive(Debug, Clone, PartialEq)]
pub enum VoiceError {
    /// the tools missing
    Unavailable(Vec<&'static str>),
    Failed(String),
}

impl std::fmt::Display for VoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(missing) => write!(f, "missing: {}", missing.join(", ")),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for VoiceError {}

const CONVERT: Duration = Duration::from_secs(60);
const TRANSCRIBE: Duration = Duration::from_secs(180);
/// The most a tool may write: more than a voice message can say.
const MOST_OUTPUT: u64 = 4 * 1024 * 1024;
const EXTRA_FOLDERS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

#[cfg(unix)]
fn executable(file: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(name) = std::ffi::CString::new(file.as_os_str().as_bytes()) else { return false };
    // SAFETY: a NUL terminated string that lives through the call
    unsafe { libc::access(name.as_ptr(), libc::X_OK) == 0 }
}

/// Windows has no executable bit: what Node asked there is whether the file is there.
#[cfg(windows)]
fn executable(file: &Path) -> bool {
    file.exists()
}

/// Where a tool is: on `search_path`, else where Homebrew puts it, which an app started from the Finder has not on its PATH.
pub fn find_binary(name: &str, search_path: &str) -> Option<PathBuf> {
    let folders = search_path.split(DELIMITER).filter(|folder| !folder.is_empty()).chain(EXTRA_FOLDERS);
    folders.map(|folder| Path::new(folder).join(name)).find(|file| executable(file))
}

/// The bytes of a recording and its locale, to what is said in it.
pub type Transcriber = Rc<dyn Fn(Vec<u8>, String) -> LocalBoxFuture<'static, Result<String, VoiceError>>>;

/// `find`: where a tool is, looked for again at each recording.
pub fn create_transcriber(find: impl Fn(&str) -> Option<PathBuf> + 'static) -> Transcriber {
    Rc::new(move |bytes, locale| {
        let [ffmpeg, yap] = VOICE_TOOLS.map(&find);
        Box::pin(transcribe(ffmpeg, yap, bytes, locale))
    })
}

async fn transcribe(ffmpeg: Option<PathBuf>, yap: Option<PathBuf>, bytes: Vec<u8>, locale: String) -> Result<String, VoiceError> {
    let (Some(ffmpeg), Some(yap)) = (&ffmpeg, &yap) else {
        let missing = VOICE_TOOLS.into_iter().zip([&ffmpeg, &yap]).filter(|(_, found)| found.is_none()).map(|(tool, _)| tool).collect();
        return Err(VoiceError::Unavailable(missing));
    };
    // removed when dropped, a transcription given up half way included
    let mut builder = tempfile::Builder::new();
    builder.prefix("open-space-voice-");
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let folder = builder.tempdir().map_err(failed)?;
    let ogg = folder.path().join("voice.ogg");
    let wav = folder.path().join("voice.wav");
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&ogg).await.map_err(failed)?;
    file.write_all(&bytes).await.map_err(failed)?;
    file.flush().await.map_err(failed)?;
    drop(file);
    let mut convert = Command::new(ffmpeg);
    convert.args(["-hide_banner", "-loglevel", "error", "-y", "-i"]).arg(&ogg).args(["-ac", "1", "-ar", "16000"]).arg(&wav);
    run("ffmpeg", convert, CONVERT).await?;
    let mut hear = Command::new(yap);
    hear.args(["transcribe", "--locale", &locale]).arg(&wav);
    let said = run("yap", hear, TRANSCRIBE).await?;
    Ok(squeeze(&String::from_utf8_lossy(&said)))
}

fn failed(error: std::io::Error) -> VoiceError {
    VoiceError::Failed(error.to_string())
}

async fn bounded(pipe: Option<impl AsyncRead + Unpin>) -> std::io::Result<Vec<u8>> {
    let mut read = Vec::new();
    if let Some(pipe) = pipe {
        pipe.take(MOST_OUTPUT + 1).read_to_end(&mut read).await?;
    }
    if read.len() as u64 > MOST_OUTPUT {
        return Err(std::io::Error::other("it wrote too much"));
    }
    Ok(read)
}

/// What the tool wrote. It is killed when it takes too long, or when the transcription is given up.
async fn run(tool: &str, mut command: Command, limit: Duration) -> Result<Vec<u8>, VoiceError> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    let why = |why: String| VoiceError::Failed(format!("{tool}: {why}"));
    let mut child = command.spawn().map_err(|error| why(error.to_string()))?;
    let (out, err) = (child.stdout.take(), child.stderr.take());
    let ended = tokio::time::timeout(limit, async { tokio::try_join!(bounded(out), bounded(err), child.wait()) }).await;
    let (out, err, status) = ended.map_err(|_| why("took too long".to_owned()))?.map_err(|error| why(error.to_string()))?;
    if !status.success() {
        return Err(why(format!("{status}: {}", String::from_utf8_lossy(&err).trim())));
    }
    Ok(out)
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn script(folder: &Path, name: &str, body: &str) -> PathBuf {
        let file = folder.join(name);
        std::fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    /// finds a tool on the PATH, and says when it is nowhere
    #[test]
    fn finds_a_tool_on_the_path() {
        let base = tempfile::tempdir().unwrap();
        let ffmpeg = script(base.path(), "ffmpeg", "exit 0");
        assert_eq!(find_binary("ffmpeg", base.path().to_str().unwrap()), Some(ffmpeg));
        assert_eq!(find_binary("no-such-tool-here", base.path().to_str().unwrap()), None);
    }

    /// names the tools missing
    #[tokio::test]
    async fn names_the_tools_missing() {
        let transcribe = create_transcriber(|name| (name == "ffmpeg").then(|| "/bin/echo".into()));
        assert_eq!(transcribe(b"ogg".to_vec(), "fr-FR".into()).await, Err(VoiceError::Unavailable(vec!["yap"])));
        let none = create_transcriber(|_| None);
        let error = none(Vec::new(), "fr-FR".into()).await.unwrap_err();
        assert_eq!(error.to_string(), "missing: ffmpeg, yap");
    }

    /// converts the voice to a WAV, then gives what yap heard on one line
    #[tokio::test]
    async fn converts_the_voice_then_gives_what_yap_heard() {
        let base = tempfile::tempdir().unwrap();
        let ffmpeg = script(base.path(), "ffmpeg", "for last; do :; done; cp \"$6\" \"$last\"");
        let yap = script(base.path(), "yap", "echo \"$1 $2 $3\"; echo \"  bonjour   JD  \"; test -s \"$4\"");
        let transcribe = create_transcriber(move |name| Some(if name == "ffmpeg" { ffmpeg.clone() } else { yap.clone() }));
        assert_eq!(transcribe(b"ogg bytes".to_vec(), "fr-FR".into()).await, Ok("transcribe --locale fr-FR bonjour JD".to_owned()));
    }

    #[tokio::test]
    async fn leaves_no_recording_behind_and_says_why_a_tool_failed() {
        let base = tempfile::tempdir().unwrap();
        let seen = base.path().join("seen");
        // the folder of the recording, its mode and the recording's
        let ffmpeg = script(base.path(), "ffmpeg", &format!("echo \"$6\" > {0}; ls -ld \"$(dirname \"$6\")\" \"$6\" >> {0}; echo 'no such codec' >&2; exit 1", seen.display()));
        let transcribe = create_transcriber(move |_| Some(ffmpeg.clone()));
        let Err(VoiceError::Failed(why)) = transcribe(b"ogg".to_vec(), "fr-FR".into()).await else { panic!("a failed tool") };
        assert!(why.contains("no such codec"), "{why}");
        let seen = std::fs::read_to_string(seen).unwrap();
        let mut lines = seen.lines();
        assert!(!Path::new(lines.next().unwrap()).parent().unwrap().exists(), "the folder is left");
        assert!(lines.next().unwrap().starts_with("drwx------"), "{seen}");
        assert!(lines.next().unwrap().starts_with("-rw-------"), "{seen}");
    }

    /// Waits for the tool to say its pid, then gives it.
    async fn started(pid: &Path) -> i32 {
        loop {
            if let Some(pid) = std::fs::read_to_string(pid).ok().and_then(|said| said.trim().parse().ok()) {
                return pid;
            }
            tokio::task::yield_now().await;
        }
    }

    async fn ends(pid: i32) {
        // SAFETY: signal 0 only asks whether the process is there
        while unsafe { libc::kill(pid, 0) } == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn kills_a_tool_that_takes_too_long_or_whose_transcription_is_given_up() {
        let base = tempfile::tempdir().unwrap();
        let pid = base.path().join("pid");
        let ffmpeg = script(base.path(), "ffmpeg", &format!("echo $$ > {}; exec sleep 600", pid.display()));
        let transcribe = create_transcriber(move |_| Some(ffmpeg.clone()));
        let (said, child) = tokio::join!(transcribe(b"ogg".to_vec(), "fr-FR".into()), async {
            let child = started(&pid).await;
            tokio::time::pause();
            child
        });
        assert_eq!(said, Err(VoiceError::Failed("ffmpeg: took too long".to_owned())));
        tokio::time::resume();
        tokio::time::timeout(Duration::from_secs(10), ends(child)).await.expect("still running after its time");
        std::fs::remove_file(&pid).unwrap();
        let child = tokio::select! {
            said = transcribe(b"ogg".to_vec(), "fr-FR".into()) => panic!("heard: {said:?}"),
            child = started(&pid) => child,
        };
        tokio::time::timeout(Duration::from_secs(10), ends(child)).await.expect("still running once given up");
    }
}
