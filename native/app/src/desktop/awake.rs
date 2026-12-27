//! The computer kept from sleeping while a session works (`host` of the server, `desktop/main.ts` of the Electron app):
//! the system's own inhibitor, let go when dropped, or with the process.

use std::any::Any;

/// A hold on the system, let go when dropped; none where the system has no way to.
pub type Take = fn() -> Option<Box<dyn Any>>;

/// Holds the system awake, or lets it go; nothing where the system has no way to.
#[derive(Debug)]
pub struct Awake {
    take: Take,
    asked: bool,
    held: Option<Box<dyn Any>>,
}

impl Awake {
    pub fn new(take: Take) -> Self {
        Self { take, asked: false, held: None }
    }

    /// A system that refuses is not asked again until the next time it is wanted awake.
    pub fn hold(&mut self, awake: bool) {
        if awake != std::mem::replace(&mut self.asked, awake) {
            self.held = if awake { (self.take)() } else { None };
        }
    }
}

/// A power assertion on macOS, `SetThreadExecutionState` on Windows, an inhibition over D-Bus on Linux. The display may
/// still sleep.
pub fn system() -> Option<Box<dyn Any>> {
    match rune::KeepAwakeGuard::system("A session is working") {
        Ok(held) => Some(Box::new(held)),
        Err(why) => {
            eprintln!("Snowkite cannot keep the computer awake: {why}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static TAKEN: AtomicUsize = AtomicUsize::new(0);
    static HELD: AtomicUsize = AtomicUsize::new(0);

    struct Held;

    impl Drop for Held {
        fn drop(&mut self) {
            HELD.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn take() -> Option<Box<dyn Any>> {
        TAKEN.fetch_add(1, Ordering::SeqCst);
        HELD.fetch_add(1, Ordering::SeqCst);
        Some(Box::new(Held))
    }

    #[test]
    fn one_hold_while_it_is_asked_and_none_after() {
        let mut awake = Awake::new(take);
        awake.hold(false);
        assert_eq!(TAKEN.load(Ordering::SeqCst), 0);
        awake.hold(true);
        awake.hold(true);
        assert_eq!((TAKEN.load(Ordering::SeqCst), HELD.load(Ordering::SeqCst)), (1, 1));
        awake.hold(false);
        assert_eq!(HELD.load(Ordering::SeqCst), 0);
        awake.hold(true);
        drop(awake);
        assert_eq!((TAKEN.load(Ordering::SeqCst), HELD.load(Ordering::SeqCst)), (2, 0));
    }
}
