import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { FileChange, PullRequestLink, SessionChanges, WorkerCli } from '../shared/protocol.ts';
import type { Provider } from '../shared/providers.ts';
import { DEFAULT_PRE_REVIEW, type PreReview, type PreReviewSettings, type PullRequestPreReview, type ReviewMark } from '../shared/pre-review.ts';
import { diffLimit, endedReview, maskedDiff, nextMark, PRE_REVIEW_DIFF_MAX, PRE_REVIEW_DIFF_MIN, preReviewPrompt, type PreReviewHost, PreReviews, type ReviewDriver, reviewDiff, type PreReviewDeps } from './pre-review.ts';
import { createEventQueue } from './workers/run.ts';
import type { WorkerDriver, WorkerEvent, WorkerRunOptions } from './workers/types.ts';

interface FakeRun { options: WorkerRunOptions; push(event: WorkerEvent): void; stopped: boolean }

const fakeDriver = (cli: WorkerCli) => {
  const runs: FakeRun[] = [];
  const driver: WorkerDriver & ReviewDriver = {
    cli,
    run(options: WorkerRunOptions) {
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
  linked: PullRequestLink[];
  state: { turns: number; provider?: WorkerCli; untrusted?: boolean; automated?: boolean; review?: ReviewMark; preReview?: PreReview };
  files: FileChange[];
  announced: PreReview[];
}

const fakeHost = (state: Fake['state'] = { turns: 1 }): Fake => {
  const host: Fake = {
    state,
    linked: [],
    pullRequest: (url) => host.linked.find((link) => link.url === url),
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

const setup = (options: { host?: Fake; settings?: Partial<PreReviewSettings>; ready?: Provider[]; prDiff?: (cwd: string, link: PullRequestLink) => Promise<string | null>; mask?: PreReviewDeps['mask'] } = {}) => {
  const host = options.host ?? fakeHost();
  const codex = fakeDriver('codex');
  const gemini = fakeDriver('gemini');
  const claude = fakeDriver('codex');
  const all: Partial<Record<Provider, ReviewDriver>> = { codex: codex.driver, gemini: gemini.driver, claude: claude.driver };
  const ready = options.ready ?? ['codex', 'gemini'];
  const marks: { url: string; mark: PullRequestPreReview | undefined }[] = [];
  const diffs: string[] = [];
  let time = 1000;
  let ids = 0;
  const reviews = new PreReviews({
    host: (id) => (id === 's1' ? host : undefined),
    settings: () => ({ ...DEFAULT_PRE_REVIEW, when: 'turnEnd' as const, reviewer: 'auto' as const, ...options.settings }),
    drivers: () => Object.fromEntries(ready.map((cli) => [cli, all[cli]])),
    model: () => '',
    mask: options.mask,
    now: () => time++,
    newId: () => (ids++ ? `r${ids}` : 'r1'),
    pullRequestDiff: async (cwd, link) => { diffs.push(`${cwd} ${link.url}#${link.headSha ?? ''}`); return options.prDiff ? options.prDiff(cwd, link) : null; },
    markPullRequest: (_id, url, mark) => marks.push({ url, mark }),
  });
  return { host, codex, gemini, claude, reviews, marks, diffs };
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

  it('waits for the user with the default settings', async () => {
    const { host, codex, reviews } = setup({ settings: DEFAULT_PRE_REVIEW });
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 0);
    assert.equal(await reviews.request('s1'), null);
    assert.equal(codex.runs.length, 1);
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
    assert.match(await alone.reviews.request('s1') ?? '', /Personne n’est prêt/);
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

  it('stopped at its cap, it is not run again by itself, but is when the user asks', async () => {
    const { host, codex, reviews } = setup();
    host.files = [change('a.ts', '@@ a')];
    await reviews.turnEnded('s1');
    codex.runs[0].push({ t: 'end', ok: false, text: '', error: 'capped', files: [], denied: 0, capped: true });
    await until(() => host.announced.length === 1);
    await reviews.turnEnded('s1');
    assert.equal(codex.runs.length, 1);
    assert.equal(await reviews.request('s1'), null);
    assert.equal(codex.runs.length, 2);
    assert.match(codex.runs[1].options.prompt ?? '', /b\/a\.ts/);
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

describe('a pre-review the user stops', () => {
  it('kills the agent, says nothing in the thread, and the same changes can be asked again', async () => {
    const { host, codex, reviews } = setup({ settings: DEFAULT_PRE_REVIEW });
    const shown = () => host.state.preReview;
    host.files = [change('a.ts', '@@ a')];
    await reviews.request('s1');
    reviews.cancel('s1');
    assert.equal(codex.runs[0].stopped, true);
    assert.equal(shown(), undefined);
    assert.equal(await reviews.request('s1'), null, 'asked again at once');
    await new Promise((resolve) => setTimeout(resolve, 5));
    assert.equal(shown()?.status, 'running', 'the end of the stopped one does not end the new one');
    assert.equal(host.announced.length, 0);
    codex.runs[1].push(answer('{"risk":"low","points":[]}'));
    await until(() => host.announced.length === 1);
    host.files = [change('a.ts', '@@ a2')];
    await reviews.request('s1');
    reviews.cancel('s1');
    assert.equal(shown()?.risk, 'low', 'back to the one before');
    reviews.cancel('s1');
  });

  it('gives the pull request its mark back, and reads it again at the next link', async () => {
    const before: PullRequestPreReview = { id: 'r0', head: 'h0', status: 'done', risk: 'low', points: 0 };
    const { claude, reviews, marks } = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => PR_DIFF });
    await reviews.pullRequestLinked('s1', prLink('h1', { preReview: before }));
    reviews.cancel('s1');
    assert.deepEqual(marks.at(-1), { url: PR_URL, mark: before });
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h1', { preReview: before })), null);
    assert.equal(claude.runs.length, 2);
  });
});

describe('the keys Atrium holds', () => {
  const KEPT = 'plain words only Atrium knows';
  const mask = () => (text: string) => text.replaceAll(KEPT, '•••');

  it('leave neither a turn\'s diff nor a pull request\'s', async () => {
    const turn = setup({ settings: DEFAULT_PRE_REVIEW, mask });
    turn.host.files = [change('a.ts', `@@ -1 +1 @@\n+say(${KEPT})\n`)];
    await turn.reviews.request('s1');
    const pull = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], mask, prDiff: async () => PR_DIFF.replace('+next', `+say(${KEPT})`) });
    await pull.reviews.pullRequestLinked('s1', prLink('h1'));
    for (const run of [turn.codex.runs[0], pull.claude.runs[0]]) {
      assert.match(run.options.prompt ?? '', /\+say\(•••\)/);
      assert.ok(!run.options.prompt?.includes(KEPT));
    }
  });
});

describe('the pieces of a pre-review', () => {
  it('a diff with each file under its path in the folder, new and deleted files from and to /dev/null', () => {
    const diff = reviewDiff([{ ...change('src/new.ts', '@@ -0,0 +1 @@\n+x\n'), status: 'added' }, { ...change('old.ts', '@@ -1 +0,0 @@\n-y'), status: 'deleted' }, { ...change('bin.png', ''), binary: true }], '/work');
    assert.equal(diff, 'diff --git a/src/new.ts b/src/new.ts\n--- /dev/null\n+++ b/src/new.ts\n@@ -0,0 +1 @@\n+x\ndiff --git a/old.ts b/old.ts\n--- a/old.ts\n+++ /dev/null\n@@ -1 +0,0 @@\n-y\n');
  });

  it('a diff with its keys masked and without the files whose name says they hold keys', () => {
    const files = [
      change('src/config.ts', '@@ -1 +1 @@\n-const a = 1;\n+const apiKey = "sk-live0123456789abcdefABCDEF";\n+headers.Authorization = `Bearer abcdef123456`;\n'),
      change('.env.local', '@@ -0,0 +1 @@\n+STRIPE_SECRET=whsec_verysecretvalue\n'),
      change('deploy/server.pem', '@@ -0,0 +1 @@\n+MIIEvQIBADANBgkqhkiG9w0BAQEFAASC\n'),
      change('keys/id_rsa', '@@ -0,0 +1 @@\n+b3BlbnNzaC1rZXktdjEAAAAABG5vbmU\n'),
      change('AuthKey_ABC.p8', '@@ -0,0 +1 @@\n+x\n'),
      change('credentials.json', '@@ -0,0 +1 @@\n+{"client_secret":"abc"}\n'),
      change('tls/app.key', '@@ -0,0 +1 @@\n+x\n'),
    ];
    const diff = reviewDiff(files, '/work');
    assert.match(diff, /diff --git a\/src\/config\.ts/);
    assert.ok(!diff.includes('sk-live0123456789abcdefABCDEF'), diff);
    assert.ok(!diff.includes('abcdef123456'), diff);
    for (const leaked of ['whsec_verysecretvalue', 'MIIEvQIBADANBgkqhkiG9w0BAQEFAASC', 'b3BlbnNzaC1rZXktdjEAAAAABG5vbmU', 'client_secret']) assert.ok(!diff.includes(leaked), leaked);
    assert.ok(!/diff --git a\/(\.env|deploy|keys|AuthKey|credentials|tls)/.test(diff));
    assert.match(diff, /laissés de côté.*\.env\.local, deploy\/server\.pem, keys\/id_rsa, AuthKey_ABC\.p8, credentials\.json, tls\/app\.key/);
  });

  it('a prompt whose diff is cut past its limit, and says so', () => {
    const prompt = preReviewPrompt('x'.repeat(PRE_REVIEW_DIFF_MAX + 10));
    assert.match(prompt, /diff coupé/);
    assert.ok(prompt.length < PRE_REVIEW_DIFF_MAX + 2000);
  });

  it('gives Claude the part of the diff its cap can pay for, the other agents all of it', () => {
    assert.equal(diffLimit('claude', 0.2), 48_000);
    assert.equal(diffLimit('claude', 0.1), PRE_REVIEW_DIFF_MIN);
    assert.equal(diffLimit('claude', 1), PRE_REVIEW_DIFF_MAX);
    assert.equal(diffLimit('codex', 0.1), PRE_REVIEW_DIFF_MAX);
  });

  it('an answer that cannot be read is a failure, not a risk', () => {
    const running: PreReview = { id: 'r', by: 'codex', at: 1, turn: 1, status: 'running', points: [], added: 1, removed: 0, files: 1 };
    assert.equal(endedReview(running, answer('All good!')).status, 'failed');
    assert.equal(endedReview(running, answer('{"risk":"low"}')).risk, 'low');
    assert.equal(endedReview(running, { ...answer('{"risk":"low"}'), cost: { amount: 3, currency: 'EUR' } }).costUsd, undefined);
  });
});

const PR_URL = 'https://github.com/acme/app/pull/12';
const prLink = (headSha: string, extra: Partial<PullRequestLink> = {}): PullRequestLink => ({
  forge: 'github', host: 'github.com', repo: 'acme/app', number: 12, url: PR_URL, title: 'Login', state: 'open', base: 'main', head: 'login', checks: 'pending', review: 'none', headSha, watched: true, checkedAt: 1, ...extra,
});
const PR_DIFF = [
  'diff --git a/src/login.ts b/src/login.ts', 'index 1..2 100644', '--- a/src/login.ts', '+++ b/src/login.ts', '@@ -1 +1,2 @@', '-old', '+const token = "ghp_abcdefghijklmnopqrstuvwxyz0123";', '+next',
  'diff --git a/.env.production b/.env.production', 'new file mode 100644', '--- /dev/null', '+++ b/.env.production', '@@ -0,0 +1 @@', '+DATABASE_URL=postgres://u:hunter2@db/app', '',
].join('\n');

describe('a pre-review once a pull request is linked', () => {
  it('reads the pull request\'s diff, masked and without its key files, by Claude, once per head commit', async () => {
    const { host, claude, codex, reviews, marks, diffs } = setup({ settings: { when: 'onPullRequest', reviewer: 'claude' }, ready: ['claude', 'codex'], prDiff: async () => PR_DIFF });
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h1')), null);
    assert.deepEqual(diffs, ['/work https://github.com/acme/app/pull/12#h1']);
    assert.equal(codex.runs.length, 0);
    assert.equal(claude.runs.length, 1);
    const prompt = claude.runs[0].options.prompt ?? '';
    assert.match(prompt, /pull request #12/);
    assert.match(prompt, /\+\+\+ b\/src\/login\.ts/);
    assert.ok(!prompt.includes('ghp_abcdefghijklmnopqrstuvwxyz0123'), 'keys masked');
    assert.ok(!prompt.includes('hunter2') && !/diff --git a\/\.env/.test(prompt), 'key files left out');
    assert.match(prompt, /laissés de côté.*\.env\.production/);
    assert.deepEqual(host.state.preReview?.pullRequest, { url: PR_URL, number: 12, head: 'h1' });
    assert.deepEqual(marks.at(-1), { url: PR_URL, mark: { id: 'r1', head: 'h1', status: 'running', points: 0 } });
    claude.runs[0].push(answer('{"risk":"high","points":["Token in the code."]}', 0.12));
    await until(() => host.announced.length === 1);
    assert.deepEqual(marks.at(-1), { url: PR_URL, mark: { id: 'r1', head: 'h1', status: 'done', risk: 'high', points: 1 } });
    assert.deepEqual({ added: host.announced[0].added, removed: host.announced[0].removed, files: host.announced[0].files }, { added: 3, removed: 1, files: 2 });
    assert.deepEqual(host.state.review, { added: 3, removed: 1, files: 2, turns: 1, since: 1001, risk: 'high' }, 'the session goes to « À relire »');
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h1', { preReview: marks.at(-1)?.mark })), 'nothingNew');
    assert.equal(claude.runs.length, 1, 'once per head commit');
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h2', { preReview: marks.at(-1)?.mark })), null);
    assert.equal(claude.runs.length, 2, 'a new head, linked again');
  });

  it('never runs by itself with the default settings: only once the user asks, for that pull request', async () => {
    const { host, claude, reviews, diffs } = setup({ settings: DEFAULT_PRE_REVIEW, ready: ['claude'], prDiff: async () => PR_DIFF });
    host.files = [change('a.ts', '@@ a')];
    host.linked = [prLink('h1')];
    await reviews.turnEnded('s1');
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h1')), 'notNow');
    assert.equal(claude.runs.length + diffs.length, 0);
    assert.equal(await reviews.request('s1', PR_URL), null);
    assert.equal(claude.runs.length, 1);
  });

  it('leaves out a key file renamed to a plain name, and the other way round', () => {
    const renamed = (from: string, to: string) => `diff --git a/${from} b/${to}\nsimilarity index 60%\nrename from ${from}\nrename to ${to}\n--- a/${from}\n+++ b/${to}\n@@ -1 +1 @@\n-DB=hunter2\n+DB=hunter3\n`;
    const { diff } = maskedDiff(renamed('.env', 'settings.txt') + renamed('notes.txt', 'prod.pem'));
    assert.ok(!diff.includes('hunter'), diff);
    assert.match(diff, /settings\.txt, prod\.pem/);
  });

  it('does nothing when the settings say the end of a turn, on demand or never, in an untrusted folder, or for a trigger\'s run', async () => {
    for (const when of ['turnEnd', 'onDemand', 'never'] as const) {
      const { claude, reviews, diffs } = setup({ settings: { when }, ready: ['claude'], prDiff: async () => PR_DIFF });
      assert.notEqual(await reviews.pullRequestLinked('s1', prLink('h1')), null);
      assert.equal(claude.runs.length + diffs.length, 0, when);
    }
    for (const state of [{ turns: 1, untrusted: true }, { turns: 1, automated: true }]) {
      const { claude, reviews, diffs } = setup({ host: fakeHost(state), settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => PR_DIFF });
      assert.notEqual(await reviews.pullRequestLinked('s1', prLink('h1')), null);
      assert.equal(claude.runs.length + diffs.length, 0, JSON.stringify(state));
    }
  });

  it('a failed one is tried again at the next link of the same head; an empty diff runs nothing', async () => {
    const { host, claude, reviews, marks } = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => PR_DIFF });
    await reviews.pullRequestLinked('s1', prLink('h1'));
    claude.runs[0].push({ t: 'end', ok: false, text: '', error: 'boom', files: [], denied: 0 });
    await until(() => host.announced.length === 1);
    assert.equal(marks.at(-1)?.mark?.status, 'failed');
    assert.equal(await reviews.pullRequestLinked('s1', prLink('h1', { preReview: marks.at(-1)?.mark })), null);
    assert.equal(claude.runs.length, 2);
    const empty = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => null });
    assert.equal(await empty.reviews.pullRequestLinked('s1', prLink('h1')), 'nothingNew');
    assert.equal(empty.claude.runs.length, 0);
  });

  it('stopped at its cap, it runs again when the user asks for that pull request, whatever the settings but never', async () => {
    const { host, claude, reviews, marks } = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => PR_DIFF });
    host.linked = [prLink('h1')];
    await reviews.pullRequestLinked('s1', host.linked[0]);
    claude.runs[0].push({ t: 'end', ok: false, text: '', error: 'error_max_budget_usd', files: [], denied: 0, capped: true });
    await until(() => host.announced.length === 1);
    host.linked = [prLink('h1', { preReview: marks.at(-1)?.mark })];
    assert.equal(await reviews.pullRequestLinked('s1', host.linked[0]), 'nothingNew');
    assert.equal(await reviews.request('s1', PR_URL), null);
    assert.equal(claude.runs.length, 2);
    assert.match(await reviews.request('s1', 'https://github.com/acme/app/pull/99') ?? '', /./);
    assert.equal(claude.runs.length, 2);
  });

  it('cuts a diff its cap cannot pay for, and the review says so', async () => {
    const { host, claude, reviews } = setup({ settings: { when: 'onPullRequest', capUsd: 0.2 }, ready: ['claude'], prDiff: async () => `${PR_DIFF}diff --git a/big.ts b/big.ts\n--- a/big.ts\n+++ b/big.ts\n@@ -0,0 +1,20000 @@\n${'+line\n'.repeat(20_000)}` });
    await reviews.pullRequestLinked('s1', prLink('h1'));
    assert.ok((claude.runs[0].options.prompt ?? '').length < 50_000);
    assert.match(claude.runs[0].options.prompt ?? '', /diff coupé/);
    assert.equal(host.state.preReview?.cut, true);
  });

  it('keeps the uncommitted changes covered by the last review of them', async () => {
    const { host, claude, reviews } = setup({ settings: { when: 'onPullRequest' }, ready: ['claude'], prDiff: async () => PR_DIFF });
    host.state.preReview = { id: 'r0', by: 'claude', at: 1, turn: 1, status: 'done', risk: 'low', points: [], added: 1, removed: 0, files: 1, covered: { '/work/a.ts': '0a1b2c3d' } };
    await reviews.pullRequestLinked('s1', prLink('h1'));
    claude.runs[0].push(answer('{"risk":"low","points":[]}'));
    await until(() => host.announced.length === 1);
    assert.deepEqual(host.state.preReview?.covered, { '/work/a.ts': '0a1b2c3d' });
  });
});

describe('a git diff for a reviewer', () => {
  it('masks its keys, leaves the key files out, and counts it', () => {
    const masked = maskedDiff(PR_DIFF);
    assert.ok(!masked.diff.includes('ghp_abcdefghijklmnopqrstuvwxyz0123'));
    assert.ok(!masked.diff.includes('hunter2'));
    assert.match(masked.diff, /\.env\.production/);
    assert.deepEqual({ added: masked.added, removed: masked.removed, files: masked.files }, { added: 3, removed: 1, files: 2 });
    const quoted = maskedDiff('diff --git "a/\\303\\251t\\303\\251/.env" "b/\\303\\251t\\303\\251/.env"\nnew file mode 100644\n--- /dev/null\n+++ "b/\\303\\251t\\303\\251/.env"\n@@ -0,0 +1 @@\n+PLAIN=visible\n');
    assert.ok(!quoted.diff.includes('visible'), 'a path git quotes is read too');
    assert.match(quoted.diff, /été\/\.env/);
    assert.deepEqual(maskedDiff(''), { diff: '', added: 0, removed: 0, files: 0 });
  });
});
