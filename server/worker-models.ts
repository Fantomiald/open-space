// The models each external agent last offered (ACP's `model` option), kept in OFFICE_DIR/worker-models.json (0600, written
// atomically) so the launcher lists them before a first session of this run; its other options likewise, in worker-options.json.
import { readFile, rename, writeFile } from 'node:fs/promises';
import { storedOptions } from '../shared/agent-options.ts';
import { isWorkerCli, type WorkerCli, type WorkerModel, type WorkerOption } from '../shared/protocol.ts';
import { asArray, asString, isJson } from './json.ts';


const modelsOf = (raw: unknown): WorkerModel[] =>
  asArray(raw).flatMap((each) => (isJson(each) && asString(each.id) ? [{ id: asString(each.id), name: asString(each.name) || asString(each.id) }] : []));

export class AgentMemory<T> {
  private models: Partial<Record<WorkerCli, T[]>> = {};
  private writes: Promise<void> = Promise.resolve();

  private readonly file: string;
  private readonly read: (raw: unknown) => T[];

  constructor(file: string, read: (raw: unknown) => T[]) { this.file = file; this.read = read; }

  /** What the file holds, for the agents found now only. */
  async load(found: readonly WorkerCli[]): Promise<Partial<Record<WorkerCli, T[]>>> {
    let raw: unknown = {};
    try { raw = JSON.parse(await readFile(this.file, 'utf8')); } catch { /* no file yet, or a broken one: nothing remembered */ }
    this.models = {};
    if (isJson(raw)) {
      for (const [cli, list] of Object.entries(raw)) {
        const models = this.read(list);
        if (isWorkerCli(cli) && found.includes(cli) && models.length) this.models[cli] = models;
      }
    }
    return { ...this.models };
  }

  set(cli: WorkerCli, models: readonly T[]) {
    if (!models.length) return;
    this.models = { ...this.models, [cli]: [...models] };
    this.save();
  }

  forget(cli: WorkerCli) {
    if (!(cli in this.models)) return;
    const { [cli]: _gone, ...rest } = this.models;
    this.models = rest;
    this.save();
  }

  flush(): Promise<void> { return this.writes; }

  private save() {
    const body = JSON.stringify(this.models, null, 2);
    this.writes = this.writes.then(async () => {
      const temporary = `${this.file}.${process.pid}.tmp`;
      await writeFile(temporary, body, { mode: 0o600 });
      await rename(temporary, this.file);
    }).catch(() => {});
  }
}

export class ModelMemory extends AgentMemory<WorkerModel> {
  constructor(file: string) { super(file, modelsOf); }
}

export class OptionMemory extends AgentMemory<WorkerOption> {
  constructor(file: string) { super(file, storedOptions); }
}
