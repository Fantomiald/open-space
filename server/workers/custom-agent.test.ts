import assert from 'node:assert/strict';
import { chmodSync, existsSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, it } from 'node:test';
import type { PermissionMode } from '../../shared/protocol.ts';
import { AGENTS, openCodeModeEnv, specOf } from './agents.ts';
import { findAddedAgent, findCatalog, unshimmed } from './run.ts';

const bin = mkdtempSync(path.join(os.tmpdir(), 'open-space-custom-'));
const program = path.join(bin, process.platform === 'win32' ? 'my-agent.cmd' : 'my-agent');
writeFileSync(program, process.platform === 'win32' ? '@echo off\n' : '#!/bin/sh\n');
chmodSync(program, 0o755);
const env = { PATH: bin, HOME: bin };

describe('an added agent’s launch', () => {
  it('finds its program on the cleaned PATH and passes the arguments and the line’s own environment', async () => {
    const launch = await findAddedAgent('MODEL_PROVIDER=ollama my-agent --acp "two words"', env);
    assert.deepEqual(launch, { file: program, args: ['--acp', 'two words'], env: { ...env, MODEL_PROVIDER: 'ollama' }, masked: ['ollama'] });
  });

  it('runs a Node script on the recent Node found, not on the PATH’s', { skip: process.platform === 'win32' }, async () => {
    const script = path.join(bin, 'node-agent');
    writeFileSync(script, '#!/usr/bin/env node\nconsole.log(1);\n');
    chmodSync(script, 0o755);
    const launch = await findAddedAgent('node-agent acp', env, '/opt/node22/bin/node');
    assert.deepEqual([launch?.file, launch?.args], ['/opt/node22/bin/node', [script, 'acp']]);
    assert.equal((await findAddedAgent('my-agent acp', env, '/opt/node22/bin/node'))?.file, program, 'another program starts as it is');
  });

  it('finds the catalog’s agents by their program, without running any', { skip: process.platform === 'win32' }, async () => {
    const folder = mkdtempSync(path.join(os.tmpdir(), 'open-space-catalog-'));
    writeFileSync(path.join(folder, 'goose'), '#!/bin/sh\ntouch "$0.ran"\n', { mode: 0o755 });
    assert.ok((await findCatalog({ PATH: folder, HOME: folder })).includes('goose'));
    assert.equal(existsSync(path.join(folder, 'goose.ran')), false);
  });

  it('takes an absolute path as it is', async () => {
    assert.equal((await findAddedAgent(`${JSON.stringify(program)} acp`, env))?.file, program);
  });

  it('is not launched when the line is refused or the program is not there', async () => {
    assert.equal(await findAddedAgent('', env), null);
    assert.equal(await findAddedAgent('my-agent | tee log', env), null);
    assert.equal(await findAddedAgent('my-agent "oops', env), null);
    assert.equal(await findAddedAgent('absent-agent acp', env), null);
    assert.equal(await findAddedAgent('./my-agent acp', env), null, 'no program is looked for relative to a folder');
    assert.equal(await findAddedAgent(`${path.join(bin, 'absent')} acp`, env), null);
  });

  it('runs what a Windows .cmd shim points to, never the shim itself', () => {
    const shims = mkdtempSync(path.join(os.tmpdir(), 'open-space-shim-'));
    const script = path.join(shims, 'script.cmd');
    writeFileSync(script, '@ECHO off\r\nIF EXIST "%dp0%\\node.exe" (\r\n  SET "_prog=%dp0%\\node.exe"\r\n)\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\\node_modules\\opencode-ai\\bin\\opencode" %*\r\n');
    assert.deepEqual(unshimmed({ file: script, args: ['acp'], env: {} }, 'win32'), { file: 'node.exe', args: [path.join(shims, 'node_modules', 'opencode-ai', 'bin', 'opencode'), 'acp'], env: {} });
    writeFileSync(path.join(shims, 'node.exe'), '');
    assert.equal(unshimmed({ file: script, args: ['acp'], env: {} }, 'win32').file, path.join(shims, 'node.exe'), 'the node next to the shim first');
    const native = path.join(shims, 'native.cmd');
    writeFileSync(native, '@ECHO off\r\n"%~dp0\\node_modules\\kimi\\kimi.exe"   %*\r\n');
    assert.deepEqual(unshimmed({ file: native, args: ['acp'], env: {} }, 'win32'), { file: path.join(shims, 'node_modules', 'kimi', 'kimi.exe'), args: ['acp'], env: {} });
    const unknown = path.join(shims, 'unknown.cmd');
    writeFileSync(unknown, '@echo off\r\nkimi %*\r\n');
    assert.deepEqual(unshimmed({ file: unknown, args: ['acp'], env: {} }, 'win32'), { file: unknown, args: ['acp'], env: {} });
    assert.deepEqual(unshimmed({ file: script, args: ['acp'], env: {} }, 'darwin'), { file: script, args: ['acp'], env: {} });
  });

  it('is never found by name like the registry’s agents', () => {
    assert.equal(specOf('acp-goose').launch('x', { node: null, codexScript: null }, {}), null);
    assert.equal(specOf('acp-goose').lenientModes, true);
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

  it('asks for every tool first, MCP tools included, then allows what only reads, in every mode, auto included', () => {
    for (const mode of ['manual', 'acceptEdits', 'plan', 'auto'] as const) {
      assert.equal(Object.keys(permission(mode))[0], '*', `${mode}: "*" leads, so the rules after it win`);
      for (const tool of ['bash', 'webfetch', 'websearch', 'task', 'open-space_create_session', 'open-space_create_trigger', 'playwright_browser_click']) assert.equal(decides(mode, tool), 'ask', `${mode} ${tool}`);
      for (const tool of ['read', 'glob', 'grep', 'list', 'todowrite', 'todoread']) assert.equal(decides(mode, tool), 'allow', `${mode} ${tool}`);
      assert.equal(decides(mode, 'read', '/work/.env'), 'ask', `${mode}: a .env file is still asked, as OpenCode does`);
    }
    assert.equal(decides('manual', 'edit'), 'ask');
    assert.equal(decides('acceptEdits', 'edit'), 'allow');
    assert.equal(decides('auto', 'edit'), 'allow', 'auto edits as accept edits does, and puts the rest to Open Space');
    assert.equal(decides('auto', 'bash'), 'ask');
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
