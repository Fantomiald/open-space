import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { limitQuestionText, LimitQuestions } from './limit-question.ts';

const RESET = 1_800_000_000_000;

describe('the limit questions (one per account and direction)', () => {
  it('sessions stopped by the same limit share one question', () => {
    const questions = new LimitQuestions(() => 'q1');
    const first = questions.add('main', 'away', 's1', RESET);
    const second = questions.add('main', 'away', 's2', RESET);
    assert.equal(first.id, second.id);
    assert.deepEqual(questions.open().map((question) => question.sessions), [['s1', 's2']]);
    questions.add('main', 'away', 's2', RESET);
    assert.deepEqual(questions.open()[0].sessions, ['s1', 's2'], 'no session twice');
  });

  it('another account or the way back is another question', () => {
    let count = 0;
    const questions = new LimitQuestions(() => `q${++count}`);
    questions.add('main', 'away', 's1', RESET);
    questions.add('work', 'away', 's2', RESET);
    questions.add('main', 'back', 's3', null);
    assert.equal(questions.open().length, 3);
  });

  it('answered, it is no longer open, and a session stopped later follows the same choice', () => {
    const questions = new LimitQuestions(() => 'q1');
    questions.add('main', 'away', 's1', RESET);
    const answered = questions.answer('q1', 'codex');
    assert.deepEqual(answered?.sessions, ['s1']);
    assert.equal(questions.open().length, 0);
    assert.equal(questions.answered('main', 'away', RESET - 1)?.answer, 'codex');
    assert.equal(questions.answer('q1', 'gemini'), null, 'answered once');
    assert.equal(questions.answer('nope', 'codex'), null);
  });

  it('a session gone leaves its question, an empty question goes', () => {
    const questions = new LimitQuestions(() => 'q1');
    questions.add('main', 'away', 's1', RESET);
    questions.add('main', 'away', 's2', RESET);
    questions.drop('s1');
    assert.deepEqual(questions.open()[0].sessions, ['s2']);
    questions.drop('s2');
    assert.equal(questions.open().length, 0);
  });

  it('a new limit after the reset asks again', () => {
    let count = 0;
    const questions = new LimitQuestions(() => `q${++count}`);
    questions.add('main', 'away', 's1', RESET);
    questions.answer('q1', 'wait');
    questions.forget('main', 'away');
    assert.equal(questions.answered('main', 'away', RESET - 1), undefined);
    assert.equal(questions.add('main', 'away', 's1', RESET + 1).id, 'q2');
  });

  it('an answer holds only until its limit resets', () => {
    const questions = new LimitQuestions(() => 'q1');
    questions.add('main', 'away', 's1', RESET);
    questions.answer('q1', 'account:router');
    assert.equal(questions.answered('main', 'away', RESET - 1)?.answer, 'account:router');
    assert.equal(questions.answered('main', 'away', RESET + 1), undefined, 'a later limit asks again: no paid account chosen for it');
    assert.equal(questions.open().length, 0);
  });

  it('says who is at its limit: Claude, or the agent', () => {
    assert.deepEqual(limitQuestionText({ id: 'q', account: '', direction: 'away', resetsAt: null, sessions: ['a', 'b'] }, { relays: ['Codex', 'Gemini'], running: ['Claude'] }), { title: 'Claude a atteint sa limite', body: '2 sessions arrêtées. Continuer avec Codex ou Gemini ?' });
    assert.deepEqual(limitQuestionText({ id: 'q', account: 'agent:codex', direction: 'away', resetsAt: null, sessions: ['a'], agent: 'codex' }, { relays: ['Claude'], running: ['Codex'], name: 'Tests' }), { title: 'Codex a atteint sa limite', body: '« Tests » est arrêtée. Continuer avec Claude ?' });
    assert.deepEqual(limitQuestionText({ id: 'q', account: 'agent:codex', direction: 'back', resetsAt: null, sessions: ['a', 'b'], agent: 'codex' }, { relays: [], running: ['Claude', 'Gemini'] }), { title: 'Codex est de retour', body: '2 sessions continuent sur Claude et Gemini. Revenir sur Codex ?' });
    const questions = new LimitQuestions(() => 'q9');
    questions.add('agent:gemini', 'away', 's1', null, 'gemini');
    assert.equal(LimitQuestions.from(questions.toJSON()).open()[0].agent, 'gemini', 'kept across a restart');
  });

  it('kept across a restart, invalid entries left out', () => {
    const questions = new LimitQuestions(() => 'q1');
    questions.add('main', 'away', 's1', RESET);
    const again = LimitQuestions.from([...questions.toJSON(), { id: 'bad', account: 'main', direction: 'sideways', sessions: [] }, 42], () => 'q2');
    assert.deepEqual(again.open(), questions.open());
  });
});
