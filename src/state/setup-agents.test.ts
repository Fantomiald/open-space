import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { ASK_MODES } from '../../shared/providers.ts';
import { askModeFor, installCommand, setupAgents, setupDefault } from './setup-agents.ts';

const claude = { found: true, version: '2.1.306' };
const account = { loggedIn: true };

describe('the agents of the onboarding', () => {
  it('says of each agent whether it is ready, signed out or missing', () => {
    const agents = setupAgents({ claude: { found: false }, account: null, status: { codex: 'ready', gemini: 'signedOut' }, preferences: {} });
    assert.deepEqual(agents, [{ cli: 'claude', state: 'missing' }, { cli: 'codex', state: 'ready' }, { cli: 'gemini', state: 'signedOut' }, { cli: 'kimi', state: 'missing' }, { cli: 'opencode', state: 'missing' }]);
  });

  it('needs an account for Claude Code, and leaves out an agent turned off in the settings', () => {
    const agents = setupAgents({ claude, account: { loggedIn: false }, status: { 'acp-goose': 'ready' }, preferences: { kimiWorker: false, agents: [{ id: 'acp-goose', name: 'Goose', on: true, model: '' }] } });
    assert.deepEqual(agents.map((agent) => `${agent.cli} ${agent.state}`), ['claude signedOut', 'codex missing', 'gemini missing', 'opencode missing', 'acp-goose ready']);
  });

  it('takes the only ready agent, keeps a pick while it is ready, and none when none is', () => {
    const codexOnly = setupAgents({ claude: { found: false }, account: null, status: { codex: 'ready', gemini: 'signedOut' }, preferences: {} });
    assert.equal(setupDefault(codexOnly, null, {}), 'codex');
    assert.equal(setupDefault(codexOnly, 'gemini', {}), 'codex');
    const both = setupAgents({ claude, account, status: { codex: 'ready' }, preferences: {} });
    assert.equal(setupDefault(both, null, {}), 'claude');
    assert.equal(setupDefault(both, 'codex', {}), 'codex');
    assert.equal(setupDefault(both, null, { defaultProvider: 'codex' }), 'codex');
    assert.equal(setupDefault(setupAgents({ claude: { found: false }, account: null, status: {}, preferences: {} }), 'claude', {}), null);
  });

  it('gives the command of the computer it runs on', () => {
    assert.match(installCommand('gemini', false), /install\.sh/);
    assert.match(installCommand('gemini', true), /install\.ps1/);
    assert.match(installCommand('acp-goose', false), /goose/);
    assert.equal(installCommand('acp-own-1', false), '');
  });

  it('keeps the closest mode an agent has', () => {
    assert.equal(askModeFor(ASK_MODES.codex, 'acceptEdits'), 'auto');
    assert.equal(askModeFor(ASK_MODES.opencode, 'auto'), 'acceptEdits');
    assert.equal(askModeFor(ASK_MODES.kimi, 'auto'), 'manual');
    assert.equal(askModeFor(ASK_MODES.claude, 'manual'), 'manual');
  });
});
