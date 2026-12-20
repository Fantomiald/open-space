import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { OfficeEvent, WorkerCli, WorkerInfo } from '../../shared/protocol.ts';
import { type DelegateRequest, MAX_WORKERS, orphanWorkerIds, parseDelegate, REPORT_MAX, type WorkerHost, Workers, type WorkersDeps, workerReport } from './registry.ts';
import { createEventQueue } from './run.ts';
import type { WorkerDriver, WorkerEvent, WorkerRunOptions } from './types.ts';

interface FakeRun { options: WorkerRunOptions; push(event: WorkerEvent): void; stopped: boolean }

const fakeDriver = (cli: WorkerCli) => {
  const runs: FakeRun[] = [];
  const driver: WorkerDriver = {
    cli,
    run(options) {
      const queue = createEventQueue();
      const run: FakeRun = { options, push: (event) => queue.push(event), stopped: false };
      runs.push(run);
      return {
        events: queue,
        stop() {
          run.stopped = true;
          queue.push({ t: 'end', ok: false, text: '', error: 'stopped', files: [], denied: 0 });
        },
      };
    },
  };
  return { driver, runs };
};

interface FakeHost extends WorkerHost { recorded: OfficeEvent[]; sent: string[]; workersNow: WorkerInfo[] }

const fakeHost = (overrides: { untrusted?: boolean; names?: string[] } = {}): FakeHost => {
  const host: FakeHost = {
    recorded: [],
    sent: [],
    workersNow: [],
    info: () => ({ cwd: '/work', workers: host.workersNow, ...overrides }),
    record: (event) => host.recorded.push(event),
    setWorkers: (list) => {
      host.workersNow = list;
    },
    send: (text) => host.sent.push(text),
  };
  return host;
};

const until = async (condition: () => boolean) => {
  for (let tries = 0; tries < 500; tries++) {
    if (condition()) return;
    await new Promise((resolve) => setImmediate(resolve));
  }
  assert.fail('condition never met');
};

const setup = (options: { host?: FakeHost; fingerprints?: string[]; deps?: Partial<WorkersDeps> } = {}) => {
  const host = options.host ?? fakeHost();
  const codex = fakeDriver('codex');
  const gemini = fakeDriver('gemini');
  const prints = [...(options.fingerprints ?? [])];
  let hostAlive = true;
  let ids = 0;
  const workers = new Workers({
    host: (sessionId) => (sessionId === 's1' && hostAlive ? host : undefined),
    drivers: () => ({ codex: codex.driver, gemini: gemini.driver }),
    model: () => '',
    fingerprint: async () => prints.shift() ?? '',
    controlFiles: async () => new Map(),
    now: () => 1000,
    newId: () => `w${++ids}`,
    ...options.deps,
  });
  return { workers, host, codex, gemini, forget: () => { hostAlive = false; } };
};

const review = (worker: WorkerCli = 'codex'): DelegateRequest => ({ worker, kind: 'review', task: 'relis', scope: { uncommitted: true } });
const task = (worker: WorkerCli = 'codex'): DelegateRequest => ({ worker, kind: 'task', task: 'écris', scope: { uncommitted: true } });

const started = (result: ReturnType<Workers['delegate']>) => {
  assert.ok(!('error' in result), JSON.stringify(result));
  return result;
};

const hire = (id: string, worker?: WorkerCli): OfficeEvent => ({ k: 'hire', id, type: 'review', name: 'Bob', task: 't', prompt: 't', ...(worker ? { worker } : {}) });
const leave = (who: string): OfficeEvent => ({ k: 'leave', who, ok: true, tokens: 0, tools: 0, ms: 0 });

describe('parseDelegate', () => {
  it('defaults to uncommitted, refuses a bad ref, an unknown worker or an empty task', () => {
    assert.deepEqual(parseDelegate({ worker: 'codex', kind: 'review', task: 'x' }), { worker: 'codex', kind: 'review', task: 'x', scope: { uncommitted: true } });
    assert.ok('error' in parseDelegate({ worker: 'codex', kind: 'review', task: 'x', scope: { base: '--output=/tmp/a' } }));
    assert.ok('error' in parseDelegate({ worker: 'claude', kind: 'task', task: 'x' }));
    assert.ok('error' in parseDelegate({ worker: 'gemini', kind: 'task', task: '  ' }));
  });

  it('keeps a model and a valid base or commit, refuses an unknown kind', () => {
    assert.deepEqual(parseDelegate({ worker: 'gemini', kind: 'review', task: 'x', model: 'm', scope: { base: 'main' } }), { worker: 'gemini', kind: 'review', task: 'x', model: 'm', scope: { base: 'main' } });
    assert.deepEqual(parseDelegate({ worker: 'codex', kind: 'review', task: 'x', scope: { commit: 'abc123' } }), { worker: 'codex', kind: 'review', task: 'x', scope: { commit: 'abc123' } });
    assert.ok('error' in parseDelegate({ worker: 'codex', kind: 'deploy', task: 'x' }));
    assert.ok('error' in parseDelegate({ worker: 'codex', kind: 'task', task: 'x', model: 3 }));
    assert.ok('error' in parseDelegate({ worker: 'codex', kind: 'task', task: 'x', model: '--dangerously-bypass-approvals-and-sandbox' }));
    assert.ok('error' in parseDelegate({ worker: 'gemini', kind: 'task', task: 'x', model: 'm x' }));
    assert.equal((parseDelegate({ worker: 'codex', kind: 'task', task: 'x', model: 'gpt-5.1-codex' }) as DelegateRequest).model, 'gpt-5.1-codex');
  });
});

describe('Workers.delegate', () => {
  it('refuses an untrusted session, a missing worker, a 4th worker, a 2nd write task', () => {
    const untrusted = setup({ host: fakeHost({ untrusted: true }) });
    assert.ok('error' in untrusted.workers.delegate('s1', review()));
    assert.equal(untrusted.codex.runs.length, 0);

    const missing = setup({ deps: { drivers: () => ({ codex: fakeDriver('codex').driver }) } });
    assert.ok('error' in missing.workers.delegate('s1', review('gemini')));

    const gone = setup();
    assert.ok('error' in gone.workers.delegate('nope', review()));

    const full = setup();
    for (let index = 0; index < MAX_WORKERS; index++) started(full.workers.delegate('s1', review()));
    assert.ok('error' in full.workers.delegate('s1', review('gemini')));
    assert.equal(full.workers.list('s1').length, MAX_WORKERS);

    const writer = setup();
    started(writer.workers.delegate('s1', task()));
    assert.ok('error' in writer.workers.delegate('s1', task('gemini')));
    assert.equal(writer.gemini.runs.length, 0);
  });

  it('a review and a task can run together, two reviews too', async () => {
    const { workers, codex, gemini } = setup();
    started(workers.delegate('s1', task()));
    started(workers.delegate('s1', review('gemini')));
    started(workers.delegate('s1', review('gemini')));
    await until(() => codex.runs.length === 1 && gemini.runs.length === 2);
    assert.equal(workers.list('s1').length, 3);
  });

  it('a worker writes hire, acts and leave into the host, and sends one report', async () => {
    const { workers, host, codex } = setup();
    const { id, name } = started(workers.delegate('s1', task()));
    assert.equal(name, 'Codex');
    assert.equal(host.workersNow.length, 1);
    await until(() => codex.runs.length === 1);
    const run = codex.runs[0];
    run.push({ t: 'act', id: 'i1', tool: 'Bash', detail: 'ls' });
    run.push({ t: 'act_done', id: 'i1', ok: true });
    run.push({ t: 'say', text: 'je regarde' });
    run.push({ t: 'end', ok: true, text: 'fait', files: ['calc.py'], denied: 0, cost: { amount: 0.0312, currency: 'USD' } });
    await until(() => host.recorded.some((event) => event.k === 'leave'));
    assert.deepEqual(host.recorded.map((event) => event.k), ['hire', 'act', 'act_done', 'say', 'report', 'leave']);
    assert.equal(host.recorded[0].k === 'hire' && host.recorded[0].worker, 'codex');
    const last = host.recorded.at(-1);
    assert.deepEqual(last, { k: 'leave', who: id, ok: true, tokens: 0, tools: 1, ms: 0 });
    assert.equal(host.sent.length, 1);
    assert.match(host.sent[0], /calc\.py/);
    assert.match(host.sent[0], /fait/);
    assert.match(host.sent[0], /0\.03 USD/);
    assert.deepEqual(host.workersNow, []);
  });

  it('act ids are prefixed with the worker id so two workers never collide', async () => {
    const { workers, host, codex } = setup();
    const { id } = started(workers.delegate('s1', review()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'act', id: 'item_1', tool: 'Bash', detail: 'ls' });
    codex.runs[0].push({ t: 'act_done', id: 'item_1', ok: true });
    await until(() => host.recorded.some((event) => event.k === 'act_done'));
    const act = host.recorded.find((event) => event.k === 'act');
    const done = host.recorded.find((event) => event.k === 'act_done');
    assert.equal(act?.k === 'act' && act.id, `${id}:item_1`);
    assert.equal(done?.k === 'act_done' && done.id, `${id}:item_1`);
    assert.equal(act?.k === 'act' && act.who, id);
  });

  it('passes the model of the request, else the settings one', async () => {
    const { workers, codex } = setup({ deps: { model: () => 'from-settings' } });
    started(workers.delegate('s1', { ...review(), model: 'asked' }));
    started(workers.delegate('s1', review()));
    await until(() => codex.runs.length === 2);
    assert.equal(codex.runs[0].options.model, 'asked');
    assert.equal(codex.runs[1].options.model, 'from-settings');
  });

  it('a failed run sends a failure report', async () => {
    const { workers, host, codex } = setup();
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: false, text: '', error: 'boom', files: [], denied: 0 });
    await until(() => host.sent.length === 1);
    assert.match(host.sent[0], /boom/);
    const last = host.recorded.at(-1);
    assert.equal(last?.k === 'leave' && last.ok, false);
  });

  it('a driver that throws at start still sends a failure report and leaves', async () => {
    const broken: WorkerDriver = {
      cli: 'codex',
      run() {
        throw new Error('spawn ENOENT');
      },
    };
    const { workers, host } = setup({ deps: { drivers: () => ({ codex: broken }) } });
    started(workers.delegate('s1', task()));
    await until(() => host.recorded.some((event) => event.k === 'leave'));
    assert.equal(host.sent.length, 1);
    assert.match(host.sent[0], /spawn ENOENT/);
    assert.deepEqual(workers.list('s1'), []);
  });

  it('a run that fails inside the registry is stopped and still reports its failure', async () => {
    const { workers, host, codex } = setup({ deps: { model: () => { throw new Error('settings unreadable'); } } });
    started(workers.delegate('s1', task()));
    await until(() => host.recorded.some((event) => event.k === 'leave'));
    assert.equal(codex.runs.length, 0);
    assert.equal(host.sent.length, 1);
    assert.match(host.sent[0], /settings unreadable/);
    assert.deepEqual(host.recorded.map((event) => event.k), ['hire', 'report', 'leave']);
    assert.deepEqual(workers.list('s1'), []);
  });

  it('stopSession kills the run and sends nothing', async () => {
    const { workers, host, codex } = setup();
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    workers.stopSession('s1');
    assert.equal(codex.runs[0].stopped, true);
    await until(() => host.recorded.some((event) => event.k === 'leave'));
    assert.deepEqual(host.sent, []);
    assert.deepEqual(workers.list('s1'), []);
  });

  it('stop ends one worker by id, and says false for an unknown one', async () => {
    const { workers, host, codex } = setup();
    const first = started(workers.delegate('s1', review()));
    started(workers.delegate('s1', review()));
    await until(() => codex.runs.length === 2);
    assert.equal(workers.stop('s1', 'nope'), false);
    assert.equal(workers.stop('s1', first.id), true);
    await until(() => workers.list('s1').length === 1);
    assert.equal(codex.runs[0].stopped, true);
    assert.equal(codex.runs[1].stopped, false);
    assert.deepEqual(host.sent, []);
    workers.stopAll();
    assert.equal(codex.runs[1].stopped, true);
  });

  it('a host that vanished mid-run (session forgotten) gets nothing and nothing throws', async () => {
    const { workers, host, codex, forget } = setup();
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    const before = host.recorded.length;
    forget();
    codex.runs[0].push({ t: 'say', text: 'seul' });
    codex.runs[0].push({ t: 'end', ok: true, text: 'fini', files: [], denied: 0 });
    await until(() => workers.list('s1').length === 0);
    assert.equal(host.recorded.length, before);
    assert.deepEqual(host.sent, []);
  });

  it('a send that throws is caught', async () => {
    const host = fakeHost();
    host.send = () => {
      throw new Error('socket closed');
    };
    const { workers, codex } = setup({ host });
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: true, text: 'fini', files: [], denied: 0 });
    await until(() => host.recorded.some((event) => event.k === 'leave'));
  });

  it('the review fingerprint warning tops the report when the folder moved', async () => {
    const { workers, host, codex } = setup({ fingerprints: ['a', 'b'] });
    started(workers.delegate('s1', review()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: true, text: 'rien à signaler', files: [], denied: 0 });
    await until(() => host.sent.length === 1);
    const [, warning] = host.sent[0].split('\n\n');
    assert.ok(warning.length > 0);
    assert.doesNotMatch(warning, /rien à signaler/);
    assert.match(host.sent[0], /rien à signaler/);
  });

  it('a review whose folder did not move has no warning', async () => {
    const { workers, host, codex } = setup({ fingerprints: ['a', 'a'] });
    started(workers.delegate('s1', review()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: true, text: 'rien à signaler', files: [], denied: 0 });
    await until(() => host.sent.length === 1);
    assert.equal(host.sent[0].split('\n\n')[1], 'rien à signaler');
  });

  it('a task that touched the git hooks or the agent settings says so right under the title', async () => {
    const snapshots = [new Map([['.git/config', 'a']]), new Map([['.git/config', 'b'], ['.git/hooks/pre-commit', 'c']])];
    const { workers, host, codex } = setup({ deps: { controlFiles: async () => snapshots.shift() ?? new Map() } });
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: true, text: 'fait', files: ['calc.py', '.claude/settings.json'], denied: 0 });
    await until(() => host.sent.length === 1);
    const warning = host.sent[0].split('\n\n')[1];
    assert.match(warning, /\.claude\/settings\.json/);
    assert.match(warning, /\.git\/config/);
    assert.match(warning, /\.git\/hooks\/pre-commit/);
    assert.doesNotMatch(warning, /calc\.py/);
  });

  it('a task that left the control files alone has no such warning', async () => {
    const { workers, host, codex } = setup({ deps: { controlFiles: async () => new Map([['.git/config', 'a']]) } });
    started(workers.delegate('s1', task()));
    await until(() => codex.runs.length === 1);
    codex.runs[0].push({ t: 'end', ok: true, text: 'fait', files: [], denied: 0 });
    await until(() => host.sent.length === 1);
    assert.equal(host.sent[0].split('\n\n')[1], 'fait');
  });

  it('names skip the sub-agents and workers already in the session', () => {
    const { workers } = setup({ host: fakeHost({ names: ['Codex'] }) });
    assert.equal(started(workers.delegate('s1', review())).name, 'Codex 2');
    assert.equal(started(workers.delegate('s1', review())).name, 'Codex 3');
  });
});

describe('workerReport', () => {
  it('clips at 8000 characters and counts denied commands', () => {
    const text = workerReport({ name: 'Ada', cli: 'gemini', kind: 'task', ok: true, text: 'x'.repeat(20_000), files: ['a.ts'], denied: 2, moved: false });
    assert.ok(text.length <= REPORT_MAX + 500);
    assert.match(text, /2/);
    assert.match(text, /a\.ts/);
    assert.match(text, /Ada/);
  });
});

describe('orphanWorkerIds', () => {
  it('finds worker hires without a leave', () => {
    assert.deepEqual(orphanWorkerIds([hire('w1', 'codex'), hire('w2', 'gemini'), leave('w2'), hire('s1')]), ['w1']);
  });
});
