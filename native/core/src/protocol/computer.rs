//! Computer use: a session's agent on the apps of the Mac (`shared/computer.ts`).

use serde::{Deserialize, Serialize};

words!(ComputerPhase { Off = "off", Missing = "missing", Installing = "installing", Ready = "ready", Waiting = "waiting", Acting = "acting", Paused = "paused" });
words!(ComputerMissing { System = "system", Npm = "npm", Install = "install", Screen = "screen", Accessibility = "accessibility" });
words!(ComputerReason { New = "new", Passwords = "passwords", System = "system", Terminal = "terminal", Automation = "automation", Atrium = "atrium", Unidentified = "unidentified" });
words!(ComputerSupport { Yes = "yes", NotMac = "notMac", OldMac = "oldMac" });
words!(ComputerAnswer { Allow = "allow", Refuse = "refuse" });
words!(ComputerCommand {
    On = "on",
    Off = "off",
    Resume = "resume",
    Install = "install",
    Check = "check",
    AskScreen = "askScreen",
    AskAccessibility = "askAccessibility",
    OpenScreen = "openScreen",
    OpenAccessibility = "openAccessibility",
});

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComputerApp {
    pub bundle_id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComputerCard {
    pub id: String,
    pub app: ComputerApp,
    pub once: bool,
    pub reason: ComputerReason,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ComputerState {
    pub on: bool,
    pub phase: ComputerPhase,
    pub app: Option<ComputerApp>,
    pub card: Option<ComputerCard>,
    pub holder: Option<String>,
    pub hidden: Option<String>,
    pub missing: Vec<ComputerMissing>,
    pub host: String,
    pub failure: Option<String>,
}
