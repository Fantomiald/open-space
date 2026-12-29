//! A linked computer sends again what the link never saw taken (a connection lost after a message left): each message
//! that acts carries a `mid`, applied once per device and answered {t:'took'}. Kept in memory only: a new run of the
//! server has another hello.boot, and nothing is sent to it again.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;

use super::json::Value;

/// how many mids are kept for each device
const KEPT: usize = 1000;

#[derive(Default)]
pub struct Once {
    /// by device id
    seen: RefCell<HashMap<String, Mids>>,
}

#[derive(Default)]
struct Mids {
    known: HashSet<String>,
    /// oldest first
    order: VecDeque<String>,
}

impl Once {
    /// Handles `raw`, a message as it arrived, unless this device already sent its mid; then says it was taken, once
    /// handled, failed or already seen. Without a mid that is a UUID, the message is simply handled. None: not run again.
    /// `handle` is not polled when the message was seen; run the whole in a task of its own, so that a closing connection
    /// does not drop it half way.
    pub async fn apply<T>(&self, device_id: &str, raw: &Value, handle: impl Future<Output = T>, took: impl FnOnce(&str)) -> Option<T> {
        let Some(mid) = raw.get("mid").and_then(Value::as_str).filter(|mid| is_uuid(mid)) else {
            return Some(handle.await);
        };
        // kept before it is handled: a copy that arrives meanwhile is not run beside it
        if !self.keep(device_id, mid) {
            took(mid);
            return None;
        }
        let handled = handle.await;
        took(mid);
        Some(handled)
    }

    /// False when this device already sent this mid.
    fn keep(&self, device_id: &str, mid: &str) -> bool {
        let mut seen = self.seen.borrow_mut();
        let mids = seen.entry(device_id.to_owned()).or_default();
        if !mids.known.insert(mid.to_owned()) {
            return false;
        }
        mids.order.push_back(mid.to_owned());
        if mids.order.len() > KEPT
            && let Some(oldest) = mids.order.pop_front()
        {
            mids.known.remove(&oldest);
        }
        true
    }
}

fn is_uuid(text: &str) -> bool {
    text.len() == 36 && text.bytes().enumerate().all(|(at, byte)| if matches!(at, 8 | 13 | 18 | 23) { byte == b'-' } else { byte.is_ascii_hexdigit() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::rc::Rc;
    use tokio::sync::oneshot;
    use tokio::task::{LocalSet, yield_now};

    fn mid(n: u32) -> String {
        format!("00000000-0000-4000-8000-{n:012}")
    }

    #[derive(Default)]
    struct Machine {
        once: Once,
        ran: RefCell<Vec<Value>>,
        took: RefCell<Vec<String>>,
    }

    impl Machine {
        async fn receive(&self, device: &str, raw: Value) {
            let handle = async { self.ran.borrow_mut().push(raw["mid"].clone()) };
            self.once.apply(device, &raw, handle, |id| self.took.borrow_mut().push(id.to_owned())).await;
        }

        /// A message whose handling ends when `done` is told how, started and left there.
        async fn receive_held(self: &Rc<Self>, raw: Value) -> (oneshot::Sender<Result<(), &'static str>>, tokio::task::JoinHandle<Option<Result<(), &'static str>>>) {
            let (done, held) = oneshot::channel();
            let machine = self.clone();
            let task = tokio::task::spawn_local(async move {
                let handle = async { held.await.unwrap() };
                machine.once.apply("laptop", &raw, handle, |id| machine.took.borrow_mut().push(id.to_owned())).await
            });
            yield_now().await;
            (done, task)
        }
    }

    /// the same mid twice runs once and is answered took twice
    #[tokio::test]
    async fn runs_the_same_mid_once() {
        let machine = Machine::default();
        machine.receive("laptop", json!({ "mid": mid(1) })).await;
        machine.receive("laptop", json!({ "mid": mid(1) })).await;
        assert_eq!(*machine.ran.borrow(), [json!(mid(1))]);
        assert_eq!(*machine.took.borrow(), [mid(1), mid(1)]);
    }

    /// took waits for the message to be handled, failed included
    #[tokio::test]
    async fn says_took_once_handled_or_failed() {
        LocalSet::new()
            .run_until(async {
                let machine = Rc::new(Machine::default());
                let (done, received) = machine.receive_held(json!({ "mid": mid(1) })).await;
                assert!(machine.took.borrow().is_empty());
                done.send(Err("boom")).unwrap();
                assert_eq!(received.await.unwrap(), Some(Err("boom")));
                assert_eq!(*machine.took.borrow(), [mid(1)]);
            })
            .await;
    }

    /// a message resent while the first is still handled does not run it again
    #[tokio::test]
    async fn does_not_run_a_resent_message_beside_the_first() {
        LocalSet::new()
            .run_until(async {
                let machine = Rc::new(Machine::default());
                let (done, first) = machine.receive_held(json!({ "mid": mid(1) })).await;
                machine.receive("laptop", json!({ "mid": mid(1) })).await;
                assert!(machine.ran.borrow().is_empty());
                assert_eq!(*machine.took.borrow(), [mid(1)]);
                done.send(Ok(())).unwrap();
                first.await.unwrap();
            })
            .await;
    }

    /// another device may use the same mid
    #[tokio::test]
    async fn keeps_the_mids_of_each_device_apart() {
        let machine = Machine::default();
        machine.receive("laptop", json!({ "mid": mid(1) })).await;
        machine.receive("desktop", json!({ "mid": mid(1) })).await;
        assert_eq!(machine.ran.borrow().len(), 2);
    }

    /// the 1,001st mid forgets the first, and only it
    #[tokio::test]
    async fn forgets_the_oldest_mid_past_a_thousand() {
        let machine = Machine::default();
        for n in 1..=1001 {
            machine.receive("laptop", json!({ "mid": mid(n) })).await;
        }
        machine.receive("laptop", json!({ "mid": mid(2) })).await;
        assert_eq!(machine.ran.borrow().len(), 1001);
        machine.receive("laptop", json!({ "mid": mid(1) })).await;
        assert_eq!(machine.ran.borrow().len(), 1002);
    }

    /// a mid that is no UUID is ignored: the message is handled as one without
    #[tokio::test]
    async fn handles_a_message_without_a_uuid() {
        let machine = Machine::default();
        let bad = [json!("1"), json!(format!("{}x", mid(1))), json!(12), json!(null), json!(mid(1).replace('-', "0")), json!("a".repeat(10_000))];
        for value in bad {
            machine.receive("laptop", json!({ "mid": value })).await;
            machine.receive("laptop", json!({ "mid": value })).await;
        }
        assert_eq!(machine.ran.borrow().len(), 12);
        assert!(machine.took.borrow().is_empty());
    }
}
