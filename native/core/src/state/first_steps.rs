//! What is left to set up, at the foot of the list of sessions (`src/state/first-steps.ts`).

use serde_json::{Value, json};

/// What the window keeps of them, under the page's key.
pub const KEY: &str = "first-steps";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstStep {
    Agent,
    Folder,
    Tool,
    Pipeline,
    Automation,
    Phone,
}

impl FirstStep {
    pub const ALL: [Self; 6] = [Self::Agent, Self::Folder, Self::Tool, Self::Pipeline, Self::Automation, Self::Phone];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Folder => "folder",
            Self::Tool => "tool",
            Self::Pipeline => "pipeline",
            Self::Automation => "automation",
            Self::Phone => "phone",
        }
    }
}

/// Those seen done once, and whether the card was closed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Kept {
    pub done: Vec<FirstStep>,
    pub closed: bool,
}

/// The steps of the card. `over`: nothing is left, it says so and goes.
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub steps: Vec<(FirstStep, bool)>,
    pub over: bool,
}

fn all_done(done: &[FirstStep], offered: &[FirstStep]) -> bool {
    offered.iter().all(|step| done.contains(step))
}

impl Kept {
    /// As it was remembered, without what is not known; none when it never was.
    pub fn read(value: Option<&Value>) -> Option<Self> {
        let value = value.filter(|value| value.is_object())?;
        let named = |name: &str| value["done"].as_array().is_some_and(|done| done.iter().any(|one| one.as_str() == Some(name)));
        Some(Self { done: FirstStep::ALL.into_iter().filter(|step| named(step.as_str())).collect(), closed: value["closed"] == json!(true) })
    }

    pub fn value(&self) -> Value {
        json!({ "done": self.done.iter().map(|step| step.as_str()).collect::<Vec<_>>(), "closed": self.closed })
    }

    /// With what is done now: a step stays done once it was, and who has nothing left at the first look never sees the card.
    pub fn follow(kept: Option<&Self>, offered: &[FirstStep], now: &[FirstStep]) -> Self {
        let done: Vec<FirstStep> = FirstStep::ALL.into_iter().filter(|step| now.contains(step) || kept.is_some_and(|kept| kept.done.contains(step))).collect();
        let closed = kept.map_or_else(|| all_done(&done, offered), |kept| kept.closed);
        Self { done, closed }
    }

    pub fn shown(&self, offered: &[FirstStep]) -> Option<Shown> {
        let steps = || offered.iter().map(|step| (*step, self.done.contains(step))).collect();
        (!self.closed && !offered.is_empty()).then(|| Shown { steps: steps(), over: all_done(&self.done, offered) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use FirstStep::{Agent, Folder, Pipeline, Tool};

    const ALL: [FirstStep; 6] = FirstStep::ALL;

    #[test]
    fn what_is_left_shows_to_who_has_something_left() {
        let shown = Kept::follow(None, &ALL, &[Agent, Folder]).shown(&ALL).expect("the card");
        assert_eq!(shown.steps.iter().filter(|one| one.1).map(|one| one.0).collect::<Vec<_>>(), [Agent, Folder]);
        assert!(shown.steps.len() == 6 && !shown.over);
    }

    #[test]
    fn who_has_nothing_left_at_the_first_look_never_sees_it() {
        assert_eq!(Kept::follow(None, &ALL, &ALL).shown(&ALL), None);
        assert_eq!(Kept::follow(None, &[Agent], &[Agent]).shown(&[Agent]), None, "of the steps offered here");
    }

    #[test]
    fn it_is_over_and_not_gone_once_the_last_one_is_done() {
        let before = Kept::follow(None, &ALL, &ALL[1..]);
        assert!(!before.shown(&ALL).expect("the card").over);
        assert!(Kept::follow(Some(&before), &ALL, &ALL).shown(&ALL).expect("its last words").over);
    }

    #[test]
    fn a_step_stays_done_when_what_it_was_done_with_is_gone_and_a_card_closed_stays_closed() {
        let kept = Kept { done: vec![Pipeline], closed: false };
        assert_eq!(Kept::follow(Some(&kept), &ALL, &[Agent]).done, [Agent, Pipeline]);
        let closed = Kept { done: vec![], closed: true };
        assert_eq!(Kept::follow(Some(&closed), &ALL, &[Agent]).shown(&ALL), None);
        assert_eq!(kept.shown(&[]), None, "no step is offered here");
    }

    #[test]
    fn it_is_read_back_without_what_is_not_known() {
        assert_eq!(Kept::read(None), None);
        let kept = Kept::read(Some(&json!({ "done": ["tool", "rocket", 3], "closed": "yes" }))).expect("what was kept");
        assert_eq!(kept, Kept { done: vec![Tool], closed: false });
        assert_eq!(Kept::read(Some(&kept.value())), Some(kept));
    }
}
