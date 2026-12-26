import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { canRelaunch, inputOfTeam, keepsScripts, membersWithout, parseTeamInput, type TeamMember, type TeamRunMember } from './teams.ts';
import { changedFields, DEFAULT_TRIGGER, inputOf, parseTriggerInput, type TriggerInput } from './triggers.ts';

const SCRIPT = { command: 'npm test', minutes: 10, keys: [] };
const agent = (id: string, name: string, more: Partial<TeamMember> = {}): TeamMember => ({ id, name, job: '', command: '', prompt: '', model: '', effort: '', after: [], ...more });
const step = (id: string, name: string, more: Partial<TeamMember> = {}) => agent(id, name, { script: SCRIPT, ...more });
const team = (members: unknown[]) => ({ name: 'Ship', note: '', cwd: '/work/app', permissionMode: 'auto', lead: { name: 'Nora', prompt: '', model: '', effort: '' }, members });
const membersOf = (members: unknown[]) => {
  const parsed = parseTeamInput(team(members));
  assert.ok('input' in parsed, JSON.stringify(parsed));
  return parsed.input.members;
};
const errorOf = (members: unknown[]) => {
  const parsed = parseTeamInput(team(members));
  return 'error' in parsed ? parsed.error : null;
};

describe('a script step of a pipeline', () => {
  it('keeps what a step without a session needs and drops the rest', () => {
    const [, tests] = membersOf([agent('m1', 'Dev'), {
      id: 'm2', name: 'Tests', job: 'check', command: 'review', prompt: 'x', model: 'opus', effort: 'max', after: ['m1'], afterAny: true, onKo: 'lead', wait: { kind: 'you' },
      cwd: '/work/app/web', script: { command: 'npm test' }, role: 'qa', allowedTools: ['Bash(*)'], restrict: { autoMemoryOff: true }, provider: 'codex', finish: 'verdict',
      limit: { minutes: 3 }, account: 'main', permissionMode: 'plan', fastMode: true, ultracode: true, agent: 'abc', spot: { x: 1, y: 2 }, uprightSpot: { x: 3, y: 4 },
    }]);
    assert.deepEqual(tests, {
      id: 'm2', name: 'Tests', job: 'check', command: '', prompt: '', model: '', effort: '', after: ['m1'], wait: { kind: 'you' }, afterAny: true, onKo: 'lead',
      cwd: '/work/app/web', script: SCRIPT, spot: { x: 1, y: 2 }, uprightSpot: { x: 3, y: 4 },
    });
  });

  it('is refused with a script that does not fit, and an agent given none stays an agent', () => {
    for (const script of ['npm test', { command: '' }, { command: 'x', minutes: 0 }, { command: 'x', keys: ['not a name'] }, false]) {
      assert.equal(errorOf([{ id: 'm1', name: 'Tests', script }]), 'script', JSON.stringify(script));
    }
    const [dev] = membersOf([{ id: 'm1', name: 'Dev', prompt: 'Code.', script: null }]);
    assert.equal(dev.prompt, 'Code.');
    assert.equal('script' in dev, false);
  });

  it('links no pull request, so no wait looks at it for one', () => {
    const wait = { kind: 'pullRequest', event: 'merged', from: 'm1' };
    assert.equal(errorOf([step('m1', 'Push'), agent('m2', 'Deploy', { after: ['m1'], wait: wait as TeamMember['wait'] })]), 'after');
    // nor the first agent waited for, when the one named is not upstream
    assert.equal(errorOf([step('m1', 'Push'), agent('m2', 'Deploy', { after: ['m1'], wait: { ...wait, from: 'm9' } as TeamMember['wait'] })]), 'after');
  });

  it('is passed over by a wait that names no agent upstream, whatever the order of after', () => {
    const wait = { kind: 'pullRequest', event: 'merged', from: '' } as TeamMember['wait'];
    for (const after of [['m1', 'm2'], ['m2', 'm1']]) {
      const [, , deploy] = membersOf([agent('m1', 'Dev'), step('m2', 'Tests'), agent('m3', 'Deploy', { after, wait })]);
      assert.deepEqual(deploy.wait, { kind: 'pullRequest', event: 'merged', from: 'm1' }, after.join());
    }
  });

  it('is not what a wait falls back on when the agent it named is taken out', () => {
    const members = [agent('m1', 'Dev'), step('m2', 'Tests'), agent('m3', 'Deploy', { after: ['m1', 'm2'], wait: { kind: 'pullRequest', event: 'merged', from: 'm1' } })];
    assert.deepEqual(membersWithout(members, new Set(['m1'])).find((each) => each.id === 'm3')?.wait, { kind: 'you' });
    const two = [agent('m1', 'Dev'), step('m2', 'Tests'), agent('m4', 'Api'), agent('m3', 'Deploy', { after: ['m1', 'm2', 'm4'], wait: { kind: 'pullRequest', event: 'merged', from: 'm1' } })];
    assert.deepEqual(membersWithout(two, new Set(['m1'])).find((each) => each.id === 'm3')?.wait, { kind: 'pullRequest', event: 'merged', from: 'm4' });
  });

  it('can be run again without a session, once interrupted or failed', () => {
    const outcome = { code: null, ms: 0, output: '' };
    const member = (more: Partial<TeamRunMember>): TeamRunMember => ({ memberId: 'm1', step: 'interrupted', ...more });
    assert.equal(canRelaunch(member({ script: outcome })), true);
    assert.equal(canRelaunch(member({ script: outcome, step: 'failed' })), true);
    assert.equal(canRelaunch(member({ script: outcome, step: 'waiting' })), false);
    assert.equal(canRelaunch(member({})), false);
  });

  it('tells a save that keeps every script from one that writes, moves or drops one in place', () => {
    const before = { members: [agent('m1', 'Dev'), step('m2', 'Tests')] };
    assert.equal(keepsScripts(before, { members: [agent('m1', 'Dev', { prompt: 'x' }), step('m2', 'Tests')] }), true);
    assert.equal(keepsScripts(before, { members: [agent('m1', 'Dev')] }), true, 'a step taken out writes no command');
    assert.equal(keepsScripts(before, { members: [step('m2', 'Tests', { script: { ...SCRIPT, command: 'rm -rf .' } })] }), false);
    assert.equal(keepsScripts(before, { members: [agent('m2', 'Tests')] }), false, 'an agent in the place of the step');
    assert.equal(keepsScripts(before, { members: [step('m3', 'Tests')] }), false, 'a new step');
    assert.equal(keepsScripts(undefined, { members: [step('m1', 'Tests')] }), false);
    assert.equal(keepsScripts(undefined, { members: [agent('m1', 'Dev')] }), true);
  });
});

const input = (fields: Record<string, unknown>, from: TriggerInput = DEFAULT_TRIGGER) => parseTriggerInput({ name: 'News', cwd: '/work/app', prompt: 'Read them.', ...fields }, from);
const parsed = (fields: Record<string, unknown>, from?: TriggerInput) => {
  const result = input(fields, from);
  assert.ok('input' in result, JSON.stringify(result));
  return result.input;
};

describe('the script of a trigger', () => {
  it('is kept when left out, removed with null, and refused when it does not fit', () => {
    const withScript = parsed({ script: { command: 'check-news', give: true } });
    assert.deepEqual(withScript.script, { command: 'check-news', minutes: 10, keys: [], cwd: '', give: true });
    assert.deepEqual(parsed({}, withScript).script, withScript.script);
    assert.equal('script' in parsed({ script: null }, withScript), false);
    assert.equal('script' in parsed({}), false);
    for (const script of ['check-news', { command: '' }, { command: 'x', only: 'yes' }]) assert.deepEqual(input({ script }), { error: 'script' });
  });

  it('alone needs no first message, and starts no pipeline', () => {
    const only = { command: 'backup', only: true };
    assert.equal(parsed({ prompt: '', script: only }).prompt, '');
    assert.deepEqual(input({ prompt: '', script: { command: 'backup' } }), { error: 'prompt' });
    assert.deepEqual(input({ script: only, team: 'abcdefgh12' }), { error: 'script' });
  });

  it('counts among the changed fields', () => {
    assert.deepEqual(changedFields(parsed({}), parsed({ script: { command: 'x' } })), ['script']);
  });
});
