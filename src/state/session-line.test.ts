import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { PermissionPrompt, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { askerOf, sessionLine } from './session-line.ts';

const session = (changes: Partial<SessionInfo> = {}) => ({
  id: 'a', name: 'Checkout', state: 'work', lastMessage: '', permissions: [], subagents: [], turns: 1, lastSeq: 5, ...changes,
}) as unknown as SessionInfo;
const asks = (prompt: Partial<PermissionPrompt>) => session({ state: 'perm', permissions: [{ requestId: 'r', who: 'chef', tool: 'Bash', detail: '', canAlways: true, ...prompt }] });
const question = (text: string) => ({ question: text, header: '', options: [], multiSelect: false });

describe('the line of a session in the list', () => {
  it('says the command a session wants to run, on one line', () => {
    assert.deepEqual(sessionLine(asks({ detail: 'npm test\n  -- cart' }), {}), { tone: 'asks', lead: t.session.list.wantsToRun, text: 'npm test -- cart', code: true });
  });

  it('says the file a session wants to change', () => {
    assert.equal(sessionLine(asks({ tool: 'Write', detail: 'src/a.ts' }), {}).lead, t.session.list.wantsToEdit);
  });

  it('shows the first question, and how many come after it', () => {
    assert.deepEqual(sessionLine(asks({ tool: 'AskUserQuestion', questions: [question('Which one?'), question('When?'), question('Who?')] }), {}), { tone: 'asks', text: 'Which one?', more: 2 });
  });

  it('names the keys asked for', () => {
    assert.match(sessionLine(asks({ secrets: ['STRIPE_KEY'] }), {}).text, /STRIPE_KEY/);
  });

  it('keeps what a session said last, or its state when it said nothing', () => {
    assert.deepEqual(sessionLine(session({ lastMessage: 'Running the tests.' }), { a: 5 }), { tone: 'quiet', text: 'Running the tests.' });
    assert.ok(sessionLine(session(), { a: 5 }).text);
  });

  it('sets apart what just finished, until it is seen', () => {
    const done = session({ state: 'wait', lastMessage: 'Done.' });
    assert.equal(sessionLine(done, {}).tone, 'done');
    assert.equal(sessionLine(done, { a: 5 }).tone, 'quiet');
  });
});

it('the one that asks in a pipeline is the first with a request, never one that asks for a key', () => {
  const key = asks({ secrets: ['KEY'] }), run = { ...asks({ detail: 'ls' }), id: 'b' };
  assert.equal(askerOf([session(), key, run])?.id, 'b');
  assert.equal(askerOf([session(), key]), undefined);
});
