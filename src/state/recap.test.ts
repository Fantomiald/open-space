import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import type { TriggerRun } from '../../shared/triggers.ts';
import { answerableInRecap, periodRange, recapMarkdown, recapOf, type RecapMarkdownWords } from './recap.ts';

const NOW = new Date(2026, 11, 20, 16, 30).getTime();
const TODAY = new Date(2026, 11, 20).getTime();
const HOUR = 3_600_000;

const session = (id: string, extra: Partial<SessionInfo> = {}) => ({
  id, name: id, cwd: `/work/${id}`, state: 'wait', stateSince: NOW - HOUR, createdAt: TODAY, turns: 1, permissions: [], subagents: [], lastMessage: '', ...extra,
}) as unknown as SessionInfo;

const pullRequest = (number: number, extra: Partial<PullRequestLink> = {}): PullRequestLink => ({
  forge: 'github', host: 'github.com', repo: 'o/r', number, url: `https://github.com/o/r/pull/${number}`, title: `PR ${number}`, state: 'open', checks: 'success', review: 'none', watched: true, ...extra,
}) as PullRequestLink;

const run = (id: string, at: number, extra: Partial<TriggerRun> = {}): TriggerRun => ({ id, triggerId: 't1', at, source: 'cron', outcome: 'started', end: 'succeeded', ...extra });

describe('the recap', () => {
  it('covers today, yesterday or the last seven days, from local midnight', () => {
    assert.deepEqual(periodRange('today', NOW), { from: TODAY, to: Number.POSITIVE_INFINITY });
    assert.deepEqual(periodRange('yesterday', NOW), { from: new Date(2026, 11, 19).getTime(), to: TODAY });
    assert.equal(periodRange('week', NOW).from, new Date(2026, 11, 14).getTime());
  });

  it('puts what waits for the user first: answers before errors before what a session left pending', () => {
    const recap = recapOf({
      now: NOW, period: 'today', triggers: [], runs: [],
      sessions: [
        session('pending', { pending: [{ id: 'p1', text: 'Set the   key', since: NOW - 10 }] }),
        session('broken', { state: 'error', error: 'API down' }),
        session('asking', { state: 'perm', permissions: [{ requestId: 'r1', who: 'chef', tool: 'Bash', detail: 'npm publish', canAlways: false }] }),
        session('question', { state: 'perm', permissions: [{ requestId: 'r2', who: 'chef', tool: 'AskUserQuestion', detail: '', canAlways: false, questions: [{ question: 'Which tab?', header: '', options: [], multiSelect: false }] }] }),
      ],
    });
    assert.deepEqual(recap.waiting.map((wait) => [wait.session.id, wait.kind, wait.text]), [
      ['asking', 'permission', 'npm publish'], ['question', 'question', 'Which tab?'], ['broken', 'error', 'API down'], ['pending', 'pending', 'Set the key'],
    ]);
  });

  it('answers from the recap only a permission it shows whole: one line, nothing cut, no diff, a plain yes or no', () => {
    const prompt = (detail: string, extra = {}) => ({ requestId: 'r', who: 'chef', tool: 'Bash', detail, canAlways: false, ...extra });
    assert.equal(answerableInRecap(prompt('npm test')), true);
    assert.equal(answerableInRecap(prompt('npm test\nrm -rf ~')), false);
    assert.equal(answerableInRecap(prompt(`echo ${'a'.repeat(300)}`)), false);
    assert.equal(answerableInRecap(prompt('ls   && rm x')), false);
    assert.equal(answerableInRecap(prompt('')), false);
    assert.equal(answerableInRecap(prompt('src/a.ts', { diff: { path: 'src/a.ts', hunks: [] } })), false);
    assert.equal(answerableInRecap(prompt('keys', { secrets: ['API_KEY'] })), false);
  });

  it('tells what each session active in the period did, by project, the latest first, and leaves the others out', () => {
    const recap = recapOf({
      now: NOW, period: 'today', triggers: [], runs: [],
      sessions: [
        session('audit', { tags: ['open-space'], lastWords: 'PR #117 pushed', stateSince: NOW - 2 * HOUR }),
        session('mobile', { tags: ['open-space'], state: 'work', busySince: NOW - 5 * 60_000, lastMessage: 'Drawing the screens' }),
        session('ota', { cwd: '/work/gtasixpocket', lastWords: 'Build 22 sent', stateSince: NOW - HOUR }),
        session('old', { stateSince: TODAY - 3 * HOUR }),
      ],
    });
    assert.deepEqual(recap.groups.map((group) => [group.name, group.entries.map((entry) => entry.session.id)]), [['open-space', ['mobile', 'audit']], ['gtasixpocket', ['ota']]]);
    assert.equal(recap.groups[0]!.entries[1]!.text, 'PR #117 pushed');
    assert.deepEqual(recap.counts, { sessions: 3, done: 2, working: 1 });
    const asking = recapOf({ now: NOW, period: 'today', triggers: [], runs: [], sessions: [session('asking', { state: 'perm', permissions: [{ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'ls', canAlways: false }] })] });
    assert.deepEqual([asking.groups[0]!.entries[0]!.waiting, asking.counts.done], [true, 0]);
    assert.deepEqual(recapOf({ now: NOW, period: 'yesterday', triggers: [], runs: [], sessions: [session('old', { stateSince: TODAY - 3 * HOUR }), session('busy', { state: 'work' })] }).groups.map((group) => group.name), ['old']);
  });

  it('lists the open pull requests once, the failing checks first, and the runs of the period with their names', () => {
    const recap = recapOf({
      now: NOW, period: 'today', triggers: [{ id: 't1', name: 'Morning brief' }],
      runs: [run('a', NOW - HOUR), run('b', NOW - 2 * HOUR, { end: 'errored', error: 'TickTick signed out' }), run('c', TODAY - HOUR)],
      sessions: [
        session('one', { pullRequests: [pullRequest(117), pullRequest(99, { checks: 'failure' }), pullRequest(80, { state: 'merged' })] }),
        session('two', { pullRequests: [pullRequest(117)] }),
      ],
    });
    assert.deepEqual(recap.pullRequests.map((each) => each.pullRequest.number), [99, 117]);
    assert.deepEqual(recap.runs.map((each) => [each.run.id, each.name, each.status, each.bad]), [['a', 'Morning brief', 'succeeded', false], ['b', 'Morning brief', 'errored', true]]);
  });

  it('writes itself as Markdown, without the empty parts', () => {
    const words: RecapMarkdownWords = { title: 'Recap', waiting: 'Waiting', done: 'Done', pullRequests: 'Pull requests', runs: 'Runs', working: 'working', kinds: { permission: 'permission', question: 'question', error: 'error', pending: 'to settle' }, status: (status) => status };
    const recap = recapOf({ now: NOW, period: 'today', triggers: [], runs: [], sessions: [session('audit', { tags: ['os'], lastWords: 'Done it', pending: [{ id: 'p', text: 'Pick a variant', since: NOW }] })] });
    assert.equal(recapMarkdown(recap, words), '# Recap\n\n## Waiting\n\n- **audit** (to settle): Pick a variant\n\n## Done\n\n### os\n\n- **audit**: Done it\n');
  });
});
