//! What the end of a turn or of a script does. Not carried over yet: only the two ways in that `runs` takes.

use std::rc::Rc;

use shared::types::TeamMember;

use super::{Run, TeamPlan, Teams};

impl Teams {
    /// Runs a script step without holding the caller.
    pub(crate) fn start_script(self: &Rc<Self>, _plan: &TeamPlan, _run: &Run, _member_id: &str, _own: &TeamMember) {}

    /// Gives redone work back to those that waited for the scripts before them.
    pub(crate) async fn take_back(self: &Rc<Self>, _plan: &TeamPlan, _run: &Run) {}
}
