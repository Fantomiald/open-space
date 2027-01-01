use crate::protocol::{PermissionMode, TeamWait};
use crate::rules::teams::{is_downstream, parse_team_input};
use crate::state::teams::templates::{Base, team_of};
use crate::words::{self, t};

fn base() -> Base {
    Base { cwd: "/work".into(), permission_mode: PermissionMode::Auto }
}

#[test]
fn every_template_is_a_pipeline_that_can_be_created_as_it_is() {
    for language in ["fr", "en"] {
        words::follow(Some(language));
        for template in t().teams.templates {
            let team = team_of(template.id, base()).expect("a pipeline");
            assert_eq!(parse_team_input(&serde_json::json!(team)).map(|parsed| parsed.members), Ok(team.members.clone()), "{language} {}", template.id);
            assert!(
                team.members.len() > 4 && team.members.iter().all(|member| member.prompt.len() > 120 && !member.job.is_empty() && member.provider.is_none()),
                "{}",
                template.id
            );
            for member in &team.members {
                for from in member.after_ko.iter().flatten() {
                    assert!(is_downstream(&team.members, &member.id, from), "{}: a KO goes back to who did the work", template.id);
                }
                assert!(member.wait.as_ref().is_none_or(|wait| matches!(wait, TeamWait::You { label: Some(label) } if !label.is_empty())));
            }
        }
    }
    assert!(team_of("none", base()).is_none());
}

#[test]
fn it_names_no_agent_and_follows_the_default_one() {
    let team = team_of("ticket", base()).expect("a pipeline");
    assert!(team.lead.provider.is_none() && team.lead.model.is_empty());
    assert!(team.members.iter().all(|member| member.provider.is_none() && member.model.is_empty()));
}
