//! A handler that panics: its caller is answered an error, the server goes on, and what the panic carried, which may be
//! a key, is in no log.

use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;

use futures_util::future::LocalBoxFuture;
use shared::types::Secret;

use super::{local, site};
use crate::keys::secrets::SecretsReply;
use crate::web::http::sides::{ClientSocket, Secrets};

const CARRIED: &str = "made-up-key-in-a-panic";

struct Panics;

impl Secrets for Panics {
    fn key(&self, _: &str) -> Secret {
        Secret::from("z".repeat(43))
    }
    fn known(&self, _: &str) -> bool {
        true
    }
    fn answer(&self, _: String, _: String, _: String) -> LocalBoxFuture<'static, SecretsReply> {
        Box::pin(async { panic!("could not read {CARRIED}") })
    }
    fn run(&self, _: String, _: ClientSocket) -> LocalBoxFuture<'static, ()> {
        Box::pin(async {})
    }
}

#[tokio::test]
async fn answers_an_error_goes_on_and_logs_nothing_the_panic_carried() {
    local(async {
        let logged = Rc::new(RefCell::new(Vec::new()));
        let kept = logged.clone();
        let site = site(move |options, _, _| {
            options.log = Rc::new(move |message, error| kept.borrow_mut().push(format!("{message} {}", error.unwrap_or_default())));
            options.secrets = Some(Rc::new(Panics));
        })
        .await;
        let target = format!("/secrets/s1/{}/value", "z".repeat(43));
        for _ in 0..2 {
            assert_eq!(site.post(&target, &[], "name=TOKEN").await.status, 500);
        }
        assert_eq!(site.get("/").await.status, 200);
        assert_eq!(*logged.borrow(), ["request failed: POST /secrets/… its handler panicked"; 2]);
    })
    .await;
}

/// The error output is a log too. Run in a process of its own: the hook is the whole process's.
#[test]
fn a_panic_says_where_it_happened_and_nothing_it_carried() {
    if std::env::var_os("SNOWKITE_TEST_PANIC").is_some() {
        crate::web::http::quiet_panics();
        let _ = std::thread::spawn(|| panic!("could not read {CARRIED}")).join();
        return;
    }
    let name = "web::http::tests::panics::a_panic_says_where_it_happened_and_nothing_it_carried";
    let ran = Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--nocapture"]).env("SNOWKITE_TEST_PANIC", "1").output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    assert!(said.contains("panicked at ") && said.contains("panics.rs:"), "{said}");
    assert!(!said.contains(CARRIED), "{said}");
}
