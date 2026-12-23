import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { LANGUAGES } from './i18n.ts';
import { agentRunner, chooseConnection, connectedSummary, connectionFor, deniedServers, forgetHidden, forgetUses, hiddenOn, hideServer, isServerName, leaveConnection, namedTools, NO_CONNECTION, serversOf, serverUrl, toolsNotSessions, summaryOf, TOOL_CATEGORIES, toolOfUrl, TOOLS, type ToolOnAccount, type ToolServer } from './tools.ts';
import { isOwnServer } from './triggers.ts';

describe('the tools "@" names', () => {
  const server = (name: string, tool: string | null): ToolServer => ({ name, tool, kind: 'remote', accounts: {} });

  it('gives each a name of its own, a server that is a copy or the user’s under its server name', () => {
    const named = namedTools([server('linear', 'linear'), server('linear-2', 'linear'), server('jira', 'atlassian'), server('mine', null)], true);
    assert.deepEqual(named.map((tool) => [tool.name, tool.tool, tool.server]), [['GitHub', 'github', null], ['Linear', 'linear', 'linear'], ['linear-2', 'linear', 'linear-2'], ['Jira', 'atlassian', 'jira'], ['Confluence', 'atlassian', 'jira'], ['mine', null, 'mine']]);
  });

  it('leaves its name to a session called that way', () => {
    const tools = namedTools([server('linear', 'linear'), server('sentry', 'sentry')], false);
    assert.deepEqual(toolsNotSessions(tools, [{ name: 'Iris', title: 'LINEAR' }]).map((tool) => tool.name), ['Sentry']);
  });
});

describe('the catalogue of tools', () => {
  it('names each once, under a name Claude Code takes, at an https address without a key', () => {
    assert.equal(new Set(TOOLS.map((tool) => tool.id)).size, TOOLS.length);
    for (const tool of TOOLS) {
      assert.ok(isServerName(tool.id) && !isOwnServer(tool.id), tool.id);
      assert.ok(TOOL_CATEGORIES.includes(tool.category), tool.id);
      if (tool.url) { assert.ok(serverUrl(tool.url) && tool.url.startsWith('https://') && !tool.url.includes('?'), tool.id); assert.equal(toolOfUrl(tool.url), tool.id); }
    }
    assert.deepEqual(TOOLS.filter((tool) => !tool.url).map((tool) => tool.id), ['github']);
  });

  it('says everything in both languages, with something to ask', () => {
    for (const tool of TOOLS) for (const language of LANGUAGES) {
      for (const words of [tool.name, tool.line, tool.about]) assert.ok(words[language].trim(), tool.id);
      assert.ok(tool.asks[language].length >= 2 && tool.asks[language].length === tool.asks.fr.length, tool.id);
    }
  });

  it('knows a tool by its host, a project or an older version in the path', () => {
    assert.equal(toolOfUrl('https://mcp.sentry.dev/mcp/acme/web'), 'sentry');
    assert.equal(toolOfUrl('https://mcp.atlassian.com/v1/mcp'), 'atlassian');
    assert.equal(toolOfUrl('https://evil.example/mcp.sentry.dev'), null);
    assert.equal(toolOfUrl('not an address'), null);
  });
});

describe('a server the user adds', () => {
  it('has a plain name', () => {
    for (const name of ['linear', 'My_server-2', 'a'.repeat(64)]) assert.ok(isServerName(name), name);
    for (const name of ['', 'a b', 'a.b', '../x', 'a'.repeat(65), 'é', 3, null]) assert.ok(!isServerName(name), String(name));
  });

  it('has an http(s) address, without a user, a password nor a fragment', () => {
    assert.equal(serverUrl(' https://mcp.example.com/mcp '), 'https://mcp.example.com/mcp');
    assert.equal(serverUrl('http://127.0.0.1:3000/mcp'), 'http://127.0.0.1:3000/mcp');
    for (const url of ['', '--scope', 'ftp://x.com', 'file:///etc/passwd', 'javascript:alert(1)', 'https://me:key@x.com/mcp', 'https://me@x.com', 'https://x.com/#a', 'https://x.com/a b', `https://x.com/${'a'.repeat(500)}`, 4]) assert.equal(serverUrl(url), null, String(url));
  });
});

describe('the servers an account does not see', () => {
  it('hides and shows one server for one account', () => {
    const one = hideServer(undefined, 'work', 'linear', true);
    assert.deepEqual(one, { work: ['linear'] });
    const two = hideServer(hideServer(one, '', 'linear', true), 'work', 'linear', true);
    assert.deepEqual(two, { '': ['linear'], work: ['linear'] }, 'the main account has an empty id; never twice');
    assert.deepEqual(hideServer(two, 'work', 'linear', false), { '': ['linear'] });
    assert.deepEqual(hiddenOn(two, 'constructor'), [], 'an account named as a property of every object');
  });

  it('forgets a server that is gone, or an account', () => {
    const hidden = { work: ['linear', 'notion'], home: ['linear'] };
    assert.deepEqual(forgetHidden(hidden, { server: 'linear' }), { work: ['notion'] });
    assert.deepEqual(forgetHidden(hidden, { account: 'work' }), { home: ['linear'] });
  });
});

describe('a tool at a glance', () => {
  const server = (accounts: Record<string, ToolOnAccount>, extra: Partial<ToolServer> = {}): ToolServer => ({ name: 'linear', kind: 'remote', tool: 'linear', accounts, ...extra });
  const on = { status: 'connected' } as const, out = { status: 'signedOut' } as const, failed = { status: 'failed' } as const;

  it('is on when every account has it, else says how many', () => {
    assert.deepEqual(summaryOf(server({ '': on }), [''], undefined), { is: 'on' });
    assert.deepEqual(summaryOf(server({ '': on, work: out }), ['', 'work'], undefined), { is: 'some', on: 1, of: 2, waiting: true });
    assert.deepEqual(summaryOf(server({ '': on, work: out }), ['', 'work'], { work: ['linear'] }), { is: 'some', on: 1, of: 2, waiting: false }, 'the other is off on purpose');
  });

  it('asks to sign in, or says it does not answer', () => {
    assert.deepEqual(summaryOf(server({ '': out }), [''], undefined), { is: 'signedOut' });
    assert.deepEqual(summaryOf(server({ '': failed }), [''], undefined), { is: 'failed' });
    assert.deepEqual(summaryOf(server({ '': failed, work: out }), ['', 'work'], undefined), { is: 'signedOut' });
    assert.deepEqual(summaryOf(server({ '': out }), [''], { '': ['linear'] }), { is: 'off' });
  });

  it('waits for what is read, and never judges a command of this computer', () => {
    assert.deepEqual(summaryOf(server({}), [''], undefined), { is: 'checking' }, 'an account just added');
    assert.deepEqual(summaryOf(server({ '': { status: 'signedOut', busy: 'login' } }), [''], undefined), { is: 'busy' });
    assert.deepEqual(summaryOf(server({ '': { status: null } }, { kind: 'local', tool: null }), [''], undefined), { is: 'local' });
  });
});

describe('the connections of a tool', () => {
  const connection = (id: string, status: 'connected' | 'signedOut' = 'connected') => ({ id, label: '', status });
  const jira = { name: 'atlassian', tool: 'atlassian', connections: [connection('acme'), connection('nova')] };
  const codex = agentRunner('codex');

  it('gives each account or agent the one chosen, else the first, else none', () => {
    const uses = chooseConnection(chooseConnection(undefined, 'work', 'atlassian', 'nova'), codex, 'atlassian', NO_CONNECTION);
    assert.deepEqual(['', 'work', codex].map((runner) => connectionFor(jira, uses, runner)?.id), ['acme', 'nova', undefined]);
    assert.equal(connectionFor({ ...jira, connections: [connection('acme')] }, uses, 'work')?.id, 'acme', 'the one chosen is gone');
    assert.equal(connectionFor(jira, uses, 'constructor')?.id, 'acme', 'named as a property of every object');
    assert.deepEqual(chooseConnection(uses, codex, 'atlassian', null), { work: { atlassian: 'nova' } });
    assert.deepEqual(forgetUses(uses, { name: 'atlassian' }), {});
    assert.deepEqual(forgetUses(uses, { runner: codex }), { work: { atlassian: 'nova' } });
  });

  it('leaves without the tool those whose connection is gone, never on another company’s', () => {
    const uses = { work: { atlassian: 'nova' }, [codex]: { atlassian: 'acme' } };
    assert.deepEqual(leaveConnection(uses, ['', 'work', codex], { connection: 'nova', name: 'atlassian', first: false }), { work: { atlassian: 'off' }, [codex]: { atlassian: 'acme' } });
    assert.deepEqual(leaveConnection(uses, ['', 'work', codex], { connection: 'acme', name: 'atlassian', first: true }), { '': { atlassian: 'off' }, work: { atlassian: 'nova' }, [codex]: { atlassian: 'off' } });
  });

  it('takes the place of Claude Code’s own server, turned off or not', () => {
    const servers: ToolServer[] = [{ name: 'my-jira', kind: 'remote', tool: 'atlassian', accounts: {} }, { name: 'figma', kind: 'remote', tool: 'figma', accounts: {} }];
    const state = { servers, connected: [jira] };
    const names = (runner: string, claude: boolean, uses = {}) => serversOf(state, runner, claude, { uses }).map((each) => each.name);
    assert.deepEqual(names('', true), ['atlassian', 'figma']);
    assert.deepEqual(names(codex, false), ['atlassian'], 'Claude Code’s own stay Claude’s');
    assert.deepEqual(names('', true, { '': { atlassian: NO_CONNECTION } }), ['figma']);
    assert.deepEqual(deniedServers(state, '', { '': ['figma'] }), ['figma', 'my-jira']);
  });

  it('sums them up', () => {
    assert.deepEqual(connectedSummary(jira), { is: 'connections', count: 2 });
    assert.deepEqual(connectedSummary({ ...jira, connections: [connection('acme')] }), { is: 'on' });
    assert.deepEqual(connectedSummary({ ...jira, connections: [connection('acme'), connection('nova', 'signedOut')] }), { is: 'signedOut' });
    assert.deepEqual(connectedSummary({ ...jira, connections: [{ ...connection('acme'), waiting: { link: null } }] }), { is: 'busy' });
  });
});
