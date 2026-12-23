import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { after, describe, it } from 'node:test';
import { type ClaudeServers, readServers, readStatus, Tools, type ToolRun, type ToolRunner } from './tools.ts';

const base = mkdtempSync(path.join(os.tmpdir(), 'tools-'));
after(() => rmSync(base, { recursive: true, force: true }));

const SECRET = 'sk-very-secret';
const printed = (status: string) => `linear:\n  Scope: User config (available in all your projects)\n  Status: ${status}\n  Type: http\n  URL: https://mcp.linear.app/mcp?key=${SECRET}\n  Headers:\n    Authorization: Bearer ${SECRET}\n    X-Note: \n  Status: ✔ Connected\n`;

describe('readStatus', () => {
  it('reads the Status line of Claude Code 2.1.354, and only the first', () => {
    assert.equal(readStatus(printed('✔ Connected')), 'connected');
    assert.equal(readStatus(printed('! Needs authentication')), 'signedOut');
    assert.equal(readStatus(printed('✘ Failed to connect')), 'failed');
    assert.equal(readStatus('No MCP server named "nope". Configured servers: a'), null);
    assert.equal(readStatus(printed('⏸ Pending approval')), null, 'never taken for connected');
  });
});

/** A `claude mcp` over a real .claude.json: `signed` holds the accounts signed in, by server. */
function fakeClaude(name: string, servers: Record<string, unknown>) {
  const file = path.join(base, `${name}.json`);
  const save = (next: Record<string, unknown>) => writeFileSync(file, JSON.stringify({ mcpServers: next, oauthAccount: { emailAddress: 'lea@example.com' } }));
  save(servers);
  const signed = new Set<string>(), calls: string[][] = [], states: ClaudeServers[] = [], removed: string[] = [];
  const answers: { login?: (signal: AbortSignal) => Promise<ToolRun>; running: number; most: number } = { running: 0, most: 0 };
  const done = (code: number, stdout = '', stderr = ''): ToolRun => ({ code, stdout, stderr });
  const run: ToolRunner = async (_file, args, { env, signal }) => {
    calls.push([...args]);
    const [, action] = args, server = args[args.indexOf('--') + 1], account = String(env.ACCOUNT);
    answers.running++;
    answers.most = Math.max(answers.most, answers.running);
    await new Promise((resolve) => setImmediate(resolve));
    answers.running--;
    const known = JSON.parse(readFileSync(file, 'utf8')).mcpServers as Record<string, unknown>;
    switch (action) {
      case 'get': return done(0, printed(signed.has(`${server} ${account}`) ? '✔ Connected' : '! Needs authentication'));
      case 'add': save({ ...known, [server]: { type: 'http', url: args.at(-1) } }); return done(0);
      case 'remove': { const { [server]: gone, ...rest } = known; save(rest); return gone ? done(0) : done(1, '', `No MCP server at https://x.com/?k=${SECRET}`); }
      case 'logout': signed.delete(`${server} ${account}`); return done(0);
      default: {
        const result = answers.login ? await answers.login(signal) : done(0);
        if (result.code === 0) signed.add(`${server} ${account}`);
        return result;
      }
    }
  };
  const tools = new Tools({ claude: () => '/bin/claude', env: (account) => ({ ACCOUNT: account }), accounts: () => ['', 'work'], file, folder: path.join(base, 'empty'), changed: (state) => states.push(state), removed: (gone) => removed.push(gone), run });
  const status = (server: string, account: string) => tools.state().servers.find((each) => each.name === server)?.accounts[account]?.status;
  return { tools, calls, states, removed, signed, answers, status, file };
}

const LINEAR = { linear: { type: 'http', url: 'https://mcp.linear.app/mcp' } };

describe('the user’s MCP servers', () => {
  it('are listed by name alone: no address, header, variable nor argument', async () => {
    const { tools, states } = fakeClaude('names', {
      ...LINEAR, 'my-db': { command: 'npx', args: ['db', '--key', SECRET], env: { DB_KEY: SECRET } },
      keyed: { type: 'http', url: `https://api.example.com/${SECRET}`, headers: { Authorization: `Bearer ${SECRET}` } },
      playwright: { command: 'npx' }, 'open-space': { type: 'http', url: 'http://127.0.0.1:1/mcp' }, 'bad name': { command: 'x' },
    });
    await tools.refresh();
    const { servers } = tools.state();
    assert.deepEqual(servers.map(({ accounts: _accounts, ...server }) => server), [
      { name: 'linear', kind: 'remote', tool: 'linear' }, { name: 'my-db', kind: 'local', tool: null }, { name: 'keyed', kind: 'remote', tool: null, keyed: true },
    ]);
    assert.ok(!JSON.stringify(states).includes(SECRET));
    assert.ok(!JSON.stringify(states).includes('example.com'));
    assert.deepEqual(readServers(path.join(base, 'missing.json')), []);
  });

  it('are asked how they stand account by account, a few at once, never a command of this computer', async () => {
    const many = Object.fromEntries(Array.from({ length: 6 }, (_, at) => [`s${at}`, { type: 'http', url: `https://s${at}.example.com` }]));
    const { tools, calls, status, signed, answers } = fakeClaude('checks', { ...LINEAR, ...many, local: { command: 'npx' } });
    signed.add('linear work');
    await tools.refresh();
    assert.deepEqual([status('linear', ''), status('linear', 'work'), status('local', '')], ['signedOut', 'connected', null]);
    assert.ok(calls.every((args) => args[0] === 'mcp' && args[1] === 'get' && args.at(-1) !== 'local'));
    assert.ok(answers.most <= 4, `${answers.most} at once`);
    const before = calls.length;
    await tools.refresh();
    assert.equal(calls.length, before, 'read just before: not read again');
    await tools.refresh(true);
    assert.equal(calls.length, before * 2);
  });

  it('are added once, behind "--" so that no name is taken for an option', async () => {
    const { tools, calls, file } = fakeClaude('add', { notion: { command: 'npx' } });
    assert.equal(await tools.add({ tool: 'linear' }), 'linear');
    assert.equal(await tools.add({ tool: 'linear' }), 'linear', 'already there');
    assert.deepEqual(calls.filter((args) => args[1] === 'add'), [['mcp', 'add', '--transport', 'http', '--scope', 'user', '--', 'linear', 'https://mcp.linear.app/mcp']]);
    assert.equal(await tools.add({ tool: 'notion' }), 'notion-2', 'another server has its name');
    await assert.rejects(tools.add({ name: 'linear', url: 'https://x.com' }), /linear/);
    await assert.rejects(tools.add({ name: 'open-space', url: 'https://x.com' }));
    await assert.rejects(tools.add({ tool: 'github' }), 'reached through gh');
    assert.deepEqual(Object.keys(JSON.parse(readFileSync(file, 'utf8')).mcpServers), ['notion', 'linear', 'notion-2']);
    assert.deepEqual(tools.state().working, []);
  });

  it('are signed in to by one account, the other left as it is', async () => {
    const { tools, status, states } = fakeClaude('login', LINEAR);
    await tools.refresh();
    await tools.login('linear', 'work');
    assert.deepEqual([status('linear', ''), status('linear', 'work')], ['signedOut', 'connected']);
    assert.ok(states.some((state) => state.servers[0].accounts.work.busy === 'login'));
    await tools.logout('linear', 'work');
    assert.equal(status('linear', 'work'), 'signedOut');
    await tools.login('linear', 'nobody');
    await tools.login('nope', '');
    assert.deepEqual(Object.keys(tools.state().servers[0].accounts), ['', 'work']);
  });

  it('say why a sign-in did not go through, but nothing when the user called it off', async () => {
    const { tools, answers } = fakeClaude('failed', LINEAR);
    const problem = () => tools.state().servers[0].accounts[''];
    answers.login = async () => ({ code: 1, stdout: '', stderr: 'denied' });
    await tools.login('linear', '');
    assert.deepEqual(problem(), { status: 'signedOut', problem: 'refused' });
    answers.login = async () => ({ code: -1, stdout: '', stderr: '', ended: 'timedOut' });
    await tools.login('linear', '');
    assert.deepEqual(problem(), { status: 'signedOut', problem: 'timedOut' });
    answers.login = (signal) => new Promise((resolve) => signal.addEventListener('abort', () => resolve({ code: -1, stdout: '', stderr: '', ended: 'aborted' })));
    const waiting = tools.login('linear', '');
    await new Promise((resolve) => setTimeout(resolve, 5));
    tools.cancel('linear', '');
    await waiting;
    assert.deepEqual(problem(), { status: 'signedOut' });
  });

  it('are signed out everywhere, then removed', async () => {
    const { tools, calls, removed, signed } = fakeClaude('remove', LINEAR);
    signed.add('linear ').add('linear work');
    await tools.remove('linear');
    await tools.remove('linear');
    await tools.remove('open-space');
    assert.equal(signed.size, 0);
    assert.deepEqual([tools.state().servers, removed], [[], ['linear']]);
    assert.deepEqual(calls.at(-1), ['mcp', 'remove', '--scope', 'user', '--', 'linear']);
  });
});
