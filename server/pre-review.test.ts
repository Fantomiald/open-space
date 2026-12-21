import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { FileChange, SessionChanges, WorkerCli } from '../shared/protocol.ts';
import { DEFAULT_PRE_REVIEW, type PreReview, type PreReviewSettings, type ReviewMark } from '../shared/pre-review.ts';
import { endedReview, nextMark, PRE_REVIEW_DIFF_MAX, preReviewPrompt, type PreReviewHost, PreReviews, reviewDiff } from './pre-review.ts';
import { createEventQueue } from './workers/run.ts';
import type { WorkerDriver, WorkerEvent, WorkerRunOptions } from './workers/types.ts';

interface FakeRun { options: WorkerRunOptions; push(event: WorkerEvent): void; stopped: boolean }

const fakeDriver = (cli: WorkerCli) => {
  const runs: FakeRun[] = [];
  const driver: WorkerDriver = {
    cli,
    run(options) {
      const queue = createEventQueue();
      const run: FakeRun = { options, push: (event) => queue.push(event), stopped: false };
      runs.push(run);
      return { events: queue, stop() { run.stopped = true; queue.push({ t: 'end', ok: false, text: '', error: 'stopped', files: [], denied: 0 }); } };
    },
  };
  return { driver, runs };
};

const change = (file: string, patch: string, added = 1, removed = 0): FileChange => ({ path: `/work/${file}`, status: 'modified', added, removed, patch });

interface Fake extends PreReviewHost {
  state: { turns: number; provider?: WorkerCli; untrusted?: boolean; automated?: boolean; review?: ReviewMark; preReview?: PreReview };
  files: FileChange[];
  announced: PreReview[];
}

const fakeHost = (state: Fake['state'] = { turns: 1 }): Fake => {
  const host: Fake = {
    state,
    files: [],
    announced: [],
    info: () => ({ cwd: '/work', ...host.state }),
    changes: async (): Promise<SessionChanges> => ({ files: host.files, added: host.files.reduce((sum, file) => sum + file.added, 0), removed: host.files.reduce((sum, file) => sum + file.removed, 0), touched: host.files.length }),
    announce: (review) => host.announced.push(review),
    setPreReview: (review) => { host.state.preReview = review; },
    setReview: (mark) => { host.state.review = mark; },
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

const setup = (options: { host?: Fake; settings?: Partial<PreReviewSettings>; ready?: WorkerCli[] } = {}) => {
  const host = options.host ?? fakeHost();
  const codex = fakeDriver('codex');
  const gemini = fakeDriver('gemini');
  const all: Partial<Record<WorkerCli, WorkerDriver>> = { codex: codex.driver, gemini: gemini.driver };
  const ready = options.ready ?? ['codex', 'gemini'];
  let time = 1000;
  const reviews = new PreReviews({
    host: (id) => (id === 's1' ? host : undefined),
    settings: () => ({ ...DEFAULT_PRE_REVIEW, ...options.settings }),
    drivers: () => Object.fromEntries(ready.map((cli) => [cli, all[cli]])),
    model: () => '',
    now: () => time++,
    newId: () => 'r1',
  });
  return { host, codex, gemini, reviews };
};

const answer = (text: string, cost?: number): Extract<WorkerEvent, { t: 'end' }> => ({ t: 'end', ok: true, text, files: [], denied: 0, ...(cost !== undefined ? { cost: { amount: cost, currency: 'USD' } } : {}) });

describe('a pre-review at the end of a turn', () => {
  it('runs another agent read-only on the files the turn changed, and keeps its risk, points, cost and counts on the session', async () => {
    const { host, codex, reviews } = setup();
    host.files = [change('a.ts', '@@ -1 +1 @@\n-a\n+b\n', 1, 1)];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 1);
    const run = codex.runs[0];
    assert.equal(run.options.kind, 'review');
    assert.equal(run.options.maxCostUsd, 0.2);
    assert.match(run.options.prompt ?? '', /--- a\/a\.ts\n\+\+\+ b\/a\.ts\n@@ -1 \+1 @@/);
    assert.match(run.options.prompt ?? '', /"risk"/);
    assert.equal(host.state.preReview?.status, 'running');
    run.push(answer('{"risk":"high","points":[{"path":"a.ts","line":1,"text":"Breaks it."}]}', 0.08));
    await until(() => host.announced.length === 1);
    assert.deepEqual({ ...host.announced[0], covered: undefined }, { id: 'r1', by: 'codex', at: 1001, turn: 1, status: 'done', risk: 'high', points: [{ text: 'Breaks it.', path: 'a.ts', line: 1 }], costUsd: 0.08, added: 1, removed: 1, files: 1, covered: undefined });
    assert.deepEqual(host.state.review, { added: 1, removed: 1, files: 1, turns: 1, since: 1000, risk: 'high' });
  });

  it('does nothing when the turn changed no file, and the next review reads only what moved since the last', async () => {
    const { host, codex, reviews } = setup();
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 0);
    assert.equal(host.state.review, undefined);
    host.files = [change('a.ts', '@@ a'), change('b.ts', '@@ b')];
    await reviews.turnEnded('s1');
    codex.runs[0].push(answer('{"risk":"low","points":[]}'));
    await until(() => host.announced.length === 1);
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 1, 'nothing moved since the review');
    host.files = [change('a.ts', '@@ a'), change('b.ts', '@@ b2')];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 2);
    assert.match(codex.runs[1].options.prompt ?? '', /b\/b\.ts/);
    assert.doesNotMatch(codex.runs[1].options.prompt ?? '', /b\/a\.ts/);
  });

  it('never asks the agent the session runs on', async () => {
    const { host, codex, gemini, reviews } = setup({ host: fakeHost({ turns: 1, provider: 'codex' }) });
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 0);
    assert.equal(gemini.runs.length, 1);
  });

  it('waits for the user when set to on demand, and stays off when set to never', async () => {
    const onDemand = setup({ settings: { when: 'onDemand' } });
    onDemand.host.files = [change('a.ts', '@@ a')];
    await onDemand.reviews.turnEnded('s1');
    assert.equal(onDemand.codex.runs.length, 0);
    assert.equal(onDemand.host.state.review?.turns, 1, 'the changes are still to review');
    assert.equal(await onDemand.reviews.request('s1'), null);
    assert.equal(onDemand.codex.runs.length, 1);
    const never = setup({ settings: { when: 'never' } });
    never.host.files = [change('a.ts', '@@ a')];
    assert.match(await never.reviews.request('s1') ?? '', /coupée/);
    assert.equal(never.codex.runs.length, 0);
  });

  it('says why it cannot run: no other agent, already running', async () => {
    const alone = setup({ host: fakeHost({ turns: 1, provider: 'codex' }), ready: ['codex'] });
    alone.host.files = [change('a.ts', '@@ a')];
    assert.match(await alone.reviews.request('s1') ?? '', /Aucun autre agent/);
    const busy = setup();
    busy.host.files = [change('a.ts', '@@ a')];
    await busy.reviews.request('s1');
    assert.match(await busy.reviews.request('s1') ?? '', /déjà en cours/);
    assert.equal(busy.codex.runs.length, 1);
  });

  it('passes the cost cap of the settings, and a review stopped there keeps what it said', async () => {
    const { host, codex, reviews } = setup({ settings: { capUsd: 0.5 } });
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs[0].options.maxCostUsd, 0.5);
    codex.runs[0].push({ t: 'end', ok: false, text: '{"risk":"medium","points":["Half read."]}', error: 'capped', files: [], denied: 0, capped: true, cost: { amount: 0.51, currency: 'USD' } });
    await until(() => host.announced.length === 1);
    assert.equal(host.announced[0].status, 'capped');
    assert.equal(host.announced[0].risk, 'medium');
    assert.deepEqual(host.announced[0].points, [{ text: 'Half read.' }]);
  });

  it('a failure is a quiet note, and the next review reads those files again', async () => {
    const { host, codex, reviews } = setup();
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    codex.runs[0].push({ t: 'end', ok: false, text: '', error: 'Codex is not signed in', files: [], denied: 0 });
    await until(() => host.announced.length === 1);
    assert.equal(host.announced[0].status, 'failed');
    assert.equal(host.announced[0].note, 'Codex is not signed in');
    assert.equal(host.state.preReview?.covered, undefined);
    assert.equal(await reviews.request('s1'), null);
    assert.equal(codex.runs.length, 2);
  });

  it('skips the runs of triggers at their turn\'s end, but not when the user asks', async () => {
    const { host, codex, reviews } = setup({ host: fakeHost({ turns: 1, automated: true }) });
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 0);
    assert.equal(await reviews.request('s1'), null);
    assert.equal(codex.runs.length, 1);
  });
});

describe('what the user has not looked at', () => {
  it('counts the turns that changed files, keeps the diff\'s counts, and is cleared once seen', async () => {
    const { host, reviews } = setup({ settings: { when: 'never' } });
    host.files = [change('a.ts', '@@ a', 3, 1)];
    await reviews.turnEnded('s1');
    await reviews.turnEnded('s1');
    assert.deepEqual(host.state.review, { added: 3, removed: 1, files: 1, turns: 1, since: 1000 });
    host.files = [change('a.ts', '@@ a2', 5, 1), change('b.ts', '@@ b', 2, 0)];
    await reviews.turnEnded('s1');
    assert.deepEqual(host.state.review, { added: 7, removed: 1, files: 2, turns: 2, since: 1000 });
    reviews.seen('s1');
    assert.equal(host.state.review, undefined);
  });

  it('is gone once every change is committed', () => {
    assert.equal(nextMark({ added: 1, removed: 0, files: 1, turns: 1, since: 1 }, { added: 0, removed: 0, files: [] }, 1, 5), undefined);
  });
});

describe('the pieces of a pre-review', () => {
  it('a diff with each file under its path in the folder, new and deleted files from and to /dev/null', () => {
    const diff = reviewDiff([{ ...change('src/new.ts', '@@ -0,0 +1 @@\n+x\n'), status: 'added' }, { ...change('old.ts', '@@ -1 +0,0 @@\n-y'), status: 'deleted' }, { ...change('bin.png', ''), binary: true }], '/work');
    assert.equal(diff, 'diff --git a/src/new.ts b/src/new.ts\n--- /dev/null\n+++ b/src/new.ts\n@@ -0,0 +1 @@\n+x\ndiff --git a/old.ts b/old.ts\n--- a/old.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-y\n');
  });

  it('a prompt whose diff is cut past its limit, and says so', () => {
    const prompt = preReviewPrompt('x'.repeat(PRE_REVIEW_DIFF_MAX + 10));
    assert.match(prompt, /diff coupé/);
    assert.ok(prompt.length < PRE_REVIEW_DIFF_MAX + 2000);
  });

  it('an answer that cannot be read is a failure, not a risk', () => {
    const running: PreReview = { id: 'r', by: 'codex', at: 1, turn: 1, status: 'running', points: [], added: 1, removed: 0, files: 1 };
    assert.equal(endedReview(running, answer('All good!')).status, 'failed');
    assert.equal(endedReview(running, answer('{"risk":"low"}')).risk, 'low');
    assert.equal(endedReview(running, { ...answer('{"risk":"low"}'), cost: { amount: 3, currency: 'EUR' } }).costUsd, undefined);
  });
});
