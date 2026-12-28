//! Keeps the computer awake while a session works, when no desktop app does it (the server alone): macOS only, by its own
//! caffeinate, which ends with this process. The display may still sleep, and closing the lid still puts it to sleep
//! (lid.rs otherwise).

use std::process::Stdio;

use tokio::process::{Child, Command};

#[derive(Default)]
pub struct Awake {
    /// the program and its arguments; None where nothing keeps this system awake
    start: Option<Vec<String>>,
    child: Option<Child>,
}

impl Awake {
    pub fn new(start: Option<Vec<String>>) -> Self {
        Self { start, child: None }
    }

    /// The one of this system.
    pub fn of_this_computer() -> Self {
        let caffeinate = ["/usr/bin/caffeinate", "-i", "-w", &std::process::id().to_string()].map(str::to_owned).to_vec();
        Self::new(cfg!(target_os = "macos").then_some(caffeinate))
    }

    /// Holds one process while `on`, another one if it ended on its own.
    pub fn keep(&mut self, on: bool) {
        if !on {
            // killed as it is dropped
            self.child = None;
            return;
        }
        if self.child.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None))) {
            return;
        }
        let Some((program, args)) = self.start.as_ref().and_then(|start| start.split_first()) else { return };
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        self.child = command.spawn().ok();
    }

    #[cfg(all(test, unix))]
    fn pid(&self) -> Option<u32> {
        self.child.as_ref().and_then(Child::id)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn holds_one_process_while_a_session_works_and_starts_another_if_it_ended() {
        let mut awake = Awake::new(Some(vec!["/bin/sleep".to_owned(), "30".to_owned()]));
        awake.keep(false);
        assert_eq!(awake.pid(), None);
        awake.keep(true);
        let first = awake.pid().expect("started");
        awake.keep(true);
        assert_eq!(awake.pid(), Some(first));
        // it ends on its own
        // SAFETY: a signal to the process just started
        unsafe { libc::kill(first as libc::pid_t, libc::SIGKILL) };
        tokio::time::sleep(Duration::from_millis(200)).await;
        awake.keep(true);
        assert!(awake.pid().is_some_and(|now| now != first));
        awake.keep(false);
        assert_eq!(awake.pid(), None);
    }
}
