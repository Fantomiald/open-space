import assert from 'node:assert/strict';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { DEFAULT_PREFERENCES, Settings, parsePreferences } from './settings.ts';

const folder = mkdtempSync(path.join(os.tmpdir(), 'office-settings-'));
after(() => rmSync(folder, { recursive: true, force: true, maxRetries: 10 }));

describe('the number of live sessions', () => {
  it('keeps a whole number from 3 to 40, else leaves it out', () => {
    for (const maxLive of [3, 12, 40]) assert.deepEqual(parsePreferences({ maxLive }), { maxLive });
    for (const maxLive of [0, 2, 41, 3.5, -5, '12', '', null, NaN]) assert.deepEqual(parsePreferences({ maxLive }), {}, String(maxLive));
    assert.equal(DEFAULT_PREFERENCES.maxLive, undefined, 'absent means the default');
  });
});

describe('the image settings', () => {
  it('default to automatic with the relay on, keep an agent that draws, drop any other', () => {
    assert.equal(DEFAULT_PREFERENCES.imageAgent, 'off', 'no picture until the user chooses who draws');
    assert.deepEqual(parsePreferences({ imageAgent: 'off' }), { imageAgent: 'off' });
    assert.deepEqual(parsePreferences({ imageAgent: 'auto' }), { imageAgent: 'auto' });
    assert.equal(DEFAULT_PREFERENCES.imageRelay, true);
    assert.deepEqual(parsePreferences({ imageAgent: 'gemini', imageRelay: false }), { imageAgent: 'gemini', imageRelay: false });
    assert.deepEqual(parsePreferences({ imageAgent: 'kimi' }), {}, 'Kimi draws nothing');
    assert.deepEqual(parsePreferences({ imageAgent: 'claude', imageRelay: 'yes' }), {});
  });
});

describe('settings', () => {
  it('keeps how the open sessions show, and refuses what is not a choice', () => {
    assert.deepEqual(parsePreferences({ sessionLayout: 'tabs', tabsBySection: false, quietTabs: 7, restoreTabs: false, nextAfterAnswer: true }), { sessionLayout: 'tabs', tabsBySection: false, quietTabs: 7, restoreTabs: false, nextAfterAnswer: true });
    assert.deepEqual(parsePreferences({ sessionLayout: 'grid', tabsBySection: 1, quietTabs: 3, restoreTabs: 'no' }), {});
  });

  it('keeps only what is valid from the page: absolute folders, known modes, a short note', () => {
    assert.deepEqual(parsePreferences({ roots: ['~/radar', '~'] }, '/home/me'), { roots: [path.resolve('/home/me/radar'), path.resolve('/home/me')] });
    assert.deepEqual(parsePreferences({ roots: ['/a/b', 'relative', '/a/b/', 3], permissionMode: 'bypassPermissions', model: 'opus; rm -rf', agentNote: ` ${'x'.repeat(700)} `, festivals: 'yes' }), {
      roots: [path.resolve('/a/b')], agentNote: 'x'.repeat(600),
    });
    assert.deepEqual(parsePreferences({ model: 'claude-opus-5-5', permissionMode: 'plan', defaultFolder: '' }), { model: 'claude-opus-5-5', permissionMode: 'plan', defaultFolder: '' });
    assert.deepEqual(parsePreferences('nope'), {});
    assert.deepEqual(parsePreferences({ language: 'en' }), { language: 'en' });
    assert.deepEqual(parsePreferences({ language: 'de' }), {}, 'a language Atrium does not speak');
    assert.deepEqual(parsePreferences({ effort: 'xhigh', timeFormat: '12h', timestamps: true, turnDuration: false, reduceMotion: 'yes' }), { effort: 'xhigh', timeFormat: '12h', timestamps: true, turnDuration: false });
    assert.deepEqual(parsePreferences({ effort: 'ultra', timeFormat: 'swatch' }), {});
    assert.deepEqual(parsePreferences({ windowStyle: 'terminal' }), { windowStyle: 'terminal' });
    assert.equal(parsePreferences({ terminalMode: 'internal' }).terminalMode, 'internal');
    assert.deepEqual(parsePreferences({ terminalMode: 'tmux' }), {}, 'an unknown mode is left out: an older settings file has none, which means an outside window');
    assert.deepEqual(parsePreferences({ windowStyle: 'matrix' }), {});
    assert.deepEqual(parsePreferences({ remoteByDefault: true }), { remoteByDefault: true });
    assert.deepEqual(parsePreferences({ forges: { github: true, gitea: 'yes', gitlab: true } }), { forges: { github: true } }, 'only the forges known, on or off');
    assert.deepEqual(parsePreferences({ remoteByDefault: 'yes' }), {});
    assert.deepEqual(parsePreferences({ tagColors: true }), {}, 'a removed setting is ignored');
    assert.deepEqual(parsePreferences({ detailedActions: true }), { detailedActions: true });
    assert.deepEqual(parsePreferences({ detailedActions: 'yes' }), {});
    assert.deepEqual(parsePreferences({ promptSuggestions: false }), { promptSuggestions: false });
    assert.deepEqual(parsePreferences({ promptSuggestions: 'no' }), {});
    assert.deepEqual(parsePreferences({ accountsBrowser: 'chrome' }), { accountsBrowser: 'chrome' });
    assert.deepEqual(parsePreferences({ accountsBrowser: 'firefox' }), {}, 'an unknown browser is left out');
    assert.deepEqual(DEFAULT_PREFERENCES.keptSites, [], 'Google’s sites are built in: the list holds the user’s own');
    assert.deepEqual(parsePreferences({ keptSites: [' SSO.Example.org ', 'example.com', 'sso.example.org', 'xn--bcher-kva.example'] }), { keptSites: ['sso.example.org', 'example.com', 'xn--bcher-kva.example'] });
    assert.deepEqual(parsePreferences({ keptSites: [] }), { keptSites: [] });
    const refused = ['https://sso.example.org', 'sso.example.org/path', 'sso.example.org:8443', '*.example.org', '.example.org', 'example.org.', 'localhost', 'com', '192.168.1.10', 'exa mple.org', 'under_score.example.org', '-bad.example.org', '', `${'a'.repeat(64)}.example.org`, 3, null];
    for (const entry of refused) assert.deepEqual(parsePreferences({ keptSites: [entry] }), { keptSites: [] }, String(entry));
    assert.deepEqual(parsePreferences({ keptSites: 'example.org' }), {}, 'not a list: left out');
    assert.equal(parsePreferences({ keptSites: Array.from({ length: 80 }, (_, i) => `s${i}.example.org`) }).keptSites?.length, 50);
    assert.deepEqual(parsePreferences({ isolate: 'always' }), { isolate: 'always' });
    assert.deepEqual(parsePreferences({ isolate: 'sometimes' }), {}, 'an unknown way to isolate is left out');
    assert.deepEqual(parsePreferences({ shortcuts: { search: 'Mod+p', hide: 'Escape' } }), { shortcuts: { search: 'Mod+p' } }, 'the shortcuts the user changed, the invalid ones left out');
    assert.deepEqual(parsePreferences({ cacheTimer: true, cacheTtl: '5m', cacheLead: 2, cacheCostLimit: 0.25, cacheCostStyle: 'times' }), { cacheTimer: true, cacheTtl: '5m', cacheLead: 2, cacheCostLimit: 0.25, cacheCostStyle: 'times' });
    assert.deepEqual(parsePreferences({ cacheTimer: 'on', cacheTtl: '30m', cacheLead: 3, cacheCostLimit: 0.3, cacheCostStyle: 'eur' }), {}, 'a cache choice not offered is left out');
    assert.deepEqual(parsePreferences({ claude: { enableWorkflows: false, crossSessionInbound: 'hold', outputStyle: 'Concis', workflowSizeGuideline: 'huge', ultracode: true, env: { A: '1' } } }).claude, {
      enableWorkflows: false, crossSessionInbound: 'hold', outputStyle: 'Concis',
    }, 'only the keys Atrium offers, with known values');
  });

  it('moves an unreadable settings file aside rather than writing over it', async (t) => {
    t.mock.method(console, 'error', () => {});
    const file = path.join(folder, 'corrupt.json');
    writeFileSync(file, '{"onboarded": true, "model": "op');
    const settings = new Settings(file);
    await settings.load();
    assert.equal(settings.onboarded, false);
    await settings.update({ model: 'sonnet' });
    const aside = readdirSync(folder).filter((name) => name.startsWith('corrupt.json.corrupt-'));
    assert.equal(aside.length, 1);
    assert.equal(readFileSync(path.join(folder, aside[0]!), 'utf8'), '{"onboarded": true, "model": "op');
  });

  it('a settings file from before worktrees offers to isolate when the folder is taken', async () => {
    const file = path.join(folder, 'older.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, model: 'opus', idleCompact: 30 }));
    const settings = new Settings(file);
    await settings.load();
    assert.equal(settings.preferences.isolate, 'busy');
    assert.equal(DEFAULT_PREFERENCES.isolate, 'busy');
    assert.deepEqual([settings.preferences.cacheTimer, settings.preferences.cacheTtl, settings.preferences.cacheLead, settings.preferences.cacheCostLimit, settings.preferences.cacheCostStyle], [false, 'auto', 0, 0.5, 'usd'], 'the cache timer, off');
  });

  it('a settings file from before the workers has both of them on, on their CLI’s own model', async () => {
    const file = path.join(folder, 'before-workers.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, model: 'opus' }));
    const settings = new Settings(file);
    await settings.load();
    const { codexWorker, codexModel, geminiWorker, geminiModel } = settings.preferences;
    assert.deepEqual({ codexWorker, codexModel, geminiWorker, geminiModel }, { codexWorker: true, codexModel: '', geminiWorker: true, geminiModel: '' });
  });

  it('a settings file from before the provider fallback asks at the limit, Codex first', async () => {
    const file = path.join(folder, 'before-provider-fallback.json');
    writeFileSync(file, JSON.stringify({ onboarded: true }));
    const settings = new Settings(file);
    await settings.load();
    const { providerFallback, providerFallbackOrder } = settings.preferences;
    assert.deepEqual({ providerFallback, providerFallbackOrder }, { providerFallback: false, providerFallbackOrder: ['claude', 'codex', 'gemini', 'kimi', 'opencode'] });
  });

  it('a settings file from before an agent was added gets it on, last in the order', async () => {
    const file = path.join(folder, 'before-kimi.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, geminiWorker: false, geminiModel: 'gemini-3', providerFallbackOrder: ['gemini', 'codex'] }));
    const settings = new Settings(file);
    await settings.load();
    const { geminiWorker, geminiModel, kimiWorker, kimiModel, providerFallbackOrder } = settings.preferences;
    assert.deepEqual({ geminiWorker, geminiModel, kimiWorker, kimiModel, providerFallbackOrder }, { geminiWorker: false, geminiModel: 'gemini-3', kimiWorker: true, kimiModel: '', providerFallbackOrder: ['claude', 'gemini', 'codex', 'kimi', 'opencode'] });
  });

  it('keeps the provider fallback on and its order, without unknown or repeated agents, the missing ones last', () => {
    assert.deepEqual(parsePreferences({ providerFallback: true, providerFallbackOrder: ['gemini', 'codex'] }), { providerFallback: true, providerFallbackOrder: ['claude', 'gemini', 'codex', 'kimi', 'opencode'] });
    assert.deepEqual(parsePreferences({ providerFallback: 'yes', providerFallbackOrder: ['gemini', 'gemini', 'claude', 3] }), { providerFallbackOrder: ['gemini', 'claude', 'codex', 'kimi', 'opencode'] });
    assert.deepEqual(parsePreferences({ providerFallbackOrder: ['claude', 'codex', 'account:second', 'account:', 'account:A b'] }), { providerFallbackOrder: ['claude', 'codex', 'account:second', 'gemini', 'kimi', 'opencode'] });
    assert.deepEqual(parsePreferences({ providerFallbackOrder: 'codex' }), {});
    assert.deepEqual(parsePreferences({ relaysOff: ['account:second', 'codex', 'codex', 'account:', 3] }), { relaysOff: ['account:second', 'codex'] });
  });

  it('a settings file from before OpenCode and the custom agent has both on, no command, Claude as the default agent', async () => {
    const file = path.join(folder, 'before-opencode.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, kimiWorker: false }));
    const settings = new Settings(file);
    await settings.load();
    const { opencodeWorker, opencodeModel, agents, defaultProvider } = settings.preferences;
    assert.deepEqual({ opencodeWorker, opencodeModel, agents, defaultProvider }, { opencodeWorker: true, opencodeModel: '', agents: undefined, defaultProvider: 'claude' });
  });

  it('keeps the one custom agent of a file from before there could be several, under the id its sessions know', async () => {
    const file = path.join(folder, 'one-custom-agent.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, customName: 'Goose', customCommand: 'goose acp', customWorker: false, customModel: 'big', defaultProvider: 'custom' }));
    const settings = new Settings(file);
    await settings.load();
    assert.deepEqual(settings.preferences.agents, [{ id: 'custom', name: 'Goose', command: 'goose acp', on: false, model: 'big' }]);
    assert.equal(settings.preferences.defaultProvider, 'custom');
    await settings.update({ agents: [] });
    const again = new Settings(file);
    await again.load();
    assert.deepEqual(again.preferences.agents, [], 'removed, it does not come back');
  });

  it('keeps the default agent among those a session may run on', () => {
    for (const defaultProvider of ['claude', 'opencode', 'custom', 'acp-goose'] as const) assert.deepEqual(parsePreferences({ defaultProvider }), { defaultProvider });
    for (const defaultProvider of ['gpt', 'acp-', 'acp-../x', 'acp-Goose']) assert.deepEqual(parsePreferences({ defaultProvider }), {});
  });

  it('keeps of the added agents a known id once, a name on one short line and a command', () => {
    const { agents } = parsePreferences({ agents: [
      { id: 'acp-goose', name: '  My\nagent  ', command: ' goose acp ', on: true, model: ' big ', other: 1 },
      { id: 'acp-goose', name: 'Twice', command: 'goose acp' },
      { id: 'codex', name: 'Codex', command: 'codex' },
      { id: 'acp-empty', name: 'Empty', command: '  ' },
      { id: 'acp-long', name: 'Long', command: 'c'.repeat(1001) },
      { id: 'acp-name', name: 'n'.repeat(80), command: 'x' },
      'acp-text',
    ] });
    assert.deepEqual(agents?.map((agent) => agent.id), ['acp-goose', 'acp-name']);
    assert.deepEqual(agents?.[0], { id: 'acp-goose', name: 'My agent', command: 'goose acp', on: true, model: 'big' });
    assert.equal(agents?.[1].name.length, 30);
  });

  it('keeps a worker turned off, and a model trimmed to 100 characters', () => {
    assert.deepEqual(parsePreferences({ codexWorker: false, geminiWorker: 'no', codexModel: '  gpt-5.5-codex  ', geminiModel: 42 }), { codexWorker: false, codexModel: 'gpt-5.5-codex' });
    assert.equal(parsePreferences({ geminiModel: 'g'.repeat(150) }).geminiModel?.length, 100);
  });

  it('a settings file from before the phones’ permissions lets them have the notes, and nothing else', async () => {
    const file = path.join(folder, 'before-permissions.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, phoneAccess: true }));
    const settings = new Settings(file);
    await settings.load();
    assert.deepEqual(settings.preferences.devicePermissions, { notes: true, files: false, branches: false, triggers: false, preferences: false, full: false });
  });

  it('needs the first start until it is done, and keeps the notifications of an older file', async () => {
    const file = path.join(folder, 'settings.json');
    writeFileSync(file, JSON.stringify({ notifications: false }));
    const settings = new Settings(file);
    await settings.load();
    assert.equal(settings.onboarded, false);
    assert.equal(settings.notifications, false);
    await settings.update({ roots: ['/w'], agentNote: 'Tutoie-moi.' }, true);
    const reloaded = new Settings(file);
    await reloaded.load();
    assert.equal(reloaded.onboarded, true);
    assert.deepEqual(reloaded.preferences, { ...DEFAULT_PREFERENCES, notifications: false, roots: [path.resolve('/w')], agentNote: 'Tutoie-moi.' });
    assert.equal(JSON.parse(readFileSync(file, 'utf8')).onboarded, true);
  });

  it('shows a new onboarding once to those who went through an older one, and keeps them returning meanwhile', async () => {
    const file = path.join(folder, 'settings.json');
    writeFileSync(file, JSON.stringify({ onboarded: true, agentNote: 'Tutoie-moi.' }));
    const settings = new Settings(file);
    await settings.load();
    assert.equal(settings.onboarded, false);
    assert.equal(settings.returning, true);
    await settings.update({ model: 'opus' });
    const meanwhile = new Settings(file);
    await meanwhile.load();
    assert.equal(meanwhile.returning, true);
    await meanwhile.update({}, true);
    const done = new Settings(file);
    await done.load();
    assert.equal(done.onboarded, true);
    assert.equal(done.preferences.agentNote, 'Tutoie-moi.');
  });
});

describe('saved window styles', () => {
  const colors = { bg: '#21222C', surface: '#282932', border: '#44475a', text: '#f8f8f2', muted: '#7a86b8', accent: '#ff7ab6' };

  it('keeps valid styles with a trimmed name and lowercase colours, and drops the broken ones', () => {
    const found = parsePreferences({
      customStyleId: 'style-a',
      customStyles: [
        { id: 'style-a', name: '  Rose   de nuit ', colors },
        { id: 'style-a', name: 'Twice', colors },
        { id: 'style-b', name: '   ', colors },
        { id: 'style-c', name: 'Broken', colors: { ...colors, accent: 'pink' } },
      ],
    });
    assert.equal(found.customStyleId, 'style-a');
    assert.deepEqual(found.customStyles, [{ id: 'style-a', name: 'Rose de nuit', colors: { ...colors, bg: '#21222c' } }]);
  });

  it('keeps the colours changed on a built-in style, and nothing for an unknown one', () => {
    const found = parsePreferences({ styleOverrides: { terminal: colors, custom: colors, unknown: colors, nord: { ...colors, bg: 'nope' } } });
    assert.deepEqual(found.styleOverrides, { terminal: { ...colors, bg: '#21222c' } });
  });

  it('ignores styles that are not a list', () => {
    assert.equal(parsePreferences({ customStyles: { id: 'style-a' } }).customStyles, undefined);
  });
});

describe('the checkpoints setting', () => {
  it('keeps them by default, until it is turned off', () => {
    assert.equal(DEFAULT_PREFERENCES.keepCheckpoints, true);
    assert.deepEqual(parsePreferences({ keepCheckpoints: false }), { keepCheckpoints: false });
    assert.deepEqual(parsePreferences({ keepCheckpoints: 'no' }), {});
  });
});
