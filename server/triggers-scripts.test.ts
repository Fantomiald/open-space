import assert from 'node:assert/strict';
import { copyFileSync, mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import type { SessionInfo } from '../shared/protocol.ts';
import type { TriggerScript } from '../shared/scripts.ts';
import { DEFAULT_TRIGGER, KEPT_RUNS, type Trigger, type TriggerInput, type TriggerRun } from '../shared/triggers.ts';
import { st } from './i18n/index.ts';
import { createScripts, ScriptRefused, type RunScript, type ScriptRequest, type ScriptResult } from './scripts.ts';
import { createShellRunner } from './shell.ts';
import { Triggers } from './triggers.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'triggers-scripts-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

async function until(check: () => boolean) {
  const deadline = Date.now() + 5000;
  while (!check()) {
    if (Date.now() > deadline) assert.fail(`still waiting for ${check}`);
    await new Promise((resolve) => setTimeout(resolve, 2));
  }
}

const condition = (fields: Partial<TriggerScript> = {}): TriggerScript => ({ command: 'check-news', minutes: 5, keys: [], cwd: '', ...fields });
const scriptOnly = (fields: Partial<TriggerScript> = {}) => condition({ only: true, ...fields });
const input = (fields: Partial<TriggerInput> = {}): TriggerInput => ({ ...DEFAULT_TRIGGER, name: 'News', cwd: '/work/app', prompt: 'Read the news.', script: condition(), ...fields });
const result = (fields: Partial<ScriptResult> = {}): ScriptResult => ({ code: 0, ms: 12, output: '', stdout: '', ...fields });

function setup(runScript?: RunScript, file = path.join(mkdtempSync(path.join(base, 'office-')), 'triggers.json')) {
  const requests: ScriptRequest[] = [];
  const pending: ((value: ScriptResult) => void)[] = [];
  const started: { trigger: Trigger; prompt: string }[] = [];
  const told: TriggerRun[] = [];
  const failures: TriggerRun[] = [];
  const pause = { on: false };
  let now = new Date(2026, 10, 9, 8, 0, 5).getTime();
  let count = 0;
  const triggers = new Triggers({
    file,
    start: async (trigger, prompt) => {
      started.push({ trigger, prompt });
      return { id: `session-${++count}` } as SessionInfo;
    },
    sessionState: () => null,
    // a script that ends when the test says so, or as stopped when its signal does
    runScript: runScript ?? ((request) => new Promise((resolve) => {
      requests.push(request);
      pending.push(resolve);
      request.signal?.addEventListener('abort', () => resolve(result({ code: null, stopped: true })), { once: true });
    })),
    paused: () => pause.on,
    onRunEnd: (_trigger, run) => told.push({ ...run }),
    onScriptFailed: (_trigger, run) => failures.push({ ...run }),
    allowedFolder: (cwd) => (cwd.startsWith('/work/') || cwd.startsWith(base) ? cwd : null),
    hasTeam: (id) => id === 'pipeline1',
    onChange: () => {},
    log: () => {},
    now: () => now,
  });
  const add = async (fields: Partial<TriggerInput> = {}) => {
    const saved = await triggers.save(undefined, input(fields));
    assert.ok('trigger' in saved, JSON.stringify(saved));
    return saved.trigger;
  };
  const runOf = (id: string) => triggers.recentRuns().find((run) => run.id === id);
  /** ends the oldest script still running, and waits for what follows it */
  const end = async (run: TriggerRun, value: Partial<ScriptResult> = {}) => {
    await until(() => pending.length > 0);
    pending.shift()!(result(value));
    await until(() => !['script', 'queued'].includes(runOf(run.id)?.outcome ?? 'gone'));
    return runOf(run.id)!;
  };
  return { triggers, file, requests, pending, started, told, failures, pause, add, runOf, end, setNow: (next: number) => { now = next; } };
}

/** a script's end is stored after its run changes */
const settled = () => new Promise((resolve) => setTimeout(resolve, 30));

describe('a trigger with a condition', () => {
  it('answers at once, before its script ends, then starts the session when the script says go', async () => {
    const { triggers, requests, started, add, end } = setup();
    const trigger = await add();
    const run = await triggers.fire(trigger.id, 'webhook', '{"a":1}');
    assert.equal(run.outcome, 'script');
    assert.equal(started.length, 0);
    assert.equal(requests.length, 1);
    const done = await end(run);
    assert.equal(done.outcome, 'started');
    assert.equal(done.sessionId, 'session-1');
    assert.equal(started.length, 1);
    assert.ok(started[0].prompt.includes('"a": 1'), 'the webhook data is still given to the session');
  });

  it('runs the script in its folder, with its keys and time limit, and the data on stdin only', async () => {
    const { triggers, requests, add, end } = setup();
    const trigger = await add({ script: condition({ keys: ['API_TOKEN'], cwd: '/work/tools' }) });
    const body = '"; rm -rf x';
    const run = await triggers.fire(trigger.id, 'webhook', body);
    const [request] = requests;
    assert.equal(request.command, 'check-news', 'the data is never put in the command');
    assert.equal(request.input, body);
    assert.equal(request.cwd, '/work/tools');
    assert.equal(request.minutes, 5);
    assert.deepEqual(request.keys, ['API_TOKEN']);
    assert.deepEqual(request.owner, { kind: 'trigger', id: trigger.id });
    await end(run);
    const plain = await add({ name: 'Other' });
    await end(await triggers.fire(plain.id, 'cron'));
    assert.equal(requests.length, 2);
  });

  it('gives the trigger\'s folder and an empty stdin when nothing else is said', async () => {
    const { triggers, requests, add, end } = setup();
    const run = await triggers.fire((await add()).id, 'cron');
    assert.equal(requests[0].cwd, '/work/app');
    assert.equal(requests[0].input, '');
    await end(run);
  });

  it('gives what the script wrote to the session, as data, only when asked to', async () => {
    const { triggers, started, add, end } = setup();
    const give = await add({ script: condition({ give: true }) });
    await end(await triggers.fire(give.id, 'cron'), { stdout: 'two new tickets', output: 'two new tickets\nsome noise' });
    const tag = /<(script-output-[0-9a-f]{12})>\ntwo new tickets\n<\/\1>/.exec(started[0].prompt)?.[1];
    assert.ok(tag, started[0].prompt);
    assert.ok(started[0].prompt.startsWith(`Read the news.\n\n${st.prompt.scriptOutput(tag)}`));
    const silent = await add({ name: 'Other' });
    await end(await triggers.fire(silent.id, 'cron'), { stdout: 'two new tickets' });
    assert.equal(started[1].prompt, 'Read the news.');
    await end(await triggers.fire(give.id, 'cron'), { stdout: '  \n' });
    assert.equal(started[2].prompt, 'Read the news.', 'nothing written, no empty block');
  });

  it('starts only on 0: 118 is skipped, any other code, a timeout and a stop are not', async () => {
    const { triggers, started, told, add, end } = setup();
    const trigger = await add();
    const cases: [Partial<ScriptResult>, TriggerRun['outcome']][] = [
      [{ code: 0 }, 'started'], [{ code: 118 }, 'skipped'], [{ code: 1 }, 'failed'], [{ code: 127 }, 'failed'],
      [{ code: null, timedOut: true }, 'failed'], [{ code: null, stopped: true }, 'cancelled'],
    ];
    for (const [value, outcome] of cases) {
      const done = await end(await triggers.fire(trigger.id, 'cron'), value);
      assert.equal(done.outcome, outcome, JSON.stringify(value));
    }
    assert.equal(started.length, 1);
    assert.equal(told.length, 0);
  });

  it('says why: nothing to do, the code and the end of the output, or the time limit', async () => {
    const { triggers, add, end } = setup();
    const trigger = await add();
    assert.equal((await end(await triggers.fire(trigger.id, 'cron'), { code: 118 })).error, st.triggers.scriptNothing);
    const output = `${'x'.repeat(1000)}\ncurl: (6) no such host`;
    const failed = await end(await triggers.fire(trigger.id, 'cron'), { code: 6, output });
    assert.ok(failed.error);
    assert.ok(failed.error.startsWith(st.triggers.scriptFailed(6, '')), failed.error);
    assert.ok(failed.error.endsWith('curl: (6) no such host'));
    assert.ok(failed.error.length <= 300, 'kept whole by a reload');
    const late = await end(await triggers.fire(trigger.id, 'cron'), { code: null, timedOut: true, output: 'still waiting' });
    assert.equal(late.error, `${st.triggers.scriptTimedOut(5)}\nstill waiting`);
  });

  it('tells the first failure in a row, after a reload too, and again once it had worked', async () => {
    const { triggers, file, failures, add, end } = setup();
    const trigger = await add();
    const other = await add({ name: 'Other' });
    const fire = async (value: Partial<ScriptResult>, id = trigger.id) => end(await triggers.fire(id, 'cron'), value);
    const first = await fire({ code: 1, output: 'no network' });
    assert.deepEqual(failures.map((run) => run.id), [first.id]);
    assert.match(failures[0]!.error!, /no network/);
    await fire({ code: null, timedOut: true });
    await fire({ code: null, stopped: true });
    await fire({ code: 1 });
    assert.equal(failures.length, 1, 'a stop in between says nothing of it');
    await fire({ code: 1 }, other.id);
    assert.equal(failures.length, 2, 'each trigger has its own');
    await settled();
    const reloaded = `${file}.reloaded`;
    copyFileSync(file, reloaded);
    const again = setup(undefined, reloaded);
    await again.triggers.load();
    await again.end(await again.triggers.fire(trigger.id, 'cron'), { code: 1 });
    assert.equal(again.failures.length, 0);
    await fire({ code: 118 });
    await fire({ code: 1 });
    assert.equal(failures.length, 3, 'nothing to do is a check that worked');
  });

  it('tells a script that could not start, alone too', async () => {
    const { triggers, failures, add, runOf } = setup(async () => { throw new ScriptRefused('key', 'english', 'API_TOKEN'); });
    const alone = await add({ script: scriptOnly() });
    const run = await triggers.fire(alone.id, 'cron');
    await until(() => runOf(run.id)?.outcome === 'failed');
    assert.deepEqual(failures.map((each) => each.error), [st.scripts.missingKey('API_TOKEN')]);
  });

  it('names the key that is missing, or the folder', async () => {
    let refusal = new ScriptRefused('key', 'english', 'API_TOKEN');
    const { triggers, started, add, runOf } = setup(async () => { throw refusal; });
    const trigger = await add();
    const keyless = await triggers.fire(trigger.id, 'cron');
    await until(() => runOf(keyless.id)?.outcome === 'failed');
    assert.equal(runOf(keyless.id)?.error, st.scripts.missingKey('API_TOKEN'));
    refusal = new ScriptRefused('folder', 'english');
    const lost = await triggers.fire(trigger.id, 'cron');
    await until(() => runOf(lost.id)?.outcome === 'failed');
    assert.equal(runOf(lost.id)?.error, st.scripts.folder);
    assert.equal(started.length, 0);
  });

  it('counts while its script runs: a cron never runs two, a webhook three at most', async () => {
    const { triggers, requests, add, end, runOf } = setup();
    const cron = await add();
    const first = await triggers.fire(cron.id, 'cron');
    assert.equal((await triggers.fire(cron.id, 'cron')).outcome, 'skipped');
    await end(first);
    const hook = await add({ kind: 'webhook', name: 'Hook' });
    const runs: TriggerRun[] = [];
    for (let index = 0; index < 4; index++) runs.push(await triggers.fire(hook.id, 'webhook', `${index}`));
    assert.deepEqual(runs.map((run) => run.outcome), ['script', 'script', 'script', 'queued']);
    assert.equal(requests.length, 4);
    await end(runs[0], { code: 118 });
    triggers.drain();
    await until(() => runOf(runs[3].id)?.outcome === 'script');
    assert.equal(requests.at(-1)?.input, '3');
  });

  it('starts nothing when the trigger was deleted, paused, turned off or changed meanwhile', async () => {
    const { triggers, started, pause, add, end, pending, runOf } = setup();
    const gone = await add();
    const removed = await triggers.fire(gone.id, 'cron');
    await triggers.remove(gone.id);
    await settled();
    assert.equal(pending.length, 1);
    assert.equal(runOf(removed.id), undefined, 'a deleted trigger keeps no run');
    pending.length = 0;

    const trigger = await add();
    const paused = await triggers.fire(trigger.id, 'cron');
    pause.on = true;
    assert.equal((await end(paused)).error, st.triggers.paused);
    pause.on = false;

    const off = await triggers.fire(trigger.id, 'cron');
    await triggers.save(trigger.id, { ...input(), enabled: false });
    assert.equal((await end(off)).error, st.triggers.disabled);

    await triggers.save(trigger.id, input());
    const changed = await triggers.fire(trigger.id, 'cron');
    await triggers.save(trigger.id, input({ script: condition({ command: 'rm -rf x' }) }));
    const done = await end(changed);
    assert.equal(done.outcome, 'failed');
    assert.equal(done.error, st.triggers.changedWhileWaiting);
    assert.equal(started.length, 0);
  });

  it('starts a run asked by hand on a trigger that is off', async () => {
    const { triggers, add, end } = setup();
    const trigger = await add({ enabled: false });
    assert.equal((await end(await triggers.fire(trigger.id, 'manual'))).outcome, 'started');
  });

  it('turns a one-off trigger off only when the script says go', async () => {
    const { triggers, add, end } = setup();
    const trigger = await add({ once: true });
    await end(await triggers.fire(trigger.id, 'cron'), { code: 118 });
    assert.equal(triggers.get(trigger.id)?.enabled, true);
    await end(await triggers.fire(trigger.id, 'cron'), { code: 1 });
    assert.equal(triggers.get(trigger.id)?.enabled, true);
    assert.equal((await end(await triggers.fire(trigger.id, 'cron'))).outcome, 'started');
    assert.equal(triggers.get(trigger.id)?.enabled, false);
  });

  it('starts a one-off webhook trigger once, even when two calls say go', async () => {
    const { triggers, started, add, end } = setup();
    const trigger = await add({ once: true, kind: 'webhook' });
    const first = await triggers.fire(trigger.id, 'webhook', 'a');
    const second = await triggers.fire(trigger.id, 'webhook', 'b');
    await end(first);
    assert.equal((await end(second)).outcome, 'failed');
    assert.equal(started.length, 1);
  });

  it('is left out of a test run', async () => {
    const { triggers, requests, started, add } = setup();
    const run = await triggers.fire((await add()).id, 'test');
    assert.equal(run.outcome, 'started');
    assert.equal(requests.length, 0);
    assert.equal(started.length, 1);
  });
});

describe('a trigger that only runs a script', () => {
  it('ends as succeeded or errored with what the script gave, kept after a reload', async () => {
    const { triggers, file, started, told, add, end } = setup();
    const trigger = await add({ prompt: '', script: scriptOnly() });
    const ok = await end(await triggers.fire(trigger.id, 'cron'), { code: 0, ms: 40, output: 'all good', stdout: 'all good' });
    assert.equal(ok.outcome, 'started');
    assert.equal(ok.end, 'succeeded');
    assert.deepEqual(ok.script, { code: 0, ms: 40, output: 'all good' });
    const bad = await end(await triggers.fire(trigger.id, 'cron'), { code: 2, output: 'disk full' });
    assert.equal(bad.outcome, 'started');
    assert.equal(bad.end, 'errored');
    assert.equal(bad.error, st.triggers.scriptFailed(2, 'disk full'));
    const late = await end(await triggers.fire(trigger.id, 'cron'), { code: null, timedOut: true, output: 'partial' });
    assert.equal(late.end, 'errored');
    assert.deepEqual(late.script, { code: null, ms: 12, output: 'partial', timedOut: true });
    assert.equal(started.length, 0);
    assert.deepEqual(told.map((run) => [run.id, run.error]), [[bad.id, bad.error], [late.id, late.error]]);
    await settled();
    const again = setup(undefined, file);
    await again.triggers.load();
    assert.deepEqual(again.runOf(ok.id)?.script, ok.script);
    assert.deepEqual(again.runOf(late.id)?.script, late.script);
    assert.equal(again.runOf(bad.id)?.end, 'errored');
    await again.triggers.watchEnds();
    assert.equal(again.told.length, 0, 'told once');
  });

  it('turns itself off when its one run starts', async () => {
    const { triggers, add, end } = setup();
    const trigger = await add({ once: true, prompt: '', script: scriptOnly() });
    const run = await triggers.fire(trigger.id, 'cron');
    assert.equal(triggers.get(trigger.id)?.enabled, false);
    await end(run, { code: 118 });
  });

  it('keeps one run for the firings in a row that found nothing, and leaves the others\' runs in place', async () => {
    const { triggers, file, add, end, setNow } = setup();
    const other = await add({ name: 'Other', script: undefined, kind: 'webhook' });
    for (let index = 0; index < KEPT_RUNS; index++) await triggers.fire(other.id, 'agent');
    const news = await add({ prompt: '', script: scriptOnly() });
    let last: TriggerRun | undefined;
    for (let index = 0; index < 200; index++) {
      setNow(1_000_000 + index);
      last = await end(await triggers.fire(news.id, 'cron'), { code: 118 });
    }
    const runs = triggers.recentRuns();
    assert.equal(runs.length, KEPT_RUNS);
    assert.equal(runs.filter((run) => run.triggerId === other.id).length, KEPT_RUNS - 1);
    assert.deepEqual([last?.outcome, last?.times, last?.at], ['skipped', 200, 1_000_199]);
    await settled();
    const again = setup(undefined, file);
    await again.triggers.load();
    assert.equal(again.runOf(last!.id)?.times, 200);
    // one that found something ends the row
    await end(await triggers.fire(news.id, 'cron'), { code: 0 });
    assert.equal((await end(await triggers.fire(news.id, 'cron'), { code: 118 })).times, 1);
  });

  it('adds up the calls of a webhook that find nothing side by side', async () => {
    const { triggers, add, end } = setup();
    const trigger = await add({ kind: 'webhook', prompt: '', script: scriptOnly() });
    await end(await triggers.fire(trigger.id, 'webhook'), { code: 118 });
    const first = await triggers.fire(trigger.id, 'webhook');
    const second = await triggers.fire(trigger.id, 'webhook');
    await end(first, { code: 118 });
    await end(second, { code: 118 });
    assert.deepEqual(triggers.recentRuns().map((run) => run.times), [3]);
  });

  it('is stopped by cancel, by deleting the trigger and by stop', async () => {
    const { triggers, requests, add, runOf } = setup();
    const trigger = await add({ prompt: '', script: scriptOnly() });
    const run = await triggers.fire(trigger.id, 'manual');
    assert.equal(await triggers.cancel(run.id), true);
    assert.equal(requests[0].signal?.aborted, true);
    await settled();
    assert.equal(runOf(run.id)?.outcome, 'cancelled');
    assert.equal(await triggers.cancel(run.id), false);
    await triggers.fire(trigger.id, 'manual');
    await triggers.remove(trigger.id);
    assert.equal(requests[1].signal?.aborted, true);
    const other = await add({ prompt: '', script: scriptOnly() });
    const cut = await triggers.fire(other.id, 'manual');
    triggers.stop();
    assert.equal(requests[2].signal?.aborted, true);
    await settled();
    assert.equal(runOf(cut.id)?.outcome, 'script', 'left as running: the next start says it was stopped');
  });

  it('cannot be tried without running', async () => {
    const { triggers, requests, add } = setup();
    const trigger = await add({ prompt: '', script: scriptOnly() });
    const run = await triggers.fire(trigger.id, 'test');
    assert.equal(run.outcome, 'failed');
    assert.equal(run.error, st.triggers.scriptNoTest);
    assert.equal(requests.length, 0);
  });

  it('runs for real, the webhook body on its standard input', { skip: process.platform === 'win32' }, async () => {
    const scripts = createScripts({ runShell: createShellRunner({ PATH: process.env.PATH, SHELL: '/bin/sh' }), allowedFolder: (cwd) => cwd, keysOf: () => [] });
    const { triggers, add, runOf } = setup(scripts.run);
    const trigger = await add({ kind: 'webhook', cwd: base, prompt: '', script: scriptOnly({ command: 'cat; echo; exit 3' }) });
    const run = await triggers.fire(trigger.id, 'webhook', '"; touch injected');
    await until(() => runOf(run.id)?.outcome === 'started');
    assert.equal(runOf(run.id)?.script?.output, '"; touch injected');
    assert.equal(runOf(run.id)?.script?.code, 3);
  });
});
