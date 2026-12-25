import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import type { AccountInfo } from '../../shared/protocol.ts';
import { TOOLS, type ToolServer } from '../../shared/tools.ts';
import { accountsWith, githubState, isGithub, matchesTool, opensFor, shownTools } from './tools.ts';

const server = (name: string, tool: string | null, status: 'connected' | 'signedOut' = 'connected'): ToolServer => ({ name, kind: 'remote', tool, accounts: { '': { status }, work: { status: 'signedOut' } } });
const gh = (extra: object) => [{ forge: 'github' as const, cli: 'gh', accounts: [], ...extra }];

describe('GitHub among the tools', () => {
  it('says what is left to do, one step after the other', () => {
    const on = { forges: { github: true } };
    const problem = (forges: Parameters<typeof githubState>[0], preferences: object = on) => githubState(forges, preferences).problem;
    assert.equal(problem(gh({ version: '2' }), {}), 'off');
    assert.equal(problem(null), 'checking');
    assert.equal(problem(gh({})), 'missing');
    assert.equal(problem(gh({ version: '2' })), 'signedOut');
    assert.equal(problem(gh({ version: '2', accounts: [{ host: 'git.example.com', user: 'lea' }] })), 'signedOut');
    assert.deepEqual(githubState(gh({ version: '2', accounts: [{ host: 'github.com', user: 'lea' }] }), on), { problem: null, account: 'lea' });
  });
});

describe('the tools shown', () => {
  const off = { problem: 'off', account: null } as const;

  it('puts each tool once, installed or offered, then the servers of the user’s own', () => {
    const state = { working: [], connected: [], servers: [server('mine', null), server('my-linear', 'linear'), server('linear-2', 'linear')] };
    const { installed, offered } = shownTools(state, off);
    assert.deepEqual(installed.map((each) => each.key), ['linear', 'server:mine', 'server:linear-2']);
    assert.equal(installed[0].server?.name, 'my-linear', 'under the name the user gave it');
    assert.equal(offered.length, TOOLS.length - 1);
  });

  it('shows a tool Open Space is signed in to instead of Claude Code’s own, and every connection of the user’s', () => {
    const connections = [{ id: 'a'.repeat(16), label: 'Acme', status: 'connected' as const }];
    const state = { working: [], servers: [server('my-linear', 'linear'), server('mine', null)], connected: [{ name: 'linear', tool: 'linear', connections }, { name: 'mine', tool: null, connections }] };
    const { installed } = shownTools(state, off);
    assert.deepEqual(installed.map((each) => [each.key, each.server, each.connected?.name]), [['linear', null, 'linear'], ['server:mine', null, 'mine']]);
    assert.ok(opensFor(state.connected[0], undefined, 'agent:codex'));
    assert.ok(!opensFor(state.connected[0], { 'agent:codex': { linear: 'off' } }, 'agent:codex'));
  });

  it('shows GitHub installed as soon as it is turned on, whatever is left to do', () => {
    assert.ok(shownTools(null, off).offered.some((tool) => tool.id === 'github'));
    assert.deepEqual(shownTools(null, { problem: 'missing', account: null }).installed.map((each) => each.key), ['github']);
  });

  it('finds a tool without its accents nor its capitals', () => {
    assert.ok(matchesTool('DEPLOI', ['Vercel', 'Déploiements et logs']));
    assert.ok(matchesTool('', ['anything']));
    assert.ok(!matchesTool('trello', ['Linear']));
  });

  it('knows which accounts a session with it can start on', () => {
    const accounts = [{ id: '' }, { id: 'work' }] as AccountInfo[];
    assert.deepEqual(accountsWith(server('linear', 'linear'), accounts, undefined).map(({ id }) => id), ['']);
    assert.deepEqual(accountsWith(server('linear', 'linear'), accounts, { '': ['linear'] }), []);
  });
});

describe('what is reached through gh', () => {
  it('is GitHub alone, never a tool not installed yet', () => {
    assert.deepEqual(TOOLS.filter(isGithub).map((tool) => tool.id), ['github']);
    assert.equal(isGithub(null), false, 'a server of the user’s own');
  });
});
