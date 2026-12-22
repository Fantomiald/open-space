import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { PermissionPrompt, SessionInfo } from '../../shared/protocol.ts';
import type { Trigger, TriggerRun } from '../../shared/triggers.ts';
import { allowedHere, answeredHere, recapEmpty, recapOf, runKey, worthOpening, type RecapInput } from './recap.ts';

const absence = { from: 1000, to: 2000 };
const session = (id: string, more: Partial<SessionInfo> = {}): SessionInfo => ({
  id, name: id, cwd: '/work', model: '', activeModel: '', permissionMode: 'auto', state: 'wait', stateSince: 1500, createdAt: 0, turns: 2, permissions: [],
  subagents: [], command: '', lastMessage: '', resumable: true, lastSeq: 5, ...more,
});
const prompt = (more: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true, ...more });
const question = (more = {}) => ({ question: 'Which one?', header: 'Pick', multiSelect: false, options: [{ label: 'A', description: '' }, { label: 'B', description: '' }], ...more });
const trigger = (id: string) => ({ id, name: id }) as Trigger;
const run = (triggerId: string, at: number, more: Partial<TriggerRun> = {}): TriggerRun => ({ id: `${triggerId}${at}`, triggerId, at, source: 'cron', outcome: 'started', end: 'succeeded', ...more });
const recap = (sessions: SessionInfo[], more: Partial<RecapInput> = {}) =>
  recapOf({ sessions: Object.fromEntries(sessions.map((each) => [each.id, each])), teamRuns: [], seen: {}, triggers: [], runs: [], dismissed: [], absence, ...more });

describe('the recap of an absence', () => {
  it('puts what blocks a session first, the longest wait on top, even from before the absence', () => {
    const { asks } = recap([
      session('todo', { pending: [{ id: 'p', text: 'choose', since: 1100 }] }),
      session('late', { state: 'perm', stateSince: 1800, permissions: [prompt()] }),
      session('early', { state: 'perm', stateSince: 10, permissions: [prompt({ questions: [question()] })] }),
    ]);
    assert.deepEqual(asks.map((ask) => [ask.session.id, ask.kind]), [['early', 'question'], ['late', 'permission'], ['todo', 'pending']]);
  });

  it('leaves out the points older than the absence and those of a session back at work', () => {
    const pending = [{ id: 'p', text: 'choose', since: 1100 }];
    assert.equal(recap([session('old', { stateSince: 10, pending: [{ ...pending[0]!, since: 10 }] }), session('busy', { state: 'work', pending })]).asks.length, 0);
  });

  it('shows a session once: waiting on the user, it is not among the finished ones', () => {
    const { asks, finished } = recap([session('todo', { pending: [{ id: 'p', text: 'choose', since: 1100 }] })]);
    assert.equal(asks.length, 1);
    assert.equal(finished.length, 0);
  });

  it('lists what finished during the absence and was not read, with the result of that turn only', () => {
    const { finished } = recap([
      session('done', { result: { text: 'It works.', turn: 2 } }),
      session('newer', { stateSince: 1900, result: { text: 'Older turn.', turn: 1 } }),
      session('read'), session('before', { stateSince: 900 }), session('after', { stateSince: 2100 }),
    ], { seen: { read: 5 } });
    assert.deepEqual(finished.map((each) => [each.session.id, each.result]), [['newer', undefined], ['done', 'It works.']]);
  });

  it('keeps the last run of each automaton: failed unless put away, or counted when it went well', () => {
    const runs = [run('ok', 1500), run('bad', 1500, { end: 'capped' }), run('fixed', 1500, { end: 'errored' }), run('fixed', 1800), run('old', 10, { end: 'errored' }), run('again', 1500, { end: 'errored' }), run('again', 2500)];
    const triggers = ['ok', 'bad', 'fixed', 'old', 'again'].map(trigger);
    const { failures, quietTriggers } = recap([], { triggers, runs });
    assert.deepEqual(failures.map((failure) => failure.name), ['bad']);
    assert.equal(quietTriggers, 2);
    assert.equal(recap([], { triggers, runs, dismissed: [runKey(runs[1]!)] }).failures.length, 0);
  });

  it('tells a failed session apart, once, its run included', () => {
    const { failures } = recap([session('crash', { state: 'error', error: 'exit 1' })], { triggers: [trigger('t')], runs: [run('t', 1400, { end: 'errored', sessionId: 'crash' })] });
    assert.deepEqual(failures.map((failure) => failure.kind), ['session']);
  });

  it('opens by itself for something to settle, a failure or three finished sessions', () => {
    const finished = (count: number) => recap(Array.from({ length: count }, (_, index) => session(`s${index}`)));
    assert.equal(worthOpening(finished(2)), false);
    assert.equal(worthOpening(finished(3)), true);
    assert.equal(worthOpening(recap([session('crash', { state: 'error' })])), true);
    assert.equal(recapEmpty(finished(0)), true);
  });
});

describe('what is answered from the recap', () => {
  it('allows only a request shown whole', () => {
    assert.equal(allowedHere(prompt()), true);
    for (const more of [{ detail: 'a\nb' }, { detail: 'rm a      && rm b' }, { detail: 'cut…' }, { detail: 'x'.repeat(300) }, { detail: '' }, { secrets: ['KEY'] }, { diff: { path: 'a', status: 'modified', added: 1, removed: 0, patch: '' } as never }]) {
      assert.equal(allowedHere(prompt(more)), false, JSON.stringify(more).slice(0, 40));
    }
  });

  it('takes one question with one choice, the others open the session', () => {
    assert.ok(answeredHere(prompt({ questions: [question()] })));
    assert.equal(answeredHere(prompt({ questions: [question(), question()] })), null);
    assert.equal(answeredHere(prompt({ questions: [question({ multiSelect: true })] })), null);
    assert.equal(answeredHere(prompt()), null);
  });
});
