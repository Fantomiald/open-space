import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import path from 'node:path';
import { test } from 'node:test';
import { AGENT_FILES } from '../shared/agent-protocol.ts';
import { agentVersion } from './version.ts';

const root = path.resolve(import.meta.dirname, '..');
const read = (file: string) => readFileSync(path.join(root, file), 'utf8');

test('each shipped file imports only node: modules and other shipped files', () => {
  const shipped = new Set<string>(AGENT_FILES);
  for (const file of AGENT_FILES) {
    const specifiers = [...read(file).matchAll(/(?:from|import)\s*\(?\s*['"]([^'"]+)['"]/g)].map((match) => match[1]);
    for (const specifier of specifiers) {
      if (specifier.startsWith('node:')) continue;
      const target = path.posix.join(path.posix.dirname(file), specifier);
      assert.ok(shipped.has(target), `${file} imports ${specifier}, which is not shipped`);
    }
  }
});

test('the agent version is the same for the same files and changes with any of them', () => {
  const version = agentVersion(read);
  assert.match(version, /^[0-9a-f]{16}$/);
  assert.equal(agentVersion(read), version);
  for (const changed of AGENT_FILES) {
    assert.notEqual(agentVersion((file) => (file === changed ? `${read(file)} ` : read(file))), version, changed);
  }
});
