//! The pull request of a session, inside the Git panel (`src/command/GitPullRequest.tsx`): each function draws one of
//! the panel's steps, from what `app.state.git` has of the pull request at `url`.

use rune::{Cx, El, el};

use crate::{Atrium, Place};

/// What is being written and what is picked, by the pull request's address.
#[derive(Default)]
pub struct PullRequest {}

impl Place for PullRequest {}

/// The step "pull request" of the repository at `root`, whose branch has none yet: its title, its text, open it.
pub fn create(_: &Atrium, _session: &str, _root: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The step "pull request" once it is there: its link and its state.
pub fn step(_: &Atrium, _session: &str, _url: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The step "feedback": its checks, its reviews and its comments, and what the pilot proposes.
pub fn feedback(_: &Atrium, _session: &str, _url: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// The step "merge": what blocks it, and the way chosen.
pub fn merge(_: &Atrium, _session: &str, _url: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// What is said of one merged or closed.
pub fn ended(_: &Atrium, _session: &str, _url: &str, _: &mut Cx<Atrium>) -> El {
    el()
}

/// Someone else's, in the place of the steps: its review.
pub fn other(_: &Atrium, _session: &str, _url: &str, _: &mut Cx<Atrium>) -> El {
    el()
}
