//! The pipelines offered to start from (`src/state/team-templates.ts`). Their words and who works after whom come with
//! the words: `shared/pipeline-templates.ts`.

use super::edit::new_member;
use crate::protocol::{Finish, PermissionMode, TeamInput, TeamLead, TeamMember, TeamWait};
use crate::rules::js;
use crate::words::t;

/// `MAX_NOTE` of the page.
const MAX_NOTE: usize = 120;

/// What a pipeline made from a template starts from.
pub struct Base {
    pub cwd: String,
    pub permission_mode: PermissionMode,
}

fn listed(ids: &str) -> impl Iterator<Item = &str> {
    ids.split(' ').filter(|id| !id.is_empty())
}

/// A pipeline ready to be created from the template `id`.
pub fn team_of(id: &str, base: Base) -> Option<TeamInput> {
    let words = &t().teams;
    let template = words.templates.iter().find(|template| template.id == id)?;
    let own: Vec<_> = words.template_steps.iter().filter(|step| step.template == id).collect();
    let placed = |ids: &str| -> Vec<String> { listed(ids).filter_map(|id| own.iter().position(|step| step.id == id)).map(|at| format!("m{}", at + 1)).collect() };
    let mut team = super::edit::new_team_input(&base.cwd, base.permission_mode);
    (team.name, team.note) = (template.name.to_owned(), js::slice(template.about, 0, MAX_NOTE));
    team.lead = TeamLead { name: words.lead.to_owned(), prompt: template.lead.to_owned(), ..team.lead };
    for (at, step) in own.iter().enumerate() {
        let after_ko = placed(step.ko);
        let member = TeamMember {
            id: format!("m{}", at + 1),
            job: step.job.to_owned(),
            prompt: step.prompt.to_owned(),
            after: placed(step.after),
            after_ko: (!after_ko.is_empty()).then_some(after_ko),
            wait: (!step.go.is_empty()).then(|| TeamWait::You { label: Some(step.go.to_owned()) }),
            finish: Some(Finish::Verdict),
            ..new_member(&team, step.name)
        };
        team.members.push(member);
    }
    Some(team)
}
