import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { AccountInfo } from '../shared/protocol.ts';
import type { LaunchChoice } from '../shared/teams.ts';
import { hookChoices } from './hook-choices.ts';

const accounts: AccountInfo[] = [
  { id: '', name: '', email: 'main@example.com', plan: 'max', loggedIn: true, quota: null },
  { id: 'work', name: 'Work', email: 'work@example.com', loggedIn: true, quota: null },
  { id: 'out', name: 'Out', loggedIn: false, quota: null },
];
const PIPELINE = ['Nora', 'Developer', 'Reviewer'];
/** what the pipeline says of a list of choices: a name it does not have, else nothing */
const unfit = (_team: string, choices: readonly LaunchChoice[]) => (choices.every((choice) => PIPELINE.includes(choice.name)) ? null : 'no such member');
const allowed = { team: 'abcdefgh12', launchChoices: true };
const body = JSON.stringify({ task: 'Add CSV export', members: [{ name: 'Developer', model: 'sonnet', effort: 'xhigh', account: 'work' }, { name: 'Nora', account: 'main' }, { name: 'Reviewer', effort: 'low' }] });

describe('the launch choices of a webhook call', () => {
  it('reads the members of the body, an account by name, email, id or main', () => {
    assert.deepEqual(hookChoices(allowed, body, accounts, unfit), { choices: [
      { name: 'Developer', model: 'sonnet', effort: 'xhigh', account: 'work' }, { name: 'Nora', account: 'main' }, { name: 'Reviewer', effort: 'low' },
    ] });
    const byEmail = hookChoices(allowed, JSON.stringify({ members: [{ name: 'Developer', account: 'WORK@example.com' }] }), accounts, unfit);
    assert.deepEqual(byEmail, { choices: [{ name: 'Developer', account: 'work' }] });
  });

  it('reads nothing when the trigger does not allow it, or does not start a pipeline', () => {
    assert.deepEqual(hookChoices({ team: 'abcdefgh12', launchChoices: false }, body, accounts, unfit), { choices: [] });
    assert.deepEqual(hookChoices({ team: '', launchChoices: true }, body, accounts, unfit), { choices: [] });
  });

  it('leaves a body that holds no members, or is not JSON, as plain data', () => {
    for (const plain of ['{"issue":"PROJ-1"}', 'not json', '[1,2]', '"text"', '']) assert.deepEqual(hookChoices(allowed, plain, accounts, unfit), { choices: [] }, plain);
    assert.deepEqual(hookChoices(allowed, '{"members":[]}', accounts, unfit), { choices: [] });
  });

  it('refuses a name the pipeline does not have', () => {
    const refused = hookChoices(allowed, JSON.stringify({ members: [{ name: 'Developer' }, { name: 'Ghost', model: 'opus' }] }), accounts, unfit);
    assert.deepEqual(refused, { refused: 'no such member' });
  });

  it('refuses an unknown or signed-out account, naming the accounts there are', () => {
    for (const account of ['nobody', 'out']) {
      const refused = hookChoices(allowed, JSON.stringify({ members: [{ name: 'Developer', account }] }), accounts, unfit);
      assert.ok('refused' in refused, account);
      assert.match(refused.refused, account === 'out' ? /not signed in/ : /No such account "nobody"\. Accounts: .*Work/);
    }
  });

  it('refuses members that are not a list of named choices with text values', () => {
    for (const members of ['Developer', { name: 'Developer' }, ['Developer'], [{ model: 'sonnet' }], [{ name: '  ' }], [{ name: 'Developer', model: 3 }], [{ name: 'Developer', account: ['work'] }], [null]]) {
      const refused = hookChoices(allowed, JSON.stringify({ members }), accounts, unfit);
      assert.ok('refused' in refused, JSON.stringify(members));
    }
  });
});
