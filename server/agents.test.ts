import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { libraryOf, parseAgent, presetAgents, PRESETS, withoutFirstName } from '../shared/agents.ts';
import { Agents } from './agents.ts';
import { Crew } from './crew.ts';
import { st } from './i18n/index.ts';
import { parseClientMessage } from './messages.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'agents-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const folder = () => mkdtempSync(path.join(base, 'office-'));

describe('the agents library', () => {
  it('comes with eight agents, each named after its role', () => {
    const presets = presetAgents(st.agents.presets);
    assert.equal(presets.length, 8);
    assert.ok(presets.every((each) => each.role && each.name === each.role && each.prompt.length > 200 && each.model === '' && each.skills.length === 0));
    assert.deepEqual(presetAgents(st.agents.presets), presets);
  });

  it('reads an agent strictly', () => {
    const agent = parseAgent({ id: 'abc123', name: ' Momo ', role: 'Dev', prompt: 'x', model: 'bad model!', effort: 'nope', skills: ['/kit:design', 'bad skill!', 'kit:design'], look: { skin: 'red' } });
    assert.deepEqual(agent, { id: 'abc123', name: 'Momo', role: 'Dev', prompt: 'x', model: '', effort: '', skills: ['kit:design'] }, 'a look kept from before is left out');
    assert.equal(parseAgent({ id: 'Bad Id', name: 'A' }), null);
    assert.equal(parseAgent({ id: 'abc123', name: ' ' }), null);
  });

  it('lists the presets, changed or not, then the user\'s own', () => {
    const presets = presetAgents(st.agents.presets);
    const changed = { ...presets[1], prompt: 'Mine.' };
    const own = { ...presets[0], id: 'abc123', name: 'Zed' };
    const list = libraryOf(presets, [own, changed]);
    assert.deepEqual(list.map((each) => [each.id, each.preset, each.modified]), [...PRESETS.map((each, index) => [each.id, true, index === 1]), ['abc123', false, false]]);
    assert.equal(list[1].prompt, 'Mine.');
  });

  it('keeps a changed preset until reset, removes the user\'s own only, ', async () => {
    const file = path.join(folder(), 'agents.json');
    const agents = new Agents(file);
    await agents.load();
    const designer = agents.get('designer')!;
    await agents.save({ ...designer, prompt: 'Only pink.' });
    assert.equal(agents.get('designer')!.modified, true);
    await agents.save({ ...designer });
    assert.equal(agents.get('designer')!.modified, false, 'changed back: no change kept');
    await agents.save({ ...designer, prompt: 'Only blue.' });
    await agents.reset('designer');
    assert.equal(agents.get('designer')!.prompt, designer.prompt);
    await agents.save({ ...designer, id: 'abc123', name: 'Zed' });
    await agents.remove('designer');
    const again = new Agents(file);
    await again.load();
    assert.ok(again.get('abc123'));
    assert.ok(again.get('designer'));
    await again.remove('abc123');
    assert.equal(again.get('abc123'), undefined);
  });

  it('turns the crew\'s agents of before into agents of the library, and the crew forgets them', async () => {
    const office = folder();
    const crewFile = path.join(office, 'crew.json');
    writeFileSync(crewFile, JSON.stringify({ members: [
      { name: 'Julien', look: null, self: true },
      { name: 'Ana', look: null, jobs: ['design'], agent: { role: 'Designer', prompt: 'Real apps first.', model: 'haiku', skills: ['kit:design'] } },
      { name: 'Tom', look: null },
    ] }));
    const crew = new Crew(crewFile);
    await crew.load();
    const agents = new Agents(path.join(office, 'agents.json'));
    await agents.load();
    const ids = await agents.adopt(crew.legacyAgents());
    await crew.dropLegacyAgents();
    const ana = agents.get(ids.get('Ana')!)!;
    assert.deepEqual({ name: ana.name, role: ana.role, prompt: ana.prompt, model: ana.model, skills: ana.skills, preset: ana.preset }, { name: 'Ana', role: 'Designer', prompt: 'Real apps first.', model: 'haiku', skills: ['kit:design'], preset: false });
    assert.ok(!readFileSync(crewFile, 'utf8').includes('agent'));
    assert.deepEqual(crew.list().map((each) => each.name), ['Julien']);
    await crew.load();
    assert.deepEqual(crew.legacyAgents(), []);
  });

  it('takes the agents messages from the page', () => {
    const agent = { id: 'abc123', name: 'Zed', role: '', prompt: '', model: '', effort: '', skills: [] };
    assert.equal((parseClientMessage({ t: 'saveAgent', agent }) as { agent: { id: string } }).agent.id, 'abc123');
    assert.equal(parseClientMessage({ t: 'saveAgent', agent: { ...agent, id: '../x' } }), null);
    assert.deepEqual(parseClientMessage({ t: 'resetAgent', id: 'designer' }), { t: 'resetAgent', id: 'designer' });
    assert.deepEqual(parseClientMessage({ t: 'removeAgent', id: 'abc123' }), { t: 'removeAgent', id: 'abc123' });
  });
});

describe('agents without a first name', () => {
  const agent = (id: string, name: string, role: string) => ({ id, name, role, prompt: '', model: '', effort: '' as const, skills: [] });
  it('takes the role as the name', () => {
    assert.equal(withoutFirstName(agent('abc123', 'Bibi', 'Produit')).name, 'Produit');
    assert.equal(withoutFirstName(agent('developer', 'Pico', 'Développeur')).name, 'Développeur');
  });
  it('keeps a name the user chose for a preset, and an agent without a role', () => {
    assert.equal(withoutFirstName(agent('developer', 'Mon dev', 'Développeur')).name, 'Mon dev');
    assert.equal(withoutFirstName(agent('abc123', 'Bibi', '')).name, 'Bibi');
  });
});
