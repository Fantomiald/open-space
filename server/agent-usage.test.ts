import assert from 'node:assert/strict';
import { mkdtempSync, statSync, writeFileSync, readFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import { HOUR_MS } from '../shared/usage.ts';
import { AgentUsage, parseAgentBuckets } from './agent-usage.ts';

const folder = () => mkdtempSync(path.join(os.tmpdir(), 'os-agent-usage-'));
const NOW = Date.UTC(2026, 11, 10, 12);

describe('the agent usage file', () => {
  it('keeps what it recorded across a restart, in a file only its owner reads', () => {
    const file = path.join(folder(), 'agent-usage.json');
    const first = new AgentUsage({ file, log: () => {}, now: () => NOW });
    first.record({ at: NOW, provider: 'codex', model: 'm1', project: '/work/app', costUsd: 0.5 });
    first.record({ at: NOW, provider: 'codex', model: 'm1', project: '/work/app' });
    if (process.platform !== 'win32') assert.equal(statSync(file).mode & 0o777, 0o600);
    const second = new AgentUsage({ file, log: () => {}, now: () => NOW });
    assert.deepEqual(second.all(), [{ hour: Math.floor(NOW / HOUR_MS) * HOUR_MS, provider: 'codex', model: 'm1', project: '/work/app', turns: 2, costUsd: 0.5 }]);
  });

  it('drops what is older than 90 days at load and when recording', () => {
    const file = path.join(folder(), 'agent-usage.json');
    const early = new AgentUsage({ file, log: () => {}, now: () => NOW - 120 * 24 * HOUR_MS });
    early.record({ at: NOW - 120 * 24 * HOUR_MS, provider: 'codex', model: '', project: '' });
    const later = new AgentUsage({ file, log: () => {}, now: () => NOW });
    assert.deepEqual(later.all(), []);
    later.record({ at: NOW, provider: 'gemini', model: '', project: '' });
    assert.equal(JSON.parse(readFileSync(file, 'utf8')).buckets.length, 1);
  });

  it('starts empty from a missing or damaged file, and skips a damaged entry', () => {
    const dir = folder();
    assert.deepEqual(new AgentUsage({ file: path.join(dir, 'none.json'), log: () => {}, now: () => NOW }).all(), []);
    const damaged = path.join(dir, 'bad.json');
    writeFileSync(damaged, '{ not json');
    assert.deepEqual(new AgentUsage({ file: damaged, log: () => {}, now: () => NOW }).all(), []);
    assert.deepEqual(parseAgentBuckets(JSON.stringify({ version: 1, buckets: [{ hour: NOW, provider: 'codex', turns: 1 }, { hour: 'x' }, 7] })), [{ hour: NOW, provider: 'codex', model: '', project: '', turns: 1 }]);
    assert.deepEqual(parseAgentBuckets(JSON.stringify({ version: 9, buckets: [] })), []);
  });
});
