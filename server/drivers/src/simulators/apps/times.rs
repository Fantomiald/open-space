//! How long the launches of an app took on this computer, to tell how long the next one will. A build from nothing takes
//! minutes and one after a change seconds: a launch is compared with those of its kind only.

use std::io;
use std::path::{Path, PathBuf};

use shared::types::{Num, PastLaunch};

use crate::base::json;
use crate::base::stored_file::write_whole;

const KEPT_LAUNCHES: usize = 6;
const MAX_APPS: usize = 200;
/// from how many files on, a launch thought to be short is seen to build the whole app (its products were cleared)
const MANY_FILES: f64 = 50.0;
/// up to how many files a launch never builds a whole app: one built before its times were kept
const FEW_FILES: f64 = 2.0;

#[derive(Default)]
pub struct LaunchTimes {
    file: Option<PathBuf>,
    /// by app, the one launched last at the end
    known: Vec<(String, Vec<PastLaunch>)>,
}

fn read(file: &Path) -> Vec<(String, Vec<PastLaunch>)> {
    let listed = std::fs::read_to_string(file).ok().and_then(|text| json::parse(&text)).unwrap_or_default();
    json::as_json(&listed)
        .iter()
        .map(|(app, launches)| {
            let launches = json::as_array(launches)
                .iter()
                .map(|each| PastLaunch { ms: Num(json::as_number(&each["ms"], 0.0)), built: Num(json::as_number(&each["built"], 0.0)), whole: each["whole"] == true })
                .filter(|each| each.ms.0 > 0.0)
                .collect();
            (app.clone(), launches)
        })
        .collect()
}

impl LaunchTimes {
    pub fn new(file: Option<PathBuf>) -> Self {
        Self { known: file.as_deref().map(read).unwrap_or_default(), file }
    }

    fn of(&self, app: &str) -> &[PastLaunch] {
        self.known.iter().find(|(name, _)| name == app).map_or(&[], |(_, launches)| launches)
    }

    /// Whether an app was ever launched: the first time builds it whole.
    pub fn knows(&self, app: &str) -> bool {
        self.known.iter().any(|(name, _)| name == app)
    }

    /// The last launch like the one under way, which compiled at least as many files as it has by now; None when there is
    /// none.
    pub fn usual(&self, app: &str, whole: bool, built: f64) -> Option<PastLaunch> {
        let launches = self.of(app);
        let latest = |kind: bool| launches.iter().rev().find(|each| each.whole == kind && each.built.0 >= built);
        let longest = |kind: bool| launches.iter().filter(|each| each.whole == kind).reduce(|most, each| if each.built.0 > most.built.0 { each } else { most });
        let found = if whole { latest(true).or_else(|| longest(true)) } else { latest(false).or_else(|| latest(true).filter(|_| built > MANY_FILES)).or_else(|| longest(false)) };
        found.cloned()
    }

    /// Whether a launch built the whole app, from what it compiled next to the others: `whole` is what was thought of it
    /// before it did.
    fn was_whole(&self, app: &str, launch: &PastLaunch) -> bool {
        let built = launch.built.0;
        if built <= MANY_FILES {
            return launch.whole && built > FEW_FILES;
        }
        built * 2.0 >= self.of(app).iter().fold(0.0, |most, each| each.built.0.max(most))
    }

    /// Keeps a launch that went through, those thought whole until it compiled far more no longer being so; fails when the
    /// file cannot be written.
    pub fn add(&mut self, app: &str, told: PastLaunch) -> io::Result<()> {
        let launch = PastLaunch { whole: self.was_whole(app, &told), ..told };
        let at = self.known.iter().position(|(name, _)| name == app);
        let mut kept = at.map(|at| self.known.remove(at).1).unwrap_or_default();
        if launch.whole {
            kept.iter_mut().filter(|each| each.built.0 * 2.0 < launch.built.0).for_each(|each| each.whole = false);
        }
        let kind = launch.whole;
        kept.push(launch);
        // the oldest of its kind goes: a day of small changes does not forget how long the whole app takes
        if kept.iter().filter(|each| each.whole == kind).count() > KEPT_LAUNCHES / 2
            && let Some(oldest) = kept.iter().position(|each| each.whole == kind)
        {
            kept.remove(oldest);
        }
        self.known.push((app.to_owned(), kept));
        self.known.drain(..self.known.len().saturating_sub(MAX_APPS));
        let Some(file) = &self.file else { return Ok(()) };
        let listed: serde_json::Map<_, _> = self.known.iter().map(|(app, launches)| (app.clone(), serde_json::json!(launches))).collect();
        write_whole(file, &serde_json::Value::Object(listed).to_string())
    }
}

#[cfg(test)]
mod tests {
    use shared::types::Num;

    use super::*;

    fn past(ms: u32, built: u32, whole: bool) -> PastLaunch {
        PastLaunch { ms: Num(f64::from(ms)), built: Num(f64::from(built)), whole }
    }

    fn whole() -> PastLaunch {
        past(290_000, 900, true)
    }

    fn small() -> PastLaunch {
        past(32_000, 4, false)
    }

    #[test]
    fn never_tells_the_time_of_a_whole_build_for_a_launch_after_a_change() {
        let mut times = LaunchTimes::default();
        assert!(!times.knows("app"));
        times.add("app", whole()).unwrap();
        assert!(times.knows("app"));
        assert_eq!(times.usual("app", false, 0.0), None);
        times.add("app", small()).unwrap();
        assert_eq!(times.usual("app", false, 0.0), Some(small()));
        assert_eq!(times.usual("app", true, 0.0), Some(whole()));
        assert_eq!(times.usual("other", true, 0.0), None);
        assert_eq!(times.usual("app", false, 20.0), Some(small()), "a few files more are no whole build");
        assert_eq!(times.usual("app", false, 120.0), Some(whole()));
        assert_eq!(times.usual("app", false, 5000.0), Some(small()), "nothing like it is known");
    }

    #[test]
    fn takes_the_last_one_that_compiled_as_much() {
        let mut times = LaunchTimes::default();
        let large = past(80_000, 30, false);
        times.add("app", large.clone()).unwrap();
        times.add("app", small()).unwrap();
        assert_eq!(times.usual("app", false, 4.0), Some(small()));
        assert_eq!(times.usual("app", false, 5.0), Some(large));
    }

    #[test]
    fn is_kept_from_a_start_to_the_next_small_changes_never_pushing_the_whole_build_out() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("launches.json");
        let mut times = LaunchTimes::new(Some(file.clone()));
        times.add("app", whole()).unwrap();
        for at in 1..=20 {
            times.add("app", past(at * 1000, 4, false)).unwrap();
        }
        let again = LaunchTimes::new(Some(file));
        assert_eq!(again.usual("app", true, 0.0), Some(whole()));
        assert_eq!(again.usual("app", false, 0.0).unwrap().ms, Num(20_000.0));
    }

    #[test]
    fn counts_a_launch_as_whole_from_what_it_compiled_whatever_was_thought_of_it() {
        let (built, short) = (past(280_000, 300, false), past(20_000, 2, false));
        let mut cleared = LaunchTimes::default();
        cleared.add("app", PastLaunch { whole: true, ..built.clone() }).unwrap();
        cleared.add("app", built.clone()).unwrap();
        assert_eq!(cleared.usual("app", false, 0.0), None, "its products were cleared");
        cleared.add("app", short.clone()).unwrap();
        assert_eq!(cleared.usual("app", false, 0.0), Some(short.clone()));
        cleared.add("app", past(60_000, 80, false)).unwrap();
        assert_eq!(cleared.usual("app", false, 0.0).unwrap().built, Num(80.0), "many files, yet far from all");

        let mut before = LaunchTimes::default();
        before.add("app", PastLaunch { whole: true, ..short.clone() }).unwrap();
        assert_eq!(before.usual("app", false, 0.0), Some(short), "built before its times were kept");

        let mut late = LaunchTimes::default();
        let some = past(40_000, 12, true);
        late.add("app", some.clone()).unwrap();
        assert_eq!(late.usual("app", true, 0.0), Some(some.clone()), "a small app");
        late.add("app", built.clone()).unwrap();
        assert_eq!(late.usual("app", true, 0.0), Some(PastLaunch { whole: true, ..built }));
        assert_eq!(late.usual("app", false, 0.0), Some(PastLaunch { whole: false, ..some }), "the first one was no whole build after all");
    }

    #[test]
    fn keeps_three_launches_of_a_kind_and_the_last_200_apps() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("many.json");
        let mut times = LaunchTimes::new(Some(file.clone()));
        for at in 1..=5 {
            times.add("app", past(at, 4, false)).unwrap();
        }
        let kept = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(kept()["app"].as_array().unwrap().iter().map(|each| each["ms"].as_u64().unwrap()).collect::<Vec<_>>(), [3, 4, 5]);
        for at in 0..199 {
            times.add(&format!("other {at}"), small()).unwrap();
        }
        assert!(times.knows("app"));
        times.add("one more", small()).unwrap();
        assert!(!times.knows("app"));
        assert_eq!(kept().as_object().unwrap().len(), 200);
    }

    #[test]
    fn starts_from_nothing_with_a_file_that_does_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("broken.json");
        for content in ["{", "[]", r#"{"app":[{"ms":"x"}]}"#, r#"{"app":3}"#] {
            std::fs::write(&file, content).unwrap();
            assert_eq!(LaunchTimes::new(Some(file.clone())).usual("app", true, 0.0), None, "{content}");
        }
    }
}
