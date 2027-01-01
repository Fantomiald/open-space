import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { PermissionPrompt, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { choiceLabel, lineAbove, rowAnswer } from './row-answer.ts';

const prompt = (more: Partial<PermissionPrompt> = {}): PermissionPrompt => ({ requestId: 'r', who: 'chef', tool: 'Bash', detail: 'npm test', canAlways: true, ...more });
const options = (...labels: string[]) => labels.map((label) => ({ label, description: 'What it does' }));
const question = (more = {}) => ({ question: 'Which tone?', header: 'Tone', multiSelect: false, options: options('Friendly', 'Neutral', 'Playful'), ...more });
const kindOf = (more: Partial<PermissionPrompt>) => rowAnswer(prompt(more))?.kind;

describe('what a session asks, answered in its row without a pointer', () => {
  it('allows a command only when all of it is there', () => {
    assert.deepEqual(rowAnswer(prompt()), { kind: 'permission', command: 'npm test' });
    for (const detail of ['npm test\nrm -rf dist', `npm test ${'a'.repeat(60)}`, 'npm test      && rm -rf dist', 'npm test…', '']) {
      assert.deepEqual(rowAnswer(prompt({ detail })), { kind: 'open', reads: true }, detail);
    }
  });

  it('opens the session for a change to a file, or when there is a reason to read first', () => {
    assert.equal(kindOf({ diff: { path: 'a.ts', created: false, added: 1, removed: 0, hunks: [] } }), 'open');
    assert.equal(kindOf({ cause: 'Outside of the folder' }), 'open');
  });

  it('offers the few short choices of a single question', () => {
    assert.equal(kindOf({ questions: [question()] }), 'choices');
  });

  it('opens the session for any other question', () => {
    const others = [
      [question(), question()], [question({ multiSelect: true })], [question({ options: [] })], [question({ hint: 'Read this' })], [question({ question: 'a'.repeat(121) })],
      [question({ options: options('A', 'B', 'C', 'D') })], [question({ options: options('A choice too long for a small button', 'B') })],
    ];
    for (const questions of others) assert.deepEqual(rowAnswer(prompt({ questions })), { kind: 'open', reads: false });
    assert.equal(kindOf({ questions: [question()], declinable: true }), 'open');
  });

  it('never answers a request for keys', () => {
    assert.equal(rowAnswer(prompt({ secrets: ['KEY'] })), null);
  });

  it('says why above a command shown whole, and the command itself above a longer one', () => {
    const asks = (more: Partial<PermissionPrompt>) => ({ id: 'a', state: 'perm', lastMessage: '', permissions: [prompt(more)] }) as unknown as SessionInfo;
    assert.equal(lineAbove(asks({ reason: 'Runs the tests' }), {}).text, 'Runs the tests');
    assert.equal(lineAbove(asks({}), {}).text, t.session.list.wantsToRunThis);
    assert.equal(lineAbove(asks({ detail: 'npm test\nls' }), {}).text, 'npm test ls');
  });

  it('leaves out of a button that its choice is recommended', () => {
    assert.equal(choiceLabel('Neutral (Recommended)'), 'Neutral');
  });
});
