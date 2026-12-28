//! What the tests of several modules share.

use std::future::Future;

use tokio::task::LocalSet;

/// Runs a test on the server's one thread, with time moved by hand.
pub(crate) async fn local<T>(test: impl Future<Output = T>) -> T {
    LocalSet::new().run_until(test).await
}
