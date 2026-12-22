import type { WorkerCli, WorkerDetails, WorkerLimit, WorkerModel, WorkerOption } from '../../shared/protocol.ts';

/** What Settings shows of each agent: the models it offered, its plan and windows from its files, the windows it said live over them. */
export function composeWorkerDetails(
  fromFiles: Partial<Record<WorkerCli, WorkerDetails>>,
  models: Partial<Record<WorkerCli, WorkerModel[]>>,
  live: Partial<Record<WorkerCli, WorkerLimit[]>>,
  options: Partial<Record<WorkerCli, WorkerOption[]>> = {},
): Partial<Record<WorkerCli, WorkerDetails>> {
  const clis = new Set([...Object.keys(fromFiles), ...Object.keys(models), ...Object.keys(live), ...Object.keys(options)] as WorkerCli[]);
  return Object.fromEntries([...clis].map((cli) => {
    const files = fromFiles[cli];
    const said = live[cli] ?? [];
    return [cli, { ...files, models: models[cli] ?? files?.models ?? [], limits: said.length ? said : files?.limits ?? [], ...(options[cli]?.length ? { options: options[cli] } : {}) }];
  }));
}
