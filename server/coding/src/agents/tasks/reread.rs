//! Reading an agent's usage again after it worked (reread.ts).

use std::cell::Cell;
use std::rc::Rc;

use shared::types::WorkerCli;
use tokio::task::spawn_local;

/// Runs `read` now, or once more right after the one under way when asked meanwhile: a burst of turns ending together costs
/// two reads at most, and the last one always starts after the last ask. What a read gives is left aside, a failure too.
pub fn create_rereader<F, R>(read: F) -> impl Fn()
where
    F: Fn() -> R + 'static,
    R: Future + 'static,
{
    let state = Rc::new((read, Cell::new(false), Cell::new(false)));
    move || {
        let (read, running, again) = &*state;
        if running.replace(true) {
            again.set(true);
            return;
        }
        let first = read();
        let state = state.clone();
        spawn_local(async move {
            let (read, running, again) = &*state;
            first.await;
            while again.replace(false) {
                read().await;
            }
            running.set(false);
        });
    }
}

/// What to call when a turn on an agent (or a worker run of it) ends: the agents that have a way to read their usage are
/// read again, the others ignored.
pub fn create_usage_refresher<F, R>(readers: impl IntoIterator<Item = (WorkerCli, F)>) -> impl Fn(Option<&str>)
where
    F: Fn() -> R + 'static,
    R: Future + 'static,
{
    let rereaders: Vec<_> = readers.into_iter().map(|(cli, read)| (cli, create_rereader(read))).collect();
    move |provider| {
        if let Some((_, reread)) = rereaders.iter().find(|(cli, _)| Some(cli.as_str()) == provider) {
            reread();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use tokio::sync::oneshot;
    use tokio::task::{LocalSet, yield_now};

    use super::*;

    async fn tick() {
        for _ in 0..3 {
            yield_now().await;
        }
    }

    /// reads at once, and once more after the one under way when asked meanwhile
    #[tokio::test]
    async fn reads_at_once_and_once_more_when_asked_meanwhile() {
        LocalSet::new()
            .run_until(async {
                let (reads, release) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(None)));
                let reread = create_rereader({
                    let (reads, release) = (reads.clone(), release.clone());
                    move || {
                        reads.set(reads.get() + 1);
                        let (done, wait) = oneshot::channel::<()>();
                        *release.borrow_mut() = Some(done);
                        wait
                    }
                });
                let answer = || release.borrow_mut().take().unwrap().send(()).unwrap();
                reread();
                reread();
                reread();
                assert_eq!(reads.get(), 1);
                answer();
                tick().await;
                assert_eq!(reads.get(), 2);
                answer();
                tick().await;
                assert_eq!(reads.get(), 2);
                reread();
                assert_eq!(reads.get(), 3);
            })
            .await;
    }

    /// keeps going after a read that failed
    #[tokio::test]
    async fn keeps_going_after_a_read_that_failed() {
        LocalSet::new()
            .run_until(async {
                let reads = Rc::new(Cell::new(0));
                let reread = create_rereader({
                    let reads = reads.clone();
                    move || {
                        reads.set(reads.get() + 1);
                        std::future::ready(Err::<(), &str>("no file"))
                    }
                });
                reread();
                tick().await;
                reread();
                assert_eq!(reads.get(), 2);
            })
            .await;
    }

    /// reads Codex again when a turn on Codex ends, and ignores Claude and agents with no reader
    #[tokio::test]
    async fn reads_an_agent_that_has_a_reader_only() {
        LocalSet::new()
            .run_until(async {
                let reads = Rc::new(Cell::new(0));
                let read = {
                    let reads = reads.clone();
                    move || {
                        reads.set(reads.get() + 1);
                        std::future::ready(())
                    }
                };
                let refresh = create_usage_refresher([("codex".to_owned(), read)]);
                refresh(None);
                refresh(Some("gemini"));
                assert_eq!(reads.get(), 0);
                refresh(Some("codex"));
                tick().await;
                assert_eq!(reads.get(), 1);
            })
            .await;
    }
}
