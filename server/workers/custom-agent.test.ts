import assert from 'node:assert/strict';
import { chmodSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import type { PermissionMode } from '../../shared/protocol.ts';
import { AGENTS, openCodeModeEnv } from './agents.ts';
import { findCustomAgent } from './run.ts';

const bin = mkdtempSync(path.join(os.tmpdir(), 'open-space-custom-'));
const program = path.join(bin, process.platform === 'win32' ? 'my-agent.cmd' : 'my-agent');
writeFileSync(program, process.platform === 'win32' ? '@echo off\n' : '#!/bin/sh\n');
chmodSync(program, 0o755);
const env = { PATH: bin, HOME: bin };

describe('the custom agent’s launch', () => {
  it('finds its program on the cleaned PATH and passes the arguments and the line’s own environment', async () => {
    const launch = await findCustomAgent('MODEL_PROVIDER=ollama my-agent --acp "two words"', env);
    assert.deepEqual(launch, { file: program, args: ['--acp', 'two words'], env: { ...env, MODEL_PROVIDER: 'ollama' } });
  });

  it('takes an absolute path as it is', async () => {
    assert.equal((await findCustomAgent(`${JSON.stringify(program)} acp`, env))?.file, program);
  });

  it('is not launched when the line is refused or the program is not there', async () => {
    assert.equal(await findCustomAgent('', env), null);
    assert.equal(await findCustomAgent('my-agent | tee log', env), null);
    assert.equal(await findCustomAgent('my-agent "oops', env), null);
    assert.equal(await findCustomAgent('absent-agent acp', env), null);
    assert.equal(await findCustomAgent('./my-agent acp', env), null, 'no program is looked for relative to a folder');
    assert.equal(await findCustomAgent(`${path.join(bin, 'absent')} acp`, env), null);
  });

  it('is never found by name like the registry’s agents', () => {
    assert.equal(AGENTS.custom.launch('x', { node: null, codexScript: null }, {}), null);
    assert.equal(AGENTS.custom.lenientModes, true);
    assert.equal(AGENTS.opencode.lenientModes, undefined);
  });
});

describe('OpenCode’s permission modes', () => {
  const permission = (mode: PermissionMode) => {
    const content = openCodeModeEnv(mode).OPENCODE_CONFIG_CONTENT;
    return content ? JSON.parse(content).permission : null;
  };

  it('asks for edits and commands in manual, for commands in accept edits, and leaves auto to its own config', () => {
    assert.deepEqual(permission('manual'), { edit: 'ask', bash: 'ask', webfetch: 'ask' });
    assert.deepEqual(permission('acceptEdits'), { bash: 'ask', webfetch: 'ask' });
    assert.equal(permission('auto'), null);
    assert.deepEqual(openCodeModeEnv('auto'), {});
  });

  it('never lets plan write: its plan agent, and edits denied on top', () => {
    assert.deepEqual(AGENTS.opencode.sessionModes.plan, ['plan']);
    assert.deepEqual(permission('plan'), { edit: 'deny', bash: 'ask', webfetch: 'ask' });
  });

  it('is the registry’s modeEnv', () => {
    assert.equal(AGENTS.opencode.modeEnv, openCodeModeEnv);
    assert.equal(AGENTS.codex.modeEnv, undefined);
  });
});
