// The models each external agent last offered (ACP's `model` option), kept in OFFICE_DIR/worker-models.json (0600, written
// atomically) so the launcher lists them before a first session of this run.
import { readFile, rename, writeFile } from 'node:fs/promises';
import { isWorkerCli, type WorkerCli, type WorkerModel } from '../shared/protocol.ts';
import { asArray, asString, isJson } from './json.ts';

type Models = Partial<Record<WorkerCli, WorkerModel[]>>;

const modelsOf = (raw: unknown): WorkerModel[] =>
  asArray(raw).flatMap((each) => (isJson(each) && asString(each.id) ? [{ id: asString(each.id), name: asString(each.name) || asString(each.id) }] : []));

export class ModelMemory {
  private models: Models = {};
  private writes: Promise<void> = Promise.resolve();

  private readonly file: string;

  constructor(file: string) { this.file = file; }

  /** What the file holds, for the agents found now only. */
  async load(found: readonly WorkerCli[]): Promise<Models> {
    let raw: unknown = {};
    try { raw = JSON.parse(await readFile(this.file, 'utf8')); } catch { /* no file yet, or a broken one: nothing remembered */ }
    this.models = {};
    if (isJson(raw)) {
      for (const [cli, list] of Object.entries(raw)) {
        const models = modelsOf(list);
        if (isWorkerCli(cli) && found.includes(cli) && models.length) this.models[cli] = models;
      }
    }
    return { ...this.models };
  }

  set(cli: WorkerCli, models: readonly WorkerModel[]) {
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
