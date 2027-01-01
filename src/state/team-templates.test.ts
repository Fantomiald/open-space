import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { parseTeamInput } from '../../shared/teams.ts';
import '../i18n/index.ts';
import { en } from '../i18n/en/index.ts';
import { fr } from '../i18n/fr/index.ts';
import { teamOfTemplate } from './team-templates.ts';
import { crewAgentOf, usualAgent, usualModel } from './usual-agent.ts';

const BASE = { cwd: '/work', permissionMode: 'auto' as const };

describe('the pipelines to start from', () => {
  for (const [language, { teams }] of Object.entries({ fr, en })) {
    it(`can each be created as they are, in ${language}`, () => {
      for (const template of teams.templates) {
        const team = teamOfTemplate(template, teams.templateSteps, teams.lead, BASE);
        const parsed = parseTeamInput(team);
        assert.ok('input' in parsed, template.id);
        assert.deepEqual(parsed.input.members.map(({ name, job, prompt, after, afterKo, wait }) => ({ name, job, prompt, after, afterKo, wait })), team.members.map(({ name, job, prompt, after, afterKo, wait }) => ({ name, job, prompt, after, afterKo, wait })), `${template.id}: nothing is cut or dropped`);
        assert.ok(team.members.some((member) => member.afterKo?.length) || template.id === 'research' || template.id === 'release', template.id);
      }
    });
  }
  it('names Claude nowhere: any agent does this work', () => {
    for (const { teams } of [fr, en]) assert.doesNotMatch(JSON.stringify([teams.templates, teams.templateSteps, teams.describe, teams.page, teams.live]), /claude/i);
  });
  it('names no agent and no model: it follows the default agent', () => {
    const team = teamOfTemplate(fr.teams.templates[0], fr.teams.templateSteps, 'Lead', BASE);
    assert.ok([team.lead, ...team.members].every((each) => !each.provider && each.model === ''));
  });
});

describe('the agent that works when nobody says which', () => {
  const home = (preferences: object, workerStatus: object, found = true) => ({ preferences: { model: 'opus', ...preferences }, workerStatus, claude: { found } }) as Parameters<typeof usualAgent>[0];
  it('is the one of the settings while it is ready, with no model of Claude', () => {
    const codex = home({ defaultProvider: 'codex' }, { codex: 'ready' });
    assert.deepEqual([usualAgent(codex), usualModel(codex)], ['codex', '']);
    assert.deepEqual([usualAgent(home({ defaultProvider: 'codex' }, { codex: 'signedOut' })), usualModel(home({}, {}))], ['claude', 'opus']);
  });
  it('is the one there is when Claude Code is not here', () => {
    assert.equal(usualAgent(home({}, { codex: 'ready' }, false)), 'codex');
  });
  it('is the one of a lead or a step too, unless it names another or a model of Claude', () => {
    const codex = home({ defaultProvider: 'codex' }, { codex: 'ready', gemini: 'ready' });
    const gone = home({}, { codex: 'ready' }, false);
    assert.equal(crewAgentOf({ model: '' }, codex), 'codex');
    assert.equal(crewAgentOf({ model: '' }, home({}, { codex: 'ready' })), 'claude');
    assert.equal(crewAgentOf({ model: '', provider: 'claude' }, codex), 'claude');
    assert.equal(crewAgentOf({ model: '', provider: 'gemini' }, codex), 'gemini');
    assert.equal(crewAgentOf({ model: 'opus' }, codex), 'claude');
    assert.equal(crewAgentOf({ model: '' }, codex, 'sonnet'), 'claude', 'the model of its agent of the library');
    assert.equal(crewAgentOf({ model: 'opus' }, gone), 'codex', 'Claude is not here');
  });
  it('is read back for the lead and the steps, and one that does not exist is refused', () => {
    const read = (lead: object, member: object) => parseTeamInput({ name: 'T', cwd: '/w', lead: { name: 'Nora', ...lead }, members: [{ id: 'm1', name: 'Ana', ...member }] });
    const kept = read({ provider: 'codex', model: 'openai/gpt' }, { provider: 'claude', model: 'opus' });
    assert.deepEqual('input' in kept && [kept.input?.lead.provider, kept.input?.lead.model, kept.input?.members[0].provider], ['codex', 'openai/gpt', 'claude']);
    const before = read({ model: 'opus' }, {});
    assert.deepEqual('input' in before && [before.input?.lead.provider, before.input?.members[0].provider], [undefined, undefined]);
    assert.deepEqual([read({ provider: 'nobody' }, {}), read({ model: 'openai/gpt' }, {})], [{ error: 'invalid' }, { error: 'model' }]);
  });
});
