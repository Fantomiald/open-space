//! Settings > About and its programs (`src/command/Checkup.tsx`): the version, what is new, each agent's program and its
//! update, git and gh. Part "Main: checkup, saved prompts, scripts" fills it.

use rune::{Cx, El, el};

use crate::Atrium;

/// The top of About: the version, what is new, the introduction and GitHub (`AboutHero`).
pub fn hero(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}

/// Each agent's program: its version and state, its update alone or all of them, a failure with its reason.
pub fn agents(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}

/// git and gh, with the command to copy when one is missing.
pub fn tools(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}

/// The button that asks the computer again.
pub fn check_again(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}
