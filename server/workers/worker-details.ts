import type { WorkerCli, WorkerDetails, WorkerLimit, WorkerModel } from '../../shared/protocol.ts';

/** What Settings shows of each agent: the models it offered, its plan and windows from its files, the windows it said live over them. */
export function composeWorkerDetails(
  fromFiles: Partial<Record<WorkerCli, WorkerDetails>>,
  models: Partial<Record<WorkerCli, WorkerModel[]>>,
  live: Partial<Record<WorkerCli, WorkerLimit[]>>,
): Partial<Record<WorkerCli, WorkerDetails>> {
  const clis = new Set([...Object.keys(fromFiles), ...Object.keys(models), ...Object.keys(live)] as WorkerCli[]);
  return Object.fromEntries([...clis].map((cli) => {
    const files = fromFiles[cli];
    const said = live[cli] ?? [];
    return [cli, { ...files, models: models[cli] ?? files?.models ?? [], limits: said.length ? said : files?.limits ?? [] }];
  }));
}
