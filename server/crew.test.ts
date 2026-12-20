import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { Crew } from './crew.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'office-crew-'));
after(() => rmSync(base, { recursive: true, force: true, maxRetries: 10 }));

describe('the crew file, now only the user’s first name', () => {
  it('reads the user alone, whoever else is in the file', async () => {
    const file = path.join(base, 'crew.json');
    writeFileSync(file, JSON.stringify({ members: [{ name: 'Lina', look: null }, { name: 'Max', look: null, self: true, birthday: '01-02' }] }));
    const crew = new Crew(file);
    await crew.load();
    assert.equal(crew.selfName, 'Max');
    assert.deepEqual(crew.list(), [{ name: 'Max', self: true }]);
  });

  it('has no one without a file', async () => {
    const crew = new Crew(path.join(base, 'none.json'));
    await crew.load();
    assert.equal(crew.selfName, null);
    assert.deepEqual(crew.list(), []);
  });

  it('hands over the agents of old crews and keeps everyone else in the file', async () => {
    const file = path.join(base, 'legacy.json');
    writeFileSync(file, JSON.stringify({ members: [{ name: 'Ana', look: null, agent: { prompt: 'Design.' } }, { name: 'Max', self: true }] }));
    const crew = new Crew(file);
    await crew.load();
    assert.deepEqual(crew.legacyAgents().map((each) => each.name), ['Ana']);
    await crew.dropLegacyAgents();
    assert.deepEqual(JSON.parse(readFileSync(file, 'utf8')).members, [{ name: 'Ana', look: null }, { name: 'Max', self: true }]);
  });
});
