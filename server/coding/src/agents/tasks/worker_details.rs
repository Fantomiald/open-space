//! What Settings shows of each agent (worker-details.ts).

use shared::types::{Record, WorkerDetails, WorkerLimit, WorkerModel, WorkerOption};

/// The models it offered, its plan and windows from its files, the windows it said live over them.
pub fn compose_worker_details(
    from_files: &Record<WorkerDetails>,
    models: &Record<Vec<WorkerModel>>,
    live: &Record<Vec<WorkerLimit>>,
    options: &Record<Vec<WorkerOption>>,
) -> Record<WorkerDetails> {
    let clis = from_files.iter().map(|(cli, _)| cli).chain(models.iter().map(|(cli, _)| cli)).chain(live.iter().map(|(cli, _)| cli)).chain(options.iter().map(|(cli, _)| cli));
    let details = clis.map(|cli| {
        let files = from_files.get(cli);
        let detail = WorkerDetails {
            models: models.get(cli).or(files.map(|files| &files.models)).cloned().unwrap_or_default(),
            limits: live.get(cli).filter(|said| !said.is_empty()).or(files.map(|files| &files.limits)).cloned().unwrap_or_default(),
            plan: files.and_then(|files| files.plan.clone()),
            options: options.get(cli).filter(|offered| !offered.is_empty()).cloned().or_else(|| files.and_then(|files| files.options.clone())),
            sign_in: None,
        };
        (cli.to_owned(), detail)
    });
    details.collect()
}

#[cfg(test)]
mod tests {
    use shared::types::Num;

    use super::*;

    fn window(percent: f64, resets_at: f64) -> WorkerLimit {
        WorkerLimit { percent: Num(percent), window_minutes: Num(300.0), resets_at: Num(resets_at) }
    }

    fn codex<V>(value: V) -> Record<V> {
        [("codex".to_owned(), value)].into_iter().collect()
    }

    fn files(plan: Option<&str>) -> Record<WorkerDetails> {
        codex(WorkerDetails { models: Vec::new(), limits: vec![window(10.0, 1.0)], plan: plan.map(str::to_owned), options: None, sign_in: None })
    }

    /// takes the windows an agent said live over the ones read from its files, and keeps the plan and the models
    #[test]
    fn takes_the_live_windows_and_keeps_the_plan_and_models() {
        let model = WorkerModel { id: "m".into(), name: "M".into() };
        let details = compose_worker_details(&files(Some("Plus")), &codex(vec![model.clone()]), &codex(vec![window(40.0, 2.0)]), &Record::default());
        assert_eq!(details.get("codex"), Some(&WorkerDetails { models: vec![model], limits: vec![window(40.0, 2.0)], plan: Some("Plus".into()), options: None, sign_in: None }));
    }

    /// shows the live windows of an agent whose files say nothing
    #[test]
    fn shows_the_live_windows_of_an_agent_without_files() {
        let details = compose_worker_details(&Record::default(), &Record::default(), &codex(vec![window(40.0, 2.0)]), &Record::default());
        assert_eq!(details.get("codex"), Some(&WorkerDetails { models: Vec::new(), limits: vec![window(40.0, 2.0)], plan: None, options: None, sign_in: None }));
    }

    /// falls back on the files while no live window came
    #[test]
    fn falls_back_on_the_files() {
        let details = compose_worker_details(&files(None), &Record::default(), &Record::default(), &Record::default());
        assert_eq!(details.get("codex").unwrap().limits, [window(10.0, 1.0)]);
    }
}
