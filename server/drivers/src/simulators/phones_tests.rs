use std::cell::RefCell;
use std::rc::Rc;

use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::json;
use tokio::task::LocalSet;

use super::android::emulators::tests::{Made, Setup, setup};
use super::host::{Gone, Host};
use super::manager::{Deps, Simulators};
use super::phones::{Kind, Phones};
use super::{Ran, Run};

const IPHONE: &str = "AAAAAAAA-0000-0000-0000-000000000001";
const PIXEL: &str = "avd:Pixel";

/// No serve-sim: an iPhone boots, and its picture does not come.
struct NoHost;

impl Host for NoHost {
    fn start(&self, _: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        ready(Err("no picture here".to_owned())).boxed_local()
    }
    fn stop(&self) {}
}

struct Both {
    phones: Phones,
    android: Made,
    /// what the pages were told of the places that emptied
    gone: Rc<RefCell<Vec<String>>>,
    /// set: the iPhone is listed no more
    unplugged: Rc<std::cell::Cell<usize>>,
    _data: tempfile::TempDir,
}

async fn both() -> Both {
    let data = tempfile::tempdir().unwrap();
    let android = setup(Setup::default()).await;
    let listings: Rc<std::cell::Cell<usize>> = Rc::new(std::cell::Cell::new(usize::MAX));
    let left = listings.clone();
    let run: Run = Rc::new(move |_: &str, args: &[String], _| {
        let listing = args.get(1).is_some_and(|verb| verb == "list");
        let shown = !listing || left.get() > 0;
        if listing {
            left.set(left.get().saturating_sub(1));
        }
        let devices = if shown { json!([{ "udid": IPHONE, "name": "iPhone 18 Pro", "state": "Shutdown" }]) } else { json!([]) };
        let listed = json!({ "devices": { "com.apple.CoreSimulator.SimRuntime.iOS-27-3": devices } });
        let stdout = if listing { listed.to_string() } else { String::new() };
        ready(Ran { code: 0, stdout, stderr: String::new() }).boxed_local()
    });
    let ios = Simulators::new(Deps {
        os: "macos",
        arch: "aarch64",
        file: data.path().join("simulators.json"),
        host: Rc::new(NoHost),
        light_host: Rc::new(NoHost),
        run,
        run_detached: Box::new(|_, _| {}),
        film: Box::new(super::film::film_screen),
        held: Box::new(|_| false),
        on_state: Box::new(|_, _| {}),
        on_support: Box::new(|_| {}),
        log: Box::new(|_, _| {}),
        now: Box::new(crate::base::now_ms),
    });
    ios.check().await;
    let gone: Rc<RefCell<Vec<String>>> = Rc::default();
    let told = gone.clone();
    let phones = Phones::new(ios, android.emulators.clone(), Box::new(move |id| told.borrow_mut().push(id.to_owned())));
    Both { phones, android, gone, unplugged: listings, _data: data }
}

fn held(both: &Both) -> (Vec<String>, Vec<String>) {
    (both.phones.ios.states().into_iter().map(|(id, _)| id).collect(), both.phones.android.states().into_iter().map(|(id, _)| id).collect())
}

async fn local(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

#[tokio::test(start_paused = true)]
async fn take_each_others_place_without_the_page_ever_seeing_none_which_would_call_off_the_launch_that_waits() {
    local(async {
        let both = both().await;
        both.phones.start("s1", PIXEL).await.unwrap();
        both.android.world.states.borrow_mut().clear();
        // its picture does not come here, so it says why: the place was taken all the same
        let _ = both.phones.ensure("s1", Some(Kind::Ios)).await;
        assert_eq!(held(&both), (vec!["s1".to_owned()], vec![]));
        assert!(both.android.world.states.borrow().is_empty() && both.gone.borrow().is_empty());
        both.phones.ensure("s1", Some(Kind::Android)).await.unwrap();
        assert_eq!(held(&both), (vec![], vec!["s1".to_owned()]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn are_never_two_under_one_name_even_one_asked_for_while_the_other_starts() {
    local(async {
        let both = both().await;
        let (one, two) = tokio::join!(both.phones.start("s1", PIXEL), both.phones.start("s1", IPHONE));
        one.unwrap();
        two.unwrap();
        assert_eq!(held(&both), (vec!["s1".to_owned()], vec![]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn say_there_is_none_left_when_the_new_one_could_not_start() {
    local(async {
        let both = both().await;
        both.phones.start("s1", PIXEL).await.unwrap();
        // there when it is checked, gone when it is started
        both.unplugged.set(1);
        assert!(both.phones.start("s1", IPHONE).await.unwrap_err().to_string().contains("unknown device"));
        assert_eq!((held(&both), both.gone.borrow().clone()), ((vec![], vec![]), vec!["s1".to_owned()]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn leave_together_with_the_sessions_own_whatever_they_are() {
    local(async {
        let both = both().await;
        both.android.world.held.borrow_mut().push("s1".to_owned());
        both.phones.start("s1", IPHONE).await.unwrap();
        both.phones.start("s1.1", PIXEL).await.unwrap();
        assert_eq!((held(&both), both.phones.live_of("s1")), ((vec!["s1".to_owned()], vec!["s1.1".to_owned()]), vec!["s1.1".to_owned()]));
        both.phones.stop("s1.1").await;
        assert_eq!(held(&both), (vec!["s1".to_owned()], vec![]));
        both.phones.start("s1.1", PIXEL).await.unwrap();
        both.phones.stop("s1").await;
        assert_eq!(held(&both), (vec![], vec![]));
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn list_both_kinds_of_devices() {
    local(async {
        let both = both().await;
        let listed: Vec<String> = both.phones.devices().await.unwrap().into_iter().map(|device| device.udid).collect();
        assert_eq!(listed, [IPHONE, "avd:Other", PIXEL, "avd:Empty"]);
        assert!(both.phones.ready());
    })
    .await;
}
