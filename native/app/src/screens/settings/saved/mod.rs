//! What the user keeps under a name (`src/command/Snippets.tsx`, `ProjectScripts.tsx`): prompts, and a setup and an
//! archive script for each repository. Part "Main: checkup, saved prompts, scripts" fills it.

use rune::{Cx, El, el};

use crate::Atrium;

/// The saved prompts and commands.
pub fn prompts(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}

/// The scripts of each repository, picked among those seen or typed.
pub fn scripts(app: &Atrium, cx: &mut Cx<Atrium>) -> El {
    let _ = (app, cx);
    el()
}
