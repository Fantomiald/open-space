import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import type { TeamRun } from '../../shared/teams.ts';
import type { TriggerRun } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { answerableInRecap, periodRange, recapMarkdown, recapOf, type RecapMarkdownWords } from './recap.ts';

const NOW = new Date(2026, 11, 20, 16, 30).getTime();
const TODAY = new Date(2026, 11, 20).getTime();
const HOUR = 3_600_000;
const NO_TEAMS = { runs: [], teams: [] };

const session = (id: string, extra: Partial<SessionInfo> = {}) => ({
  id, name: id, cwd: `/work/${id}`, state: 'wait', stateSince: NOW - HOUR, createdAt: TODAY, turns: 1, permissions: [], subagents: [], lastMessage: '', lastSeq: 5, ...extra,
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
      now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: { pending: 5 },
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

  it('puts the permission waiting the longest first, so a new one never takes the place of the one being answered', () => {
    const asking = (id: string, stateSince: number) => session(id, { state: 'perm', stateSince, permissions: [{ requestId: id, who: 'chef', tool: 'Bash', detail: id, canAlways: false }] });
    const recap = recapOf({ now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: {}, sessions: [asking('new', NOW), asking('old', NOW - HOUR)] });
    assert.deepEqual(recap.waiting.map((wait) => wait.session.id), ['old', 'new']);
  });

  it('waits for the same things as the queue of the app: a failed turn, keys as a question, an unseen end, no error already seen', () => {
    const recap = recapOf({
      now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: { read: 5, ended: 1, failed: 1 },
      sessions: [
        session('failed', { turnFailed: true, lastWords: 'API error' }),
        session('read', { state: 'error', error: 'old one' }),
        session('ended', { lastWords: 'All green' }),
        session('keys', { state: 'perm', permissions: [{ requestId: 'k', who: 'chef', tool: 'os-secret', detail: 'To deploy', canAlways: false, secrets: ['API_KEY'] }] }),
      ],
    });
    assert.deepEqual(recap.waiting.map((wait) => [wait.session.id, wait.kind, wait.text]), [['keys', 'question', 'To deploy'], ['failed', 'error', 'API error'], ['ended', 'finished', 'All green']]);
    assert.deepEqual(recap.counts, { sessions: 4, done: 1, working: 0 }, 'a session stopped on an error is not done');
  });

  it('tells a pipeline waiting for a go by the names of its agents, and each of its agents that asks something', () => {
    const run: TeamRun = { id: 'r', teamId: 'team', teamName: 'Ship', at: NOW, task: '', leadSessionId: 'lead', members: [{ memberId: 'dev', name: 'Dev', step: 'blocked', sessionId: 'dev' }, { memberId: 'qa', name: 'QA', step: 'started', sessionId: 'qa' }] };
    const member = (id: string, extra: Partial<SessionInfo> = {}) => session(id, { team: { runId: 'r', teamId: 'team', member: id } as SessionInfo['team'], ...extra });
    const waiting = (...sessions: SessionInfo[]) => recapOf({ now: NOW, period: 'today', triggers: [], runs: [], teams: { runs: [run], teams: [] }, seen: { lead: 5, dev: 5, qa: 5 }, sessions }).waiting.map((wait) => [wait.session.id, wait.kind, wait.text]);
    const prompt = (id: string) => ({ state: 'perm' as const, permissions: [{ requestId: id, who: 'chef', tool: 'Bash', detail: `run ${id}`, canAlways: false }] });
    assert.deepEqual(waiting(member('lead'), member('dev'), member('qa')), [['lead', 'question', t.teams.list.progress.blocked('Dev')]]);
    assert.deepEqual(waiting(member('lead'), member('dev', prompt('dev')), member('qa', prompt('qa'))), [['dev', 'permission', 'run dev'], ['qa', 'permission', 'run qa']]);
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
      now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: {},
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
    const asking = recapOf({ now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: {}, sessions: [session('asking', { state: 'perm', permissions: [{ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'ls', canAlways: false }] })] });
    assert.deepEqual([asking.groups[0]!.entries[0]!.waiting, asking.counts.done], [true, 0]);
    assert.deepEqual(recapOf({ now: NOW, period: 'yesterday', triggers: [], runs: [], teams: NO_TEAMS, seen: {}, sessions: [session('old', { stateSince: TODAY - 3 * HOUR }), session('busy', { state: 'work' })] }).groups.map((group) => group.name), ['old']);
  });

  it('lists the open pull requests once, the failing checks first, and the runs of the period with their names', () => {
    const recap = recapOf({
      now: NOW, period: 'today', triggers: [{ id: 't1', name: 'Morning brief' }], teams: NO_TEAMS, seen: {},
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
    const words: RecapMarkdownWords = { title: 'Recap', waiting: 'Waiting', done: 'Done', pullRequests: 'Pull requests', runs: 'Runs', working: 'working', kinds: { permission: 'permission', question: 'question', error: 'error', pending: 'to settle', finished: 'finished' }, status: (status) => status };
    const recap = recapOf({ now: NOW, period: 'today', triggers: [], runs: [], teams: NO_TEAMS, seen: { audit: 5 }, sessions: [session('audit', { tags: ['os'], lastWords: 'Done it', pending: [{ id: 'p', text: 'Pick a variant', since: NOW }] })] });
    assert.equal(recapMarkdown(recap, words), '# Recap\n\n## Waiting\n\n- **audit** (to settle): Pick a variant\n\n## Done\n\n### os\n\n- **audit**: Done it\n');
  });
});
