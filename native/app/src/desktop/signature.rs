//! macOS: whether the server that runs is the program this app was signed with, asked before the app opens a value of the
//! keys vault for it. The Keychain gives its key to the signed app alone; this keeps the app from handing the values on to
//! a program put in the server's place. An app signed by a team also wants the program signed by that team; with an ad hoc
//! signature there is no team, and the program is only compared with the file the app was sealed with.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// A `codesign` that has not answered by then agrees to nothing.
const PATIENCE: Duration = Duration::from_secs(60);

/// `bundle` is whole, `pid` runs the very file `program`, and by the app's team when it has one.
pub fn sealed_program(bundle: &Path, program: &Path, pid: u32) -> bool {
    checked(codesign, bundle, program, pid)
}

/// What `codesign` says of `args`: whether it agreed, and its words.
fn codesign(args: &[&OsStr]) -> (bool, String) {
    // from /, where nobody can leave a file named like a process id
    let spawned = Command::new("/usr/bin/codesign").args(args).current_dir("/").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let Ok(mut child) = spawned else { return (false, String::new()) };
    let deadline = Instant::now() + PATIENCE;
    // what it says is short: it never fills the pipe
    while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    // refused once it has ended by itself
    let _ = child.kill();
    match child.wait_with_output() {
        Ok(out) => (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))),
        Err(_) => (false, String::new()),
    }
}

fn checked(run: impl Fn(&[&OsStr]) -> (bool, String), bundle: &Path, program: &Path, pid: u32) -> bool {
    let agrees = |args: &[&OsStr]| run(args).0;
    // the app's files are those it was signed with, the program among them
    if !agrees(&["--verify".as_ref(), bundle.as_os_str()]) {
        return false;
    }
    let pid = pid.to_string();
    let pid: &OsStr = pid.as_ref();
    let field = |of: &OsStr, detail: &str, name: &str| run(&["-d".as_ref(), detail.as_ref(), of]).1.lines().find_map(|line| line.strip_prefix(name).map(str::to_owned));
    // what runs is that very file, not one that stood there while the server was starting
    let running = field(pid, "--verbose=4", "CDHash=");
    if running.is_none() || running != field(program.as_os_str(), "--verbose=4", "CDHash=") || !agrees(&["--verify".as_ref(), pid]) {
        return false;
    }
    // "not set" for an ad hoc signature
    let team =
        field(bundle.as_os_str(), "--verbose=2", "TeamIdentifier=").filter(|team| !team.is_empty() && team.bytes().all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit()));
    team.is_none_or(|team| {
        let wanted = format!("-R=anchor apple generic and certificate leaf[subject.OU] = \"{team}\"");
        agrees(&["--verify".as_ref(), wanted.as_ref(), pid])
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn an_app_signed_by_a_team_asks_the_running_program_to_be_signed_by_the_same_one() {
        let asked: RefCell<Vec<Vec<String>>> = RefCell::default();
        let run = |args: &[&OsStr]| {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
            let said = if args.last().is_some_and(|of| of == "/Acme.app") { "TeamIdentifier=ABCDE12345\n" } else { "CDHash=00ff\n" };
            let ok = !args.iter().any(|arg| arg.starts_with("-R="));
            asked.borrow_mut().push(args);
            (ok, said.to_owned())
        };
        assert!(!checked(run, Path::new("/Acme.app"), Path::new("/Acme.app/p"), 42));
        let wanted = "-R=anchor apple generic and certificate leaf[subject.OU] = \"ABCDE12345\"";
        assert_eq!(asked.borrow().last().unwrap(), &["--verify", wanted, "42"]);
    }

    /// The real codesign, on a made up app of two tiny programs signed ad hoc.
    #[cfg(target_os = "macos")]
    mod made_up {
        use std::path::PathBuf;
        use std::process::Child;

        use super::*;

        struct App {
            folder: PathBuf,
            running: Vec<Child>,
        }

        impl Drop for App {
            fn drop(&mut self) {
                for child in &mut self.running {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                let _ = std::fs::remove_dir_all(&self.folder);
            }
        }

        fn run(program: &str, args: &[&OsStr]) {
            let done = Command::new(program).args(args).output().unwrap();
            assert!(done.status.success(), "{program}: {}", String::from_utf8_lossy(&done.stderr));
        }

        fn sign(file: &Path) {
            run("/usr/bin/codesign", &["--force".as_ref(), "--sign".as_ref(), "-".as_ref(), "--options".as_ref(), "runtime".as_ref(), file.as_os_str()]);
        }

        impl App {
            fn new(name: &str) -> Self {
                let folder = std::env::temp_dir().join(format!("snowkite-signed-{}-{name}", std::process::id()));
                std::fs::create_dir_all(folder.join("Acme.app/Contents/MacOS")).unwrap();
                std::fs::create_dir_all(folder.join("Acme.app/Contents/Resources")).unwrap();
                let app = Self { folder, running: vec![] };
                let info = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict><key>CFBundleExecutable</key><string>Acme</string><key>CFBundleIdentifier</key><string>com.example.acme</string></dict></plist>";
                std::fs::write(app.bundle().join("Contents/Info.plist"), info).unwrap();
                // two programs that wait, which their names make differ
                for name in ["genuine", "other"] {
                    let source = app.folder.join(format!("{name}.c"));
                    std::fs::write(&source, format!("#include <unistd.h>\nconst char *name = \"{name}\";\nint main(void) {{ for (;;) pause(); }}\n")).unwrap();
                    run("/usr/bin/cc", &["-o".as_ref(), app.folder.join(name).as_os_str(), source.as_os_str()]);
                    sign(&app.folder.join(name));
                }
                app.put("genuine");
                std::fs::copy(app.folder.join("genuine"), app.bundle().join("Contents/MacOS/Acme")).unwrap();
                app
            }

            fn bundle(&self) -> PathBuf {
                self.folder.join("Acme.app")
            }

            fn program(&self) -> PathBuf {
                self.bundle().join("Contents/Resources/snowkite-server")
            }

            /// A new file, as a replacement makes one: writing over a signed program leaves the kernel's old view of it.
            fn put(&self, name: &str) {
                let _ = std::fs::remove_file(self.program());
                std::fs::copy(self.folder.join(name), self.program()).unwrap();
            }

            fn start(&mut self) -> u32 {
                self.running.push(Command::new(self.program()).spawn().unwrap());
                std::thread::sleep(Duration::from_millis(100));
                self.running.last().unwrap().id()
            }

            fn allows(&self, pid: u32) -> bool {
                sealed_program(&self.bundle(), &self.program(), pid)
            }
        }

        #[test]
        fn the_program_the_app_was_signed_with_is_given_keys() {
            let mut app = App::new("genuine");
            sign(&app.bundle());
            let pid = app.start();
            assert!(app.allows(pid));
        }

        #[test]
        fn a_program_put_in_its_place_is_not() {
            let mut app = App::new("other");
            sign(&app.bundle());
            app.put("other");
            let pid = app.start();
            assert!(!app.allows(pid));
        }

        #[test]
        fn nor_is_one_that_was_run_and_then_replaced_by_the_right_file_again() {
            let mut app = App::new("swapped-back");
            sign(&app.bundle());
            app.put("other");
            let pid = app.start();
            app.put("genuine");
            assert!(!app.allows(pid));
        }

        #[test]
        fn nor_is_the_right_one_once_another_file_has_taken_its_place_on_disk() {
            let mut app = App::new("swapped");
            sign(&app.bundle());
            let pid = app.start();
            app.put("other");
            assert!(!app.allows(pid));
        }

        #[test]
        fn an_app_that_was_never_signed_gives_no_key() {
            let mut app = App::new("unsigned");
            let pid = app.start();
            assert!(!app.allows(pid));
        }
    }
}
