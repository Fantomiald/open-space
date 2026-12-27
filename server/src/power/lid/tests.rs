#[cfg(unix)]
use std::time::Duration;

use super::*;
use crate::sessions::session::core::tests::local;

const ON_POWER: &str = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t12%; charging;";

fn on_battery(percent: u32) -> String {
    format!("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t{percent}%; discharging;")
}

#[derive(Default)]
struct Mac {
    off: Cell<bool>,
    allowed: Cell<bool>,
    refuses: Cell<bool>,
    battery: RefCell<String>,
    holds: Cell<u32>,
    releases: Cell<u32>,
    forgotten: Cell<u32>,
    now: Cell<f64>,
}

struct Fake(Rc<Mac>);

struct FakeHold(Rc<Mac>);

impl Hold for FakeHold {
    fn over(&mut self) -> bool {
        false
    }
    fn release(self: Box<Self>) -> LocalBoxFuture<'static, ()> {
        self.0.releases.set(self.0.releases.get() + 1);
        self.0.off.set(false);
        async {}.boxed_local()
    }
}

impl LidSystem for Fake {
    fn allowed(&self) -> bool {
        self.0.allowed.get()
    }
    fn ask(&self, _prompt: String) -> LocalBoxFuture<'static, bool> {
        let mac = self.0.clone();
        async move {
            mac.allowed.set(!mac.refuses.get());
            mac.allowed.get()
        }
        .boxed_local()
    }
    fn forget(&self) -> LocalBoxFuture<'static, ()> {
        let mac = self.0.clone();
        async move {
            assert!(!mac.off.get(), "given back before the rule goes");
            mac.forgotten.set(mac.forgotten.get() + 1);
        }
        .boxed_local()
    }
    fn recover(&self) -> LocalBoxFuture<'static, ()> {
        async {}.boxed_local()
    }
    fn hold(&self) -> Option<Box<dyn Hold>> {
        self.0.holds.set(self.0.holds.get() + 1);
        self.0.off.set(true);
        Some(Box::new(FakeHold(self.0.clone())))
    }
    fn read(&self) -> LocalBoxFuture<'static, (String, String)> {
        let power = format!(" SleepDisabled\t\t{}\n sleep 1", u8::from(self.0.off.get()));
        let battery = self.0.battery.borrow().clone();
        async move { (power, battery) }.boxed_local()
    }
}

fn fake_mac() -> (Rc<Mac>, Rc<Lid>) {
    let mac = Rc::new(Mac { allowed: Cell::new(true), battery: RefCell::new(ON_POWER.to_owned()), ..Mac::default() });
    let clock = mac.clone();
    let lid = Lid::new(Some(Box::new(Fake(mac.clone()))), Box::new(move || clock.now.get()));
    (mac, lid)
}

fn later(mac: &Mac) {
    mac.now.set(mac.now.get() + 60_000.0);
}

#[tokio::test]
async fn holds_the_sleep_once_while_a_session_works_and_gives_it_back() {
    local(async {
        let (mac, lid) = fake_mac();
        lid.keep(true).await;
        lid.keep(true).await;
        later(&mac);
        lid.keep(true).await;
        assert_eq!((mac.holds.get(), mac.off.get()), (1, true));
        lid.keep(false).await;
        assert_eq!((mac.releases.get(), mac.off.get()), (1, false));
    })
    .await;
}

#[tokio::test]
async fn leaves_alone_a_sleep_another_app_holds_and_takes_over_once_that_one_lets_go() {
    local(async {
        let (mac, lid) = fake_mac();
        mac.off.set(true);
        lid.keep(true).await;
        lid.keep(false).await;
        assert_eq!((mac.holds.get(), mac.releases.get(), mac.off.get()), (0, 0, true));
        lid.keep(true).await;
        mac.off.set(false);
        later(&mac);
        lid.keep(true).await;
        assert_eq!(mac.holds.get(), 1);
    })
    .await;
}

#[tokio::test]
async fn lets_the_computer_sleep_on_a_low_battery() {
    local(async {
        let (mac, lid) = fake_mac();
        *mac.battery.borrow_mut() = on_battery(50);
        lid.keep(true).await;
        assert!(mac.off.get());
        *mac.battery.borrow_mut() = on_battery(19);
        later(&mac);
        lid.keep(true).await;
        assert!(!mac.off.get());
        assert!(!battery_is_low(ON_POWER));
    })
    .await;
}

#[tokio::test]
async fn does_nothing_without_the_users_password_nor_off_a_mac() {
    local(async {
        let (mac, lid) = fake_mac();
        mac.allowed.set(false);
        mac.refuses.set(true);
        assert!(!lid.allow("?").await);
        lid.keep(true).await;
        assert_eq!(mac.holds.get(), 0);
        assert!(!Lid::new(None, Box::new(|| 0.0)).allow("?").await);
    })
    .await;
}

#[tokio::test]
async fn gives_the_sleep_back_then_removes_its_rule() {
    local(async {
        let (mac, lid) = fake_mac();
        lid.keep(true).await;
        lid.forget().await;
        assert_eq!((mac.off.get(), mac.forgotten.get()), (false, 1));
    })
    .await;
}

#[test]
fn lets_root_run_three_exact_commands() {
    assert_eq!(lid_rule(501), "#501 ALL=(root) NOPASSWD: /usr/bin/pmset -a disablesleep 1, /usr/bin/pmset -a disablesleep 0, /bin/rm -f /private/etc/sudoers.d/snowkite-lid");
    assert!(sleep_is_off("System-wide power settings:\n SleepDisabled\t\t1\n"));
    assert!(!sleep_is_off(" SleepDisabled\t\t0\n"));
}

/// the process that holds it turns the sleep off, then back on once released, or once Snowkite's end of its input is gone
#[cfg(unix)]
#[tokio::test]
async fn the_process_that_holds_it_gives_the_sleep_back() {
    use std::os::unix::fs::PermissionsExt;

    let folder = tempfile::tempdir().unwrap();
    let (told, sudo, mark) = (folder.path().join("told"), folder.path().join("sudo"), folder.path().join("mark"));
    fs::write(&sudo, format!("#!/bin/sh\necho \"$*\" >> '{}'\n", told.display())).unwrap();
    fs::set_permissions(&sudo, fs::Permissions::from_mode(0o755)).unwrap();
    let heard = || fs::read_to_string(&told).unwrap_or_default();
    let until = async |lines: usize| {
        for _ in 0..100 {
            if heard().lines().count() >= lines {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    };
    let (off, back) = ("/usr/bin/pmset -a disablesleep 1", "/usr/bin/pmset -a disablesleep 0");
    let hold = start_hold(&mark, sudo.to_str().unwrap()).unwrap();
    until(1).await;
    assert_eq!((heard(), mark.exists()), (format!("{off}\n"), true));
    Box::new(hold).release().await;
    assert_eq!((heard(), mark.exists()), (format!("{off}\n{back}\n"), false));
    // dropped without a word, as when Snowkite is killed
    fs::remove_file(&told).unwrap();
    drop(start_hold(&mark, sudo.to_str().unwrap()).unwrap());
    until(2).await;
    assert_eq!(heard(), format!("{off}\n{back}\n"));
}
