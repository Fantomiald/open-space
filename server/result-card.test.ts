import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { FileDiff } from '../shared/protocol.ts';
import { CommandLog, essence, readResult } from './result-card.ts';

const ran = (log: CommandLog, id: string, detail: string, ok = true, lines: string[] = []) => {
  log.note({ k: 'act', who: 'chef', id, tool: 'Bash', detail });
  log.note({ k: 'act_done', who: 'chef', id, ok, output: { lines, total: lines.length } });
};

describe('the checks of a result card', () => {
  it('reads how a command ended, alone or in a chain of &&', () => {
    const log = new CommandLog();
    ran(log, '1', 'cd app && npm test && npm run lint');
    assert.equal(log.check('npm test').status, 'passed');
    assert.equal(log.check('npm run build').status, 'unseen');
    ran(log, '2', 'npm test', false);
    assert.equal(log.check('npm test').status, 'failed');
  });

  it('does not trust an exit code hidden by a pipe, a ; or ||, nor a command left in the background', () => {
    for (const command of ['npm test | tail', 'npm test; echo done', 'npm test || true', 'npm test &', 'npm test\necho done', 'npm run build || npm test', 'echo "; npm test"']) {
      const log = new CommandLog();
      ran(log, '1', command);
      assert.equal(log.check('npm test').status, 'unseen', command);
    }
    const log = new CommandLog();
    ran(log, '1', 'npm test', true, ['Command running in background with ID: b1']);
    assert.equal(log.check('npm test').status, 'unseen');
  });

  it('knows the last part of a command, and a check written with its folder or its environment', () => {
    for (const command of ['export PATH=/n/bin:$PATH; npm test', 'node server.js & sleep 1\nnpm test', 'cd /b && export CI=1 && npm test']) {
      const log = new CommandLog();
      ran(log, '1', command);
      assert.equal(log.check('npm test').status, 'passed', command);
    }
    assert.equal(essence('cd /a/b && export PATH=/n/bin:$PATH && npm test && npm run lint'), 'npm test && npm run lint');
    assert.equal(essence('cd /a'), 'cd /a');
    assert.equal(essence('export PATH=/n/bin:$PATH; node --test'), 'node --test');
  });

  it('keeps what it wrote, and says it failed before', () => {
    const log = new CommandLog();
    ran(log, '1', 'npm test && npm run lint', false);
    ran(log, '2', 'npm test', true, ['ok']);
    assert.equal(log.check('npm test').fixed, undefined, 'the lint may be what failed');
    ran(log, '3', 'cd app && npm test', false, ['# fail 1']);
    assert.deepEqual(log.check('npm test'), { command: 'npm test', status: 'failed', output: { lines: ['# fail 1'], total: 1 } });
    ran(log, '4', 'npm test', true, ['ok']);
    assert.deepEqual(log.check('npm test'), { command: 'npm test', status: 'passed', output: { lines: ['ok'], total: 1 }, fixed: true });
  });

  it('is stale once a file changed after it', () => {
    const log = new CommandLog();
    ran(log, '1', 'npm test 2>&1');
    log.note({ k: 'diff', who: 'chef', id: 'e1', diff: {} as FileDiff });
    assert.equal(log.check('npm test 2>&1').status, 'stale');
    ran(log, '2', 'npm test 2>&1');
    assert.equal(log.check('npm test 2>&1').status, 'passed');
  });
});

describe('readResult', () => {
  const picture = { path: '/a/after.png', label: ' After\n export ' };

  it('keeps short names and each check once', () => {
    assert.deepEqual(readResult({ title: ' Export  button ', items: [picture], checks: ['npm test', { command: 'cd /a && npm test', label: 'Tests' }, ''] }), {
      title: 'Export button', items: [{ path: '/a/after.png', label: 'After export' }], checks: [{ command: 'npm test', label: '' }],
    });
  });

  it('takes checks alone, for work without a screen', () => {
    assert.deepEqual(readResult({ title: 'API', checks: ['npm test'] }), { title: 'API', items: [], checks: [{ command: 'npm test', label: '' }] });
  });

  it('refuses a card with nothing to see', () => {
    assert.deepEqual(readResult({ title: 'API', items: [picture, { path: '/a/server.ts', label: 'Code' }] }), { error: 'notVisual' });
    assert.deepEqual(readResult({ title: 'API', items: [] }), { error: 'noItems' });
    assert.deepEqual(readResult({ items: [picture] }), { error: 'noTitle' });
    assert.deepEqual(readResult({ title: 'API', items: Array(9).fill(picture) }), { error: 'tooMany' });
  });
});
