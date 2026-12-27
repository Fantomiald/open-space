//! The app of a session's folder, built and run on its simulator (shared/simulator-app.ts).

use crate::protocol::{AppConfiguration, AppKind, AppStep, FoundApp, PastLaunch};

/// The lines of its log the window and the server keep.
pub const MAX_APP_LOGS: usize = 1000;
/// An estimate never says the launch is over: the launch does.
const NEARLY: f64 = 0.97;

shape!(
    /// An app's identifier: never an option of a command.
    pub fn is_bundle_id = r"^[A-Za-z0-9][A-Za-z0-9._-]{0,254}$"
);

/// Whether the code reloads without a build: a JavaScript app in Debug.
pub fn reloads_code(app: Option<&FoundApp>, configuration: &AppConfiguration) -> bool {
    app.is_some_and(|app| !matches!(app.kind, AppKind::Xcode | AppKind::Gradle)) && *configuration == AppConfiguration::Debug
}

/// The steps a launch may go through, in their order.
pub fn launch_steps(app: Option<&FoundApp>, configuration: &AppConfiguration, android: bool) -> Vec<AppStep> {
    let script = app.is_some_and(|app| matches!(app.kind, AppKind::Expo | AppKind::ReactNative));
    let mut steps = vec![AppStep::Device];
    if script {
        steps.push(AppStep::Project);
        if !android {
            steps.push(AppStep::Pods);
        }
    }
    if reloads_code(app, configuration) {
        steps.push(AppStep::Metro);
    }
    steps.extend([AppStep::Compile, AppStep::Install, AppStep::Open]);
    steps
}

/// How far a launch is: `left` in ms and `share` from 0 to 1, none when nothing tells; `late`: longer than the past one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LaunchProgress {
    pub elapsed: f64,
    pub left: Option<f64>,
    pub share: Option<f64>,
    pub late: bool,
}

/// From a past launch like the one under way.
pub fn launch_progress(since: f64, usual: Option<&PastLaunch>, now: f64) -> LaunchProgress {
    let elapsed = (now - since).max(0.0);
    let Some(usual) = usual.filter(|usual| usual.ms > 0.0) else { return LaunchProgress { elapsed, left: None, share: None, late: false } };
    let late = elapsed > usual.ms;
    LaunchProgress { elapsed, left: (!late).then_some(usual.ms - elapsed), share: Some((elapsed / usual.ms).min(NEARLY)), late }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AppConfiguration, AppKind, AppStep, FoundApp, PastLaunch};

    fn usual() -> PastLaunch {
        PastLaunch { ms: 100_000.0, built: 40, whole: false }
    }

    /// is told from a past launch like it, and never as over
    #[test]
    fn is_told_from_a_past_launch() {
        let at = |now| launch_progress(0.0, Some(&usual()), now);
        assert_eq!(at(25_000.0), LaunchProgress { elapsed: 25_000.0, left: Some(75_000.0), share: Some(0.25), late: false });
        assert_eq!(at(99_999.0).share, Some(0.97));
        assert_eq!(at(130_000.0), LaunchProgress { elapsed: 130_000.0, left: None, share: Some(0.97), late: true });
    }

    /// is not made up without one, as from an older Snowkite
    #[test]
    fn is_not_made_up_without_one() {
        assert_eq!(launch_progress(0.0, None, 25_000.0), LaunchProgress { elapsed: 25_000.0, left: None, share: None, late: false });
    }

    /// counts the steps the app may go through
    #[test]
    fn counts_the_steps() {
        use AppStep::*;
        let app = |kind| FoundApp { id: "a".into(), name: "a".into(), kind };
        assert_eq!(launch_steps(Some(&app(AppKind::Expo)), &AppConfiguration::Debug, false), [Device, Project, Pods, Metro, Compile, Install, Open]);
        assert_eq!(launch_steps(Some(&app(AppKind::Expo)), &AppConfiguration::Release, true), [Device, Project, Compile, Install, Open]);
        assert_eq!(launch_steps(Some(&app(AppKind::Xcode)), &AppConfiguration::Debug, false), [Device, Compile, Install, Open]);
    }
}
