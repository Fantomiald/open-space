import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { DEFAULT_TEAM, type TeamInput, type TeamMember, type TeamRun } from '../../shared/teams.ts';
import { backPath, drawLive, linkState, planOf, stepsOf, type LiveAgent, type LivePlan } from './team-live.ts';

const agent = (id: string, more: Partial<LiveAgent> = {}): LiveAgent => ({ id, name: id, ...more });
const member = (id: string, after: string[], more: Partial<TeamMember> = {}): TeamMember => ({ id, name: id, job: '', command: '', prompt: '', model: '', effort: '', after, ...more });
const team = (members: TeamMember[]): TeamInput => ({ ...DEFAULT_TEAM, name: 'T', cwd: '/w', permissionMode: 'auto', lead: { ...DEFAULT_TEAM.lead, name: 'Bob' }, members });
const PLAN: LivePlan = { steps: [[agent('lead')], [agent('front'), agent('back')], [agent('review')]], ko: [{ from: 'review', to: ['front', 'back'] }] };

describe('the drawing of agents at work', () => {
  it('puts those of one step side by side, each step under the one before', () => {
    const { spots, width, height, links } = drawLive(PLAN, 'page');
    assert.deepEqual([...spots.values()], [[131, 0], [0, 116], [262, 116], [131, 232]]);
    assert.equal(height, 306);
    assert.equal(width, 558);
    assert.deepEqual(links.map(({ from, to }) => `${from}>${to}`), ['lead>front', 'lead>back', 'front>review', 'back>review']);
  });

  it('lies sideways when it is small, with no way back for a KO', () => {
    const { spots, width, height, backs } = drawLive(PLAN, 'mini');
    assert.deepEqual([...spots.values()], [[0, 19], [54, 0], [54, 38], [108, 19]]);
    assert.deepEqual([width, height, backs.length], [138, 68, 0]);
  });

  it('puts a crowd in several columns when it is small, none taller than three', () => {
    const { spots, width, height } = drawLive({ steps: [[agent('lead')], ['a', 'b', 'c', 'd', 'e'].map((id) => agent(id)), [agent('end')]] }, 'mini');
    assert.deepEqual([width, height], [30 + 24 + 68 + 24 + 30, 106]);
    assert.deepEqual(['a', 'c', 'd', 'e', 'end'].map((id) => spots.get(id)), [[54, 0], [54, 76], [92, 19], [92, 57], [146, 38]]);
  });

  it('sends a KO back beside every card between the two', () => {
    const wide: LivePlan = { steps: [[agent('fix')], [agent('a'), agent('b'), agent('c')], [agent('proof', { state: 'ko' })]], ko: [{ from: 'proof', to: ['fix'] }] };
    const [back] = drawLive(wide, 'page').backs;
    assert.equal(back.lit, true);
    assert.equal(back.side, 756 + 40);
    assert.match(backPath(back), /^M494,269H782Q796 269 796 255V51Q796 37 782 37H499$/);
  });

  it('runs a light to what just took over, and keeps green what passed', () => {
    assert.deepEqual([linkState('ok', 'work'), linkState('ok', 'go'), linkState('ok', 'ok'), linkState('ok', 'ko'), linkState('ok', 'wait'), linkState('work', 'wait')], ['run', 'run', 'done', 'done', 'rest', 'rest']);
  });
});

describe('a pipeline as a drawing', () => {
  const pipeline = team([member('plan', []), member('code', ['plan'], { afterKo: ['review'] }), member('doc', []), member('review', ['code']), member('ship', ['review', 'doc'], { wait: { kind: 'you', label: 'Ship it?' } })]);

  it('puts each agent under the last of those it waits for', () => {
    assert.deepEqual(stepsOf(pipeline.members).map((step) => step.map(({ id }) => id)), [['plan', 'doc'], ['code'], ['review'], ['ship']]);
    assert.equal(stepsOf([member('a', ['b']), member('b', ['a'])]).flat().length, 2, 'two that wait for each other are still drawn');
  });

  it('starts from the lead, and says who gets a KO', () => {
    const plan = planOf(pipeline, []);
    assert.deepEqual(plan.steps[0].map(({ name }) => name), ['Bob']);
    assert.deepEqual(plan.links?.slice(0, 2), [['lead', 'plan'], ['plan', 'code']]);
    assert.deepEqual(plan.ko, [{ from: 'review', to: ['code'] }]);
    assert.equal(plan.steps.flat().every(({ state }) => state === undefined), true);
  });

  it('puts under an agent only what it starts on after a KO', () => {
    const plan = planOf(team([member('test', []), member('repair', [], { afterKo: ['test'] })]), []);
    assert.deepEqual(plan.steps.map((step) => step.map(({ id }) => id)), [['lead'], ['test'], ['repair']]);
    assert.deepEqual(plan.links, [['lead', 'test'], ['test', 'repair']]);
  });

  it('shows nobody at work once the run is over', () => {
    const run = { id: 'r', teamId: 't', teamName: 'T', at: 1, task: '', ended: true, members: [{ memberId: 'plan', step: 'started' }, { memberId: 'ship', step: 'ready' }] } as TeamRun;
    const plan = planOf(pipeline, [], { run, sessions: {}, asks: () => true });
    assert.deepEqual([...new Set(plan.steps.slice(1).flat().map(({ state }) => state))], ['wait']);
  });

  it('says where the run stands, and what the user is asked', () => {
    const run = { id: 'r', teamId: 't', teamName: 'T', at: 1, task: '', members: [
      { memberId: 'plan', step: 'done', verdict: 'ok' }, { memberId: 'code', step: 'started' }, { memberId: 'doc', step: 'done', verdict: 'ko', reason: 'No title' }, { memberId: 'review', step: 'waiting' }, { memberId: 'ship', step: 'ready' },
    ] } as TeamRun;
    const plan = planOf(pipeline, [], { run, sessions: {}, asks: ({ step }) => step === 'ready' });
    assert.deepEqual(plan.steps.flat().map(({ id, state }) => `${id}:${state}`), ['lead:ok', 'plan:ok', 'doc:ko', 'code:work', 'review:wait', 'ship:go']);
    assert.deepEqual(plan.steps.flat().filter(({ says }) => says).map(({ id, says }) => `${id}:${says}`), ['doc:No title', 'ship:Ship it?']);
  });
});
