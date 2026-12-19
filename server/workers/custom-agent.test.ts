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

  /** What OpenCode decides for a tool and a pattern: its build agent's `* allow`, then the inline rules, the last match winning (seen with `opencode debug agent build`). */
  const decides = (mode: PermissionMode, tool: string, pattern = '*') => {
    const glob = (rule: string, value: string) => new RegExp(`^${rule.replace(/[.+?^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*')}$`).test(value);
    const rules: [string, string, string][] = [['*', '*', 'allow']];
    for (const [name, value] of Object.entries(permission(mode) ?? {})) {
      if (typeof value === 'string') rules.push([name, '*', value]);
      else for (const [each, action] of Object.entries(value as Record<string, string>)) rules.push([name, each, action]);
    }
    return rules.filter(([name, each]) => glob(name, tool) && glob(each, pattern)).at(-1)?.[2];
  };

  it('asks for every tool first, MCP tools included, then allows what only reads, in manual, accept edits and plan', () => {
    for (const mode of ['manual', 'acceptEdits', 'plan'] as const) {
      assert.equal(Object.keys(permission(mode))[0], '*', `${mode}: "*" leads, so the rules after it win`);
      for (const tool of ['bash', 'webfetch', 'websearch', 'task', 'open-space_create_session', 'open-space_create_trigger', 'playwright_browser_click']) assert.equal(decides(mode, tool), 'ask', `${mode} ${tool}`);
      for (const tool of ['read', 'glob', 'grep', 'list', 'todowrite', 'todoread']) assert.equal(decides(mode, tool), 'allow', `${mode} ${tool}`);
      assert.equal(decides(mode, 'read', '/work/.env'), 'ask', `${mode}: a .env file is still asked, as OpenCode does`);
    }
    assert.equal(decides('manual', 'edit'), 'ask');
    assert.equal(decides('acceptEdits', 'edit'), 'allow');
    assert.equal(permission('auto'), null);
    assert.deepEqual(openCodeModeEnv('auto'), {});
  });

  it('never lets plan write: its plan agent, and edits denied on top', () => {
    assert.deepEqual(AGENTS.opencode.sessionModes.plan, ['plan']);
    assert.equal(decides('plan', 'edit'), 'deny');
  });

  it('is the registry’s modeEnv', () => {
    assert.equal(AGENTS.opencode.modeEnv, openCodeModeEnv);
    assert.equal(AGENTS.codex.modeEnv, undefined);
  });
});
