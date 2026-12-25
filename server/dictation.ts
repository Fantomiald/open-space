import { type DictationModel, type DictationProblem, speechType } from '../shared/dictation.ts';
import { dictationEnvironment } from './app-port.ts';
import { ModelProblem, type ModelStore } from './dictation-model.ts';
import { type HelperHost, helperHost } from './helper-host.ts';

const START_MS = 60_000;
const HEAR_MS = 120_000;
const IDLE_MS = 5 * 60_000;

export class ModelMissing extends Error {}

export const dictationHost = (script: string, model: string): HelperHost => helperHost({
  name: 'dictation host', script, timeoutMs: START_MS, environment: () => dictationEnvironment(process.env, model),
  ask: (id, on) => ({ t: 'dictationHost', id, model, on }),
  hears: (news) => (news.t === 'dictationHost' ? news : null),
});

export interface DictationOptions {
  store: Pick<ModelStore, 'ready' | 'total' | 'install'>;
  host: HelperHost;
  log: (message: string, error?: unknown) => void;
  idleMs?: number;
}

export class Dictation {
  private readonly store: DictationOptions['store'];
  private readonly host: HelperHost;
  private readonly log: DictationOptions['log'];
  private readonly idleMs: number;
  private installing: { received: number; abort: AbortController } | null = null;
  private problem: DictationProblem | undefined;
  private address: Promise<string> | null = null;
  private hearing = 0;
  private idle: NodeJS.Timeout | undefined;

  constructor({ store, host, log, idleMs = IDLE_MS }: DictationOptions) {
    this.store = store;
    this.host = host;
    this.log = log;
    this.idleMs = idleMs;
  }

  status(canInstall: boolean): DictationModel {
    const { total } = this.store;
    if (this.installing) return { state: 'installing', total, canInstall, received: this.installing.received };
    if (this.store.ready) return { state: 'ready' };
    return { state: 'missing', total, canInstall, ...(this.problem ? { problem: this.problem } : {}) };
  }

  install(): void {
    if (this.installing || this.store.ready) return;
    const current = { received: 0, abort: new AbortController() };
    this.installing = current;
    this.problem = undefined;
    this.store.install((received) => { current.received = received; }, current.abort.signal).then(
      () => { this.installing = null; this.warm(); },
      (error: unknown) => {
        this.installing = null;
        if (current.abort.signal.aborted) return;
        this.problem = error instanceof ModelProblem ? error.kind : 'network';
        this.log('dictation: cannot install the model', error);
      },
    );
  }

  cancelInstall(): void {
    this.installing?.abort.abort();
  }

  warm(): void {
    if (this.installing || !this.store.ready) return;
    this.listen().catch((error: unknown) => this.log('dictation: cannot start', error));
  }

  async hear(speech: Buffer, rate: number): Promise<string> {
    if (this.installing || !this.store.ready) throw new ModelMissing('the dictation model is not installed');
    this.hearing++;
    try {
      const response = await fetch(await this.listen(), { method: 'POST', body: new Uint8Array(speech), headers: { 'Content-Type': speechType(rate) }, signal: AbortSignal.timeout(HEAR_MS) });
      if (!response.ok) throw new Error(`the dictation host answered ${response.status}`);
      return ((await response.json()) as { text: string }).text;
    } finally {
      this.hearing--;
      this.restLater();
    }
  }

  stop(): void {
    clearTimeout(this.idle);
    this.cancelInstall();
    this.rest();
  }

  private listen(): Promise<string> {
    this.restLater();
    if (!this.address) {
      const forget = () => { if (this.address === starting) this.address = null; };
      const starting: Promise<string> = this.host.start(forget);
      this.address = starting;
      starting.catch(forget);
    }
    return this.address;
  }

  private rest(): void {
    if (!this.address) return;
    this.address = null;
    this.host.stop();
  }

  private restLater(): void {
    clearTimeout(this.idle);
    this.idle = setTimeout(() => { if (this.hearing) this.restLater(); else this.rest(); }, this.idleMs);
    this.idle.unref();
  }
}
