use std::cell::Cell;
use std::time::Duration;

use tokio::task::LocalSet;
use tokio::time::sleep;

use super::*;

/// A process that says where it listens, how many times it was started and stopped.
#[derive(Default)]
struct Fake {
    started: Cell<u32>,
    stopped: Cell<u32>,
    fails: Cell<bool>,
    gone: RefCell<Option<Gone>>,
}

impl Host for Fake {
    fn start(&self, on_gone: Gone) -> LocalBoxFuture<'static, Result<String, String>> {
        self.started.set(self.started.get() + 1);
        *self.gone.borrow_mut() = Some(on_gone);
        let said = if self.fails.get() { Err("no".to_owned()) } else { Ok(format!("http://light/{}", self.started.get())) };
        async move { said }.boxed_local()
    }

    fn stop(&self) {
        self.stopped.set(self.stopped.get() + 1);
    }
}

#[tokio::test(start_paused = true)]
async fn the_light_pictures_process_runs_once_for_all_who_watch_and_a_little_longer_than_the_last_one() {
    LocalSet::new()
        .run_until(async {
            let fake = Rc::new(Fake::default());
            let light = LightHost::new(fake.clone());
            let (first, second) = (light.enter(), light.enter());
            assert_eq!((first.address.clone().await, second.address.clone().await), (Ok("http://light/1".to_owned()), Ok("http://light/1".to_owned())));
            drop(first);
            sleep(Duration::from_secs(60)).await;
            assert_eq!(fake.stopped.get(), 0);
            drop(second);
            sleep(Duration::from_secs(5)).await;
            let back = light.enter();
            sleep(Duration::from_secs(60)).await;
            assert_eq!((back.address.clone().await, fake.stopped.get()), (Ok("http://light/1".to_owned()), 0));
            drop(back);
            sleep(Duration::from_secs(11)).await;
            assert_eq!(fake.stopped.get(), 1);
            assert_eq!(light.enter().address.clone().await, Ok("http://light/2".to_owned()));
        })
        .await;
}

#[tokio::test(start_paused = true)]
async fn the_light_pictures_process_is_started_again_after_it_stopped_on_its_own_or_could_not_start() {
    LocalSet::new()
        .run_until(async {
            let fake = Rc::new(Fake::default());
            let light = LightHost::new(fake.clone());
            fake.fails.set(true);
            assert!(light.enter().address.clone().await.is_err());
            fake.fails.set(false);
            let watching = light.enter();
            assert_eq!(watching.address.clone().await, Ok("http://light/2".to_owned()));
            (fake.gone.borrow_mut().take().unwrap())();
            assert_eq!(light.enter().address.clone().await, Ok("http://light/3".to_owned()));
            light.stop();
            light.stop();
            assert_eq!(fake.stopped.get(), 1);
        })
        .await;
}

#[test]
fn a_page_falls_behind_after_a_second_and_a_half_of_waiting_within_ten_not_for_a_hitch_now_and_then() {
    let mut at = 100_000;
    let mut late = Lateness::default();
    let waited: Vec<bool> = [700, 700, 200]
        .into_iter()
        .map(|ms| {
            late.stopped(at);
            at += ms;
            late.resumed(at)
        })
        .collect();
    assert_eq!(waited, [false, false, true]);
    let mut patient = Lateness::default();
    for _ in 0..3 {
        at += 11_000;
        patient.stopped(at);
        at += 1000;
        assert!(!patient.resumed(at));
    }
}

#[test]
fn the_process_gets_enough_for_xcrun_and_none_of_the_users_keys() {
    let source: Environment = [("PATH", "/bin"), ("HOME", "/h"), ("GH_TOKEN", "x"), ("ANTHROPIC_API_KEY", "x"), ("NODE_OPTIONS", "--import x")]
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect();
    let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
    assert_eq!(host_environment(&source, false), [pair("PATH", "/bin"), pair("HOME", "/h")]);
    assert_eq!(host_environment(&source, true).last(), Some(&pair("SERVE_SIM_MAX_BITRATE", "2")));
}

/// A stand-in of the process, run by the real Node.
#[tokio::test]
#[cfg_attr(windows, ignore = "no iOS simulator on Windows, and it asks `kill` who is alive")]
async fn under_node_it_stopped_before_it_listens_tells_who_waits_and_leaves_no_process_behind() {
    LocalSet::new()
        .run_until(async {
            let folder = tempfile::tempdir().unwrap();
            let script = folder.path().join("host.mjs");
            std::fs::write(
                &script,
                "setTimeout(() => console.log(JSON.stringify({ address: 'http://127.0.0.1:1/' + process.pid })), 50); process.stdin.on('end', () => process.exit(0)).resume();",
            )
            .unwrap();
            let env: Environment = crate::base::environment::current();
            let host = NodeHost::new(script.clone(), env.clone(), std::env::home_dir().unwrap(), Vec::new(), host_environment(&env, false), || "needs Node".to_owned());
            let gone = Rc::new(Cell::new(0));
            let count = |gone: &Rc<Cell<u32>>| {
                let gone = gone.clone();
                Box::new(move || gone.set(gone.get() + 1)) as Gone
            };
            let first = host.start(count(&gone));
            host.stop();
            assert!(first.await.unwrap_err().contains("stopped"));
            let address = host.start(count(&gone)).await.unwrap();
            let pid = address.rsplit('/').next().unwrap().to_owned();
            let alive = || std::process::Command::new("kill").args(["-0", &pid]).stderr(Stdio::null()).status().unwrap().success();
            assert!(alive());
            host.stop();
            for _ in 0..200 {
                if !alive() {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
            assert!(!alive(), "no process is left behind");
            assert_eq!(gone.get(), 0, "a stop asked for is no crash");

            // one that dies on its own is told of
            std::fs::write(&script, "console.log(JSON.stringify({ address: 'http://127.0.0.1:1/x' })); setTimeout(() => process.exit(1), 50);").unwrap();
            host.start(count(&gone)).await.unwrap();
            for _ in 0..200 {
                if gone.get() > 0 {
                    break;
                }
                sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(gone.get(), 1);

            // one that asks for more than this computer's Node has
            let bin = folder.path().join("old/bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("node"), "#!/bin/sh\necho v18.19.0\n").unwrap();
            #[cfg(unix)]
            std::fs::set_permissions(bin.join("node"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            let old = Environment::from([("PATH".to_owned(), bin.to_string_lossy().into_owned())]);
            let mut later = NodeHost::new(script.clone(), old, folder.path().to_owned(), Vec::new(), Vec::new(), || "needs Node".to_owned());
            assert_ne!(later.start(Box::new(|| {})).await, Err("needs Node".to_owned()));
            later.min = 20;
            assert_eq!(later.start(Box::new(|| {})).await, Err("needs Node".to_owned()));

            let without = NodeHost::new(script, Environment::default(), folder.path().to_owned(), Vec::new(), Vec::new(), || "needs Node".to_owned());
            assert_eq!(without.start(Box::new(|| {})).await, Err("needs Node".to_owned()));
        })
        .await;
}
