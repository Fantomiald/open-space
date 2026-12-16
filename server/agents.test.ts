import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { libraryOf, monsterLook, parseAgent, presetAgents, PRESETS, seeded, withSpecies } from '../shared/agents.ts';
import { parseLook } from '../shared/look.ts';
import { Agents } from './agents.ts';
import { Crew } from './crew.ts';
import { st } from './i18n/index.ts';
import { parseClientMessage } from './messages.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'agents-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));
const folder = () => mkdtempSync(path.join(base, 'office-'));
const look = monsterLook(seeded('test'), 'frog');

describe('the agents library', () => {
  it('comes with eight monsters, each its own species and colour, the same look every time', () => {
    const presets = presetAgents(st.agents.presets);
    assert.equal(presets.length, 8);
    assert.equal(new Set(presets.map((each) => each.look.species)).size, 8);
    assert.equal(new Set(presets.map((each) => each.look.skin)).size, 8);
    assert.ok(presets.every((each) => each.look.species !== 'octopus' && each.role && each.prompt.length > 200 && each.model === '' && each.skills.length === 0));
    assert.deepEqual(presetAgents(st.agents.presets), presets);
    assert.ok(presets.every((each) => parseLook(each.look)?.species === each.look.species), 'a look the server keeps, species included');
  });

  it('reads an agent strictly', () => {
    const agent = parseAgent({ id: 'abc123', name: ' Momo ', role: 'Dev', prompt: 'x', model: 'bad model!', effort: 'nope', skills: ['/kit:design', 'bad skill!', 'kit:design'], look });
    assert.deepEqual(agent && { ...agent, look: undefined }, { id: 'abc123', name: 'Momo', role: 'Dev', prompt: 'x', model: '', effort: '', skills: ['kit:design'], look: undefined });
    assert.equal(parseAgent({ id: 'Bad Id', name: 'A', look }), null);
    assert.equal(parseAgent({ id: 'abc123', name: ' ', look }), null);
    assert.equal(parseAgent({ id: 'abc123', name: 'A', look: { skin: 'red' } }), null);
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
    await agents.save({ ...designer, look: withSpecies(designer.look, 'frog') });
    await agents.reset('designer');
    assert.deepEqual(agents.get('designer')!.look, designer.look);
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
    assert.ok(ana.look.species);
    assert.ok(!readFileSync(crewFile, 'utf8').includes('agent'));
    assert.deepEqual(crew.list().map((each) => each.name), ['Julien', 'Ana', 'Tom']);
    await crew.load();
    assert.deepEqual(crew.legacyAgents(), []);
  });

  it('takes the agents messages from the page', () => {
    const agent = { id: 'abc123', name: 'Zed', role: '', prompt: '', model: '', effort: '', skills: [], look };
    assert.equal((parseClientMessage({ t: 'saveAgent', agent }) as { agent: { id: string } }).agent.id, 'abc123');
    assert.equal(parseClientMessage({ t: 'saveAgent', agent: { ...agent, id: '../x' } }), null);
    assert.deepEqual(parseClientMessage({ t: 'resetAgent', id: 'designer' }), { t: 'resetAgent', id: 'designer' });
    assert.deepEqual(parseClientMessage({ t: 'removeAgent', id: 'abc123' }), { t: 'removeAgent', id: 'abc123' });
  });
});
