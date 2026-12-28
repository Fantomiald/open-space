//! Keeps a Mac awake with its lid closed while a session works. Only root may turn that sleep off (pmset disablesleep),
//! so the user types their password once, in macOS's own dialog: it writes a sudo rule for these exact commands and
//! nothing else, removed with the setting. A small process of its own holds it, and gives the sleep back whatever ends
//! Snowkite.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;

use fancy_regex::Regex;
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::Mutex;
use tokio::task::spawn_local;

const RULE_FILE: &str = "/private/etc/sudoers.d/snowkite-lid";
const PMSET: &str = "/usr/bin/pmset";
const LOW_BATTERY: u32 = 20;
const LOOK_EVERY_MS: f64 = 60_000.0;
const ASK: &str = "on run argv\ndo shell script (item 1 of argv) with prompt (item 2 of argv) with administrator privileges\nend run";

fn sleep_off(off: bool) -> String {
    format!("{PMSET} -a disablesleep {}", u8::from(off))
}

pub fn lid_rule(uid: u32) -> String {
    format!("#{uid} ALL=(root) NOPASSWD: {}, {}, /bin/rm -f {RULE_FILE}", sleep_off(true), sleep_off(false))
}

fn install(rule: &str) -> String {
    format!(
        "/bin/mkdir -p /private/etc/sudoers.d && t=$(/usr/bin/mktemp) && printf '%s\\n' '{rule}' > \"$t\" && /usr/sbin/visudo -cf \"$t\" && /usr/bin/install -o root -g wheel -m 0440 \"$t\" {RULE_FILE}; s=$?; /bin/rm -f \"$t\"; exit $s"
    )
}

/// Lasts as long as its input stays open: until the hold is released, or the end of Snowkite however it comes.
fn hold_script(sudo: &str) -> String {
    format!("trap '' HUP INT TERM; {sudo} {} || {{ rm -f \"$1\"; exit 1; }}; cat > /dev/null; {sudo} {} && rm -f \"$1\"", sleep_off(true), sleep_off(false))
}

pub trait Hold {
    /// It ended on its own.
    fn over(&mut self) -> bool;
    /// Gives the sleep back, and waits for it.
    fn release(self: Box<Self>) -> LocalBoxFuture<'static, ()>;
}

pub trait LidSystem {
    fn allowed(&self) -> bool;
    fn ask(&self, prompt: String) -> LocalBoxFuture<'static, bool>;
    fn forget(&self) -> LocalBoxFuture<'static, ()>;
    /// gives back a sleep that a power cut left off
    fn recover(&self) -> LocalBoxFuture<'static, ()>;
    fn hold(&self) -> Option<Box<dyn Hold>>;
    /// `pmset -g` and `pmset -g batt`
    fn read(&self) -> LocalBoxFuture<'static, (String, String)>;
}

struct Held {
    child: Child,
    input: Option<ChildStdin>,
}

impl Hold for Held {
    fn over(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    fn release(mut self: Box<Self>) -> LocalBoxFuture<'static, ()> {
        self.input = None;
        async move {
            let _ = self.child.wait().await;
        }
        .boxed_local()
    }
}

/// `mark`: written while the sleep is held, so that a power cut is made up for at the next start.
fn start_hold(mark: &Path, sudo: &str) -> Option<Held> {
    fs::write(mark, "").ok()?;
    let mut command = Command::new("/bin/sh");
    command.args(["-c", &hold_script(sudo), "snowkite-lid"]).arg(mark).env_clear().env("PATH", "/usr/bin:/bin");
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command.spawn().ok()?;
    let input = child.stdin.take();
    Some(Held { child, input })
}

/// What the program printed, when it ended well.
async fn said(program: &str, args: Vec<String>) -> Option<String> {
    let output = Command::new(program).args(args).stdin(Stdio::null()).output().await.ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// macOS's own commands.
pub struct MacLid {
    mark: PathBuf,
}

impl MacLid {
    pub fn new(data: &Path) -> Self {
        Self { mark: data.join("lid-held") }
    }
}

impl LidSystem for MacLid {
    fn allowed(&self) -> bool {
        Path::new(RULE_FILE).exists()
    }

    fn ask(&self, prompt: String) -> LocalBoxFuture<'static, bool> {
        #[cfg(unix)]
        // SAFETY: getuid only reads
        let uid = unsafe { libc::getuid() };
        #[cfg(not(unix))]
        let uid = 0;
        let args = ["-e", ASK, &install(&lid_rule(uid)), &prompt].map(str::to_owned).to_vec();
        async move { said("/usr/bin/osascript", args).await.is_some() }.boxed_local()
    }

    fn forget(&self) -> LocalBoxFuture<'static, ()> {
        let allowed = self.allowed();
        async move {
            if allowed {
                said("/usr/bin/sudo", ["-n", "/bin/rm", "-f", RULE_FILE].map(str::to_owned).to_vec()).await;
            }
        }
        .boxed_local()
    }

    fn recover(&self) -> LocalBoxFuture<'static, ()> {
        let (mark, allowed) = (self.mark.clone(), self.allowed());
        async move {
            if mark.exists() && allowed && said("/usr/bin/sudo", ["-n", PMSET, "-a", "disablesleep", "0"].map(str::to_owned).to_vec()).await.is_some() {
                let _ = fs::remove_file(mark);
            }
        }
        .boxed_local()
    }

    fn hold(&self) -> Option<Box<dyn Hold>> {
        Some(Box::new(start_hold(&self.mark, "/usr/bin/sudo -n")?))
    }

    fn read(&self) -> LocalBoxFuture<'static, (String, String)> {
        async {
            let power = said(PMSET, vec!["-g".to_owned()]).await.unwrap_or_default();
            let battery = said(PMSET, vec!["-g".to_owned(), "batt".to_owned()]).await.unwrap_or_default();
            (power, battery)
        }
        .boxed_local()
    }
}

pub fn sleep_is_off(power: &str) -> bool {
    Regex::new(r"(?m)^\s*SleepDisabled\s+1\b").expect("a fixed pattern").is_match(power).unwrap_or(false)
}

pub fn battery_is_low(battery: &str) -> bool {
    let percent = Regex::new(r"(\d+)%").expect("a fixed pattern");
    let left = percent.captures(battery).ok().flatten().and_then(|found| found.get(1)?.as_str().parse::<u32>().ok());
    battery.contains("'Battery Power'") && left.unwrap_or(100) < LOW_BATTERY
}

pub struct Lid {
    system: Option<Box<dyn LidSystem>>,
    now: Box<dyn Fn() -> f64>,
    /// what is held, one change at a time
    held: Rc<Mutex<Option<Box<dyn Hold>>>>,
    looked_at: Cell<f64>,
    wanted: Cell<bool>,
    me: RefCell<std::rc::Weak<Lid>>,
}

impl Lid {
    /// Inside the server's LocalSet: what a power cut left is given back before anything else.
    pub fn new(system: Option<Box<dyn LidSystem>>, now: Box<dyn Fn() -> f64>) -> Rc<Self> {
        let held: Rc<Mutex<Option<Box<dyn Hold>>>> = Rc::default();
        if let Some(recovering) = system.as_ref().map(|system| system.recover()) {
            // spawned first, so it takes the first turn: the lock is fair, and so is the order of the tasks
            let first = held.clone();
            spawn_local(async move {
                let _turn = first.lock().await;
                recovering.await;
            });
        }
        let lid = Rc::new(Self { system, now, held, looked_at: Cell::new(f64::NEG_INFINITY), wanted: Cell::new(false), me: RefCell::default() });
        *lid.me.borrow_mut() = Rc::downgrade(&lid);
        lid
    }

    /// Whether the user let Snowkite do it: asks for their password when not yet.
    pub async fn allow(&self, prompt: &str) -> bool {
        let Some(system) = &self.system else { return false };
        system.allowed() || system.ask(prompt.to_owned()).await
    }

    pub async fn forget(&self) {
        self.keep(false).await;
        if let Some(system) = &self.system {
            system.forget().await;
        }
    }

    /// Called again and again: looks at the battery and at who else holds the sleep once a minute. The change starts at
    /// once, whether it is awaited or not.
    pub fn keep(&self, on: bool) -> LocalBoxFuture<'static, ()> {
        let same = on == self.wanted.get() && (!on || (self.now)() - self.looked_at.get() < LOOK_EVERY_MS);
        let Some(lid) = self.me.borrow().upgrade().filter(|_| self.system.is_some() && !same) else {
            let held = self.held.clone();
            return async move { drop(held.lock().await) }.boxed_local();
        };
        self.wanted.set(on);
        self.looked_at.set((self.now)());
        let settled = spawn_local(async move { lid.settle().await });
        async move {
            let _ = settled.await;
        }
        .boxed_local()
    }

    async fn settle(&self) {
        let Some(system) = &self.system else { return };
        let mut held = self.held.lock().await;
        if held.as_mut().is_some_and(|hold| hold.over()) {
            *held = None;
        }
        if self.wanted.get() && system.allowed() {
            let (power, battery) = system.read().await;
            if self.wanted.get() && !battery_is_low(&battery) {
                // off already: held here, or by another app whose hold is left alone
                if sleep_is_off(&power) {
                    return;
                }
                if let Some(hold) = held.take() {
                    hold.release().await;
                }
                *held = system.hold();
                return;
            }
        }
        if let Some(hold) = held.take() {
            hold.release().await;
        }
    }
}

#[cfg(test)]
mod tests;
