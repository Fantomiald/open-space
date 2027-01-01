import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { describe, it } from 'node:test';
import { AGENT_CATALOG } from './agent-catalog-data.ts';
import { parseCustomCommand } from './custom-command.ts';
import { accountBase, type AddedAgent, askModes, baseOf, isWorkerCli, newAccountId, newSessionProvider, PROVIDERS, providerCan, type ProviderCapability, providerName, providerOrder, relayList } from './providers.ts';

const goose: AddedAgent = { id: 'acp-goose', name: 'Goose', command: 'goose acp', on: true, model: '' };

describe('providerName', () => {
  it('names an added agent as it was given, the others by their maker', () => {
    assert.equal(providerName('acp-goose', { agents: [goose] }, 'Agent'), 'Goose');
    assert.equal(providerName('acp-goose', { agents: [] }, 'Agent'), 'Agent', 'removed since');
    assert.equal(providerName('claude', undefined, 'Agent'), 'Claude');
    assert.equal(providerName('codex', { agents: [goose] }, 'Agent'), 'Codex');
  });
});

describe('relayList', () => {
  const accounts = [{ id: 'second', paid: false }, { id: 'metered', paid: true }];

  it('puts a new subscription after the other Claude accounts, and leaves out an account paid per use', () => {
    assert.deepEqual(relayList(['claude', 'codex'], accounts), ['claude', 'account:second', 'codex']);
    assert.deepEqual(relayList(['codex', 'claude', 'gemini'], accounts, 'codex'), ['codex', 'claude', 'account:second', 'gemini']);
  });

  it('keeps the order the user set, the default one first, without the accounts that are gone', () => {
    assert.deepEqual(relayList(['claude', 'codex', 'account:metered', 'account:gone', 'account:second'], accounts), ['claude', 'codex', 'account:metered', 'account:second']);
    assert.deepEqual(relayList(['claude', 'codex', 'account:second'], accounts, 'account:second'), ['account:second', 'claude', 'codex']);
  });
});

describe('providerOrder', () => {
  it('puts the saved order first, then every other agent, the removed ones left out', () => {
    assert.deepEqual(providerOrder({ agents: [goose], providerFallbackOrder: ['gemini', 'acp-gone', 'claude'] }), ['gemini', 'claude', 'codex', 'kimi', 'opencode', 'acp-goose']);
  });
});

describe('the agents’ catalog', () => {
  it('holds agents that can be added as they are: an id of its own, a name that fits, a command that runs', () => {
    const ids = AGENT_CATALOG.map((agent) => agent.id);
    assert.equal(new Set(ids).size, ids.length);
    for (const { id, name, command, site } of AGENT_CATALOG) {
      assert.ok(isWorkerCli(`acp-${id}`), id);
      assert.ok(name.length > 0 && name.length <= 30, name);
      assert.ok(parseCustomCommand(command).ok, command);
      assert.match(site, /^https:\/\//);
    }
  });

  it('has the logos it says', () => {
    for (const { id, logo } of AGENT_CATALOG) assert.equal(existsSync(new URL(`../public/agents/${id}.svg`, import.meta.url)), !!logo, id);
  });
});

describe('newSessionProvider', () => {
  it('starts on the default agent when it is ready, else on Claude', () => {
    assert.equal(newSessionProvider({ defaultProvider: 'opencode' }, ['opencode', 'codex'], true), 'opencode');
    assert.equal(newSessionProvider({ defaultProvider: 'opencode' }, ['codex'], true), 'claude');
    assert.equal(newSessionProvider({}, ['codex'], true), 'claude');
    assert.equal(newSessionProvider({ defaultProvider: 'claude' }, ['codex'], true), 'claude');
    assert.equal(newSessionProvider({ defaultProvider: 'opencode', providerFallbackOrder: ['gemini', 'claude', 'codex'] }, ['codex', 'gemini'], true), 'gemini', 'the user’s own order, Claude second');
  });

  it('without Claude Code, takes the first ready agent of the fallback order, the unlisted ones last', () => {
    assert.equal(newSessionProvider({ providerFallbackOrder: ['gemini', 'codex'] }, ['codex', 'gemini'], false), 'gemini');
    assert.equal(newSessionProvider({ providerFallbackOrder: ['gemini'] }, ['kimi'], false), 'kimi');
    assert.equal(newSessionProvider({ defaultProvider: 'codex', providerFallbackOrder: ['gemini'] }, ['codex', 'gemini'], false), 'codex');
    assert.equal(newSessionProvider({}, [], false), 'claude', 'no agent at all: today’s message');
  });
});

const ALL: ProviderCapability[] = ['effort', 'fastMode', 'ultracode', 'account', 'remote', 'duplicate', 'aside', 'views', 'suggestions', 'cacheTimer', 'compact', 'chrome', 'testers', 'resumeList', 'roles', 'restrict', 'slashCommands'];

describe('providerCan', () => {
  it('gives Claude Code every capability, with or without a provider named', () => {
    for (const capability of ALL) {
      assert.equal(providerCan(undefined, capability), true, capability);
      assert.equal(providerCan('claude', capability), true, capability);
    }
  });

  it('keeps roles for the native role file only: an agent gets the role as text, the editors show the field anyway', () => {
    assert.equal(providerCan('codex', 'roles'), false);
  });

  it('gives the agents of the registry going back and copies, Codex its past conversations too, and nothing else', () => {
    for (const cli of Object.keys(PROVIDERS)) for (const capability of ALL) assert.equal(providerCan(cli, capability), capability === 'duplicate' || (cli === 'codex' && capability === 'resumeList'), `${cli} ${capability}`);
  });
});

describe('accountBase', () => {
  it('tells another account of an agent by its id, and nothing else', () => {
    assert.equal(accountBase('acp-codex--2'), 'codex');
    assert.equal(accountBase('acp-grok-build--work'), 'acp-grok-build');
    for (const other of ['codex', 'acp-goose', 'acp-own-1', 'acp-codex--', 'acp-opencode--2', 'acp-goose--2', 'claude', 'custom', 'acp-codex--../x']) assert.equal(accountBase(other), null, other);
    assert.equal(baseOf('acp-kimi--2'), 'kimi');
    assert.deepEqual(askModes('acp-codex--2'), askModes('codex'));
  });

  it('gives a new account a free id', () => {
    assert.equal(newAccountId('codex', [{ ...goose, id: 'acp-codex--2' }]), 'acp-codex--3');
    assert.equal(newAccountId('acp-grok-build', []), 'acp-grok-build--2');
  });
});
