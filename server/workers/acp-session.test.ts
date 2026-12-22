import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { agent as agentApp, type AnyMessage, PROTOCOL_VERSION, RequestError } from '@agentclientprotocol/sdk';
import type { Json } from '../json.ts';
import type { ExitInfo, ProcessHandle } from '../claude-process.ts';
import { replay } from './acp-replay.ts';
import type { WorkerModel } from '../../shared/protocol.ts';
import { BUILT_IN_CLIS } from '../../shared/providers.ts';
import { type AcpLaunch, acpMcpServers, createAcpProcessFactory, isQuotaError, touchesKeyFile } from './acp-session.ts';
import { type AcpTransport, pickMode } from './acp.ts';
import { turnTokens } from './acp-lines.ts';
import { AGENTS } from './agents.ts';

const CLIENT = { name: 'Open Space', version: 'test' };
const LAUNCHES = { codex: { file: 'unused', args: [], env: {} }, gemini: { file: 'unused', args: [], env: {} }, kimi: { file: 'unused', args: [], env: {} }, opencode: { file: 'unused', args: [], env: {} } };

const baseLaunch = (extra: Partial<AcpLaunch> = {}): AcpLaunch => ({
  cwd: '/work/lab1', sessionId: 'claude-conversation', resume: false, model: '', permissionMode: 'acceptEdits', name: 'Ada',
  provider: 'codex', systemPrompt: 'You are Ada.', onConversation: () => {}, ...extra,
});

function start(fixture: string, extra: Partial<AcpLaunch> = {}, transport?: AcpTransport, keyFiles?: string[]) {
  const played = replay(fixture);
  const lines: Json[] = [];
  const exits: ExitInfo[] = [];
  const conversations: string[] = [];
  const models: [string, WorkerModel[]][] = [];
  let wake: (() => void) | null = null;
  const factory = createAcpProcessFactory({ launches: LAUNCHES, client: CLIENT, ...(keyFiles ? { keyFiles } : {}), transport: () => transport ?? played.transport, onModels: (provider, offered) => models.push([provider, offered]) });
  const handle: ProcessHandle = factory(baseLaunch({ onConversation: (id) => conversations.push(id), ...extra }), {
    onMessage: (message) => { lines.push(message); wake?.(); },
    onExit: (info) => { exits.push(info); wake?.(); },
  });
  const until = async (test: () => boolean) => {
    const deadline = Date.now() + 20_000;
    while (!test() && Date.now() < deadline) await new Promise<void>((resolve) => { wake = resolve; setTimeout(resolve, 5); });
    assert.ok(test(), 'what the test waits for never came');
  };
  const results = () => lines.filter((line) => line.type === 'result');
  return { handle, lines, exits, conversations, models, until, results, ...played };
}

const methods = (sent: Record<string, unknown>[]) => sent.flatMap((message) => (typeof message.method === 'string' ? [message.method] : []));
const blocks = (lines: Json[], type: string) => lines.filter((line) => line.type === type).flatMap((line) => (line.message as { content: Json[] }).content);

describe('a session on an ACP agent (AcpProcess)', () => {
  it('shows no picture of a turn sealed because the agent reached a key file', async () => {
    const run = start('acp-codex-session-image.jsonl', { cwd: '/work/lab1', hidden: ['/Users/u/.codex/skills/.system/imagegen/SKILL.md'] });
    run.handle.send('Generate an image of a small red circle on a white background with your image generation tool. Do not write any file.');
    await run.until(() => run.results().length === 1);
    await new Promise((resolve) => setTimeout(resolve, 100));
    assert.equal(blocks(run.lines, 'assistant').filter((block) => block.name === 'SendUserFile').length, 0);
    assert.equal(run.lines.some((line) => line.type === 'user' && !!line.tool_use_result), false);
  });

  it('sends the picture its agent generated with its own tool to the thread, as a SendUserFile would (recorded 2026-12-21)', async () => {
    const run = start('acp-codex-session-image.jsonl', { cwd: '/work/lab1' });
    run.handle.send('Generate an image of a small red circle on a white background with your image generation tool. Do not write any file.');
    await run.until(() => run.lines.some((line) => line.type === 'user' && !!line.tool_use_result));
    const call = blocks(run.lines, 'assistant').find((block) => block.name === 'SendUserFile');
    assert.ok(call, 'a SendUserFile call');
    const answer = run.lines.find((line) => line.type === 'user' && !!line.tool_use_result) as { tool_use_result: { caption: string; attachments: { path: string; size: number; isImage: boolean }[]; generated: Json } };
    assert.equal(answer.tool_use_result.caption, 'Générée par Codex');
    assert.equal(answer.tool_use_result.attachments.length, 1);
    assert.equal(answer.tool_use_result.attachments[0].isImage, true);
    assert.match(answer.tool_use_result.attachments[0].path, /open-space-pictures-[^/\\]+[/\\][0-9a-f]{64}\.png$/);
    assert.deepEqual(answer.tool_use_result.generated, { by: 'codex', prompt: '', width: 1, height: 1 });
  });

  it('first message yields init then a turn', async () => {
    const run = start('acp-codex-session.jsonl');
    assert.equal(run.handle.send('Reply with exactly the word pong and nothing else.'), true);
    await run.until(() => run.results().length === 1);
    const init = run.lines.find((line) => line.type === 'system' && line.subtype === 'init');
    assert.equal(init?.session_id, 'claude-conversation');
    assert.ok(run.lines.indexOf(init as Json) < run.lines.findIndex((line) => line.type === 'assistant'));
    assert.ok(run.lines.some((line) => line.type === 'stream_event' && (line.event as Json).type === 'content_block_delta'));
    assert.deepEqual(blocks(run.lines, 'assistant').filter((block) => block.type === 'text').map((block) => block.text), ['pong']);
    assert.equal(run.results()[0].subtype, 'success');
    assert.equal(run.results()[0].is_error, false);
    assert.deepEqual(run.conversations, ['01a27f99-418d-71d1-be8c-561b59c90b4e']);
    assert.deepEqual(methods(run.sent).slice(0, 4), ['initialize', 'session/new', 'session/set_config_option', 'session/prompt']);
    const mode = run.sent.find((message) => message.method === 'session/set_config_option')?.params as Json;
    assert.equal(mode.value, AGENTS.codex.sessionModes.acceptEdits[0]);
    const created = run.sent.find((message) => message.method === 'session/new')?.params as Json;
    assert.deepEqual(created.mcpServers, []);
  });

  it('tells the agent\'s meter, its commands and its models, and its current model at init', async () => {
    const run = start('acp-codex-session.jsonl');
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    const meters = run.lines.filter((line) => line.type === 'agent_usage');
    assert.deepEqual(meters[0], { type: 'agent_usage', used: 19489, size: 258400 });
    const commands = run.lines.find((line) => line.type === 'system' && line.subtype === 'commands_changed')?.commands as { name: string }[];
    assert.ok(commands.length > 0 && commands.every((command) => command.name && !command.name.startsWith('/')));
    assert.equal(run.models[0][0], 'codex');
    assert.ok(run.models[0][1].some((model) => model.id === 'gpt-6.3-astra' && model.name === '6.3 Astra'));
    assert.equal(run.lines.find((line) => line.type === 'system' && line.subtype === 'init')?.model, 'gpt-6-astra');
  });

  it('serves set_model and set_permission_mode, and refuses what only Claude Code does', async () => {
    const run = start('acp-codex-session.jsonl');
    assert.deepEqual(await run.handle.control({ subtype: 'set_model', model: 'gpt-6.2-astra' }), { model: 'gpt-6.2-astra' }, 'before it opens: taken at its start');
    assert.deepEqual(await run.handle.control({ subtype: 'set_permission_mode', mode: 'manual' }), {});
    await assert.rejects(run.handle.control({ subtype: 'apply_flag_settings', settings: { effortLevel: 'high' } }));
  });

  it('a mode it takes only at start, asked during a turn, is refused but already read by its own plan gate', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'build', options: [{ value: 'build', name: 'b' }, { value: 'plan', name: 'p' }] };
    let go: () => void = () => {};
    const switched = new Promise<void>((resolve) => { go = resolve; });
    let prompted = false;
    let cancelled = false;
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onNotification('session/cancel', () => { cancelled = true; })
      .onRequest('session/prompt', async ({ client }) => {
        prompted = true;
        await switched;
        const toolCall = { toolCallId: 'c1', kind: 'execute' as const, title: 'npm test', status: 'pending' as const, rawInput: { command: 'npm test' } };
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', ...toolCall } });
        await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'yes', name: 'Yes', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', { provider: 'opencode', permissionMode: 'manual', allowedTools: ['Bash(npm test)'] }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Test it.');
    await run.until(() => prompted);
    await assert.rejects(run.handle.control({ subtype: 'set_permission_mode', mode: 'plan' }), 'its variables differ: the session relaunches it');
    await run.until(() => cancelled);
    go();
    await run.until(() => run.lines.some((line) => line.type === 'control_request') || run.results().length === 1);
    await run.until(() => run.results().length === 1);
    assert.equal(run.lines.some((line) => line.type === 'control_request'), false, 'plan refuses a command without asking');
  });

  it('carries the usage windows an agent says (quota/status_update, and quota/status after each turn) to onLimits', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const pools = (percent: number) => [{ poolId: 'codex', meters: [{ meterId: 'primary', usedPercent: percent, window: 'PT5H', resetsAt: '2026-12-18T15:00:00.000Z' }] }];
    let asked = 0;
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'build', options: [{ value: 'build', name: 'b' }, { value: 'plan', name: 'p' }] };
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: { quota: {} } as Json, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('quota/status', (params: unknown) => params, () => { asked++; return { pools: pools(10 + asked) }; })
      .onRequest('session/prompt', async ({ client }) => {
        await client.notify('quota/status_update', { pools: pools(40) });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const told: number[] = [];
    const factory = createAcpProcessFactory({ launches: LAUNCHES, client: CLIENT, transport: () => ({ stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} }), onLimits: (provider, limits) => { assert.equal(provider, 'opencode'); told.push(limits[0]!.percent); } });
    const lines: Json[] = [];
    const handle = factory(baseLaunch({ provider: 'opencode', permissionMode: 'manual' }), { onMessage: (message) => lines.push(message), onExit: () => {} });
    handle.send('hi');
    for (let tries = 0; (lines.filter((line) => line.type === 'result').length < 1 || told.length < 3) && tries < 200; tries++) await new Promise((resolve) => setTimeout(resolve, 5));
    assert.deepEqual(told, [11, 40, 12]);
  });

  it('passes the open-space MCP server over HTTP', async () => {
    const run = start('acp-codex-session.jsonl', { openSpaceMcpUrl: 'http://127.0.0.1:4848/mcp/id/key' });
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    const created = run.sent.find((message) => message.method === 'session/new')?.params as Json;
    assert.deepEqual(created.mcpServers, [{ type: 'http', name: 'open-space', url: 'http://127.0.0.1:4848/mcp/id/key', headers: [] }]);
  });

  it('passes the session\'s browsers as stdio servers, with what their filter needs of the environment', async () => {
    const mcpConfig = JSON.stringify({ mcpServers: { playwright: { type: 'stdio', command: 'node', args: ['/office/filter.mjs', 'npx', '@playwright/mcp@latest'], env: { DEBUG: '1' } }, 'playwright-shared': { command: 'npx', args: ['@playwright/mcp@latest'] } } });
    const run = start('acp-codex-session.jsonl', { mcpConfig, env: { PATH: '/usr/bin:/bin', OPEN_SPACE_SECRETS: 'http://127.0.0.1:1/secrets/k', SECRET_TOKEN: 'never' } });
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    const created = run.sent.find((message) => message.method === 'session/new')?.params as Json;
    const env = [{ name: 'PATH', value: '/usr/bin:/bin' }, { name: 'OPEN_SPACE_SECRETS', value: 'http://127.0.0.1:1/secrets/k' }];
    assert.deepEqual(created.mcpServers, [
      { name: 'playwright', command: 'node', args: ['/office/filter.mjs', 'npx', '@playwright/mcp@latest'], env: [{ name: 'DEBUG', value: '1' }, ...env] },
      { name: 'playwright-shared', command: 'npx', args: ['@playwright/mcp@latest'], env },
    ]);
    assert.deepEqual(acpMcpServers(JSON.stringify({ mcpServers: { web: { type: 'http', url: 'https://example.org/mcp' } } }), {}), [{ type: 'http', name: 'web', url: 'https://example.org/mcp', headers: [] }]);
    assert.deepEqual(acpMcpServers('{nope', {}), []);
  });

  it('an edit of two files shows the diff of each, as Claude\'s Edit and Write give them', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        const content = [{ type: 'diff' as const, path: '/work/lab1/new.txt', oldText: null, newText: 'hi\n' }, { type: 'diff' as const, path: '/work/lab1/old.txt', oldText: 'a\nb\n', newText: 'a\nc\n' }];
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: 'e1', title: 'Editing files', kind: 'edit', status: 'in_progress' } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: 'e1', status: 'completed', content } });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', {}, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Edit two files.');
    await run.until(() => run.results().length === 1);
    const results = run.lines.filter((line) => line.type === 'user').map((line) => [((line.message as { content: Json[] }).content[0]).tool_use_id, line.tool_use_result]);
    assert.deepEqual(results, [
      ['e1', { type: 'create', filePath: '/work/lab1/new.txt', content: 'hi\n', structuredPatch: [] }],
      ['e1:1', { filePath: '/work/lab1/old.txt', structuredPatch: [{ oldStart: 1, newStart: 1, lines: [' a', '-b', '+c'] }] }],
    ]);
    assert.deepEqual(blocks(run.lines, 'assistant').filter((block) => block.type === 'tool_use').map((block) => [block.id, block.name]), [['e1', 'Edit'], ['e1:1', 'Edit']]);
  });

  it('asks for an edit of two files with the change of each, the first one as Claude\'s', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        const content = [{ type: 'diff' as const, path: '/work/lab1/old.txt', oldText: 'a\n', newText: 'b\n' }, { type: 'diff' as const, path: '/work/lab1/new.txt', oldText: null, newText: 'hi\n' }, { type: 'diff' as const, path: '/work/lab1/other.txt', oldText: 'c\n', newText: 'd\n' }];
        const toolCall = { toolCallId: 'e1', title: 'Editing files', kind: 'edit' as const, status: 'pending' as const, content };
        await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'no', name: 'No', kind: 'reject_once' }] });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', { permissionMode: 'manual' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Edit the files.');
    await run.until(() => run.lines.some((line) => line.type === 'control_request'));
    const request = run.lines.find((line) => line.type === 'control_request') as Json;
    assert.deepEqual((request.request as Json).input, {
      file_path: '/work/lab1/old.txt', old_string: 'a\n', new_string: 'b\n',
      others: [{ file_path: '/work/lab1/new.txt', content: 'hi\n' }, { file_path: '/work/lab1/other.txt', old_string: 'c\n', new_string: 'd\n' }],
    });
    run.handle.answerPermission(String(request.request_id), { allow: false });
    await run.until(() => run.results().length === 1);
  });

  it('a command\'s output reaches its tool_result, however the agent sends it', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
    const updates = [
      // codex-acp: its terminal's output in _meta, in pieces (fixtures/acp-codex-key-files.jsonl)
      { sessionUpdate: 'tool_call', toolCallId: 'x1', kind: 'execute', title: 'ls', status: 'in_progress', content: [{ type: 'terminal', terminalId: 'x1' }], rawInput: { command: "/bin/zsh -lc 'ls'" }, _meta: { terminal_info: { cwd: '/work/lab1', terminal_id: 'x1' } } },
      { sessionUpdate: 'tool_call_update', toolCallId: 'x1', _meta: { terminal_output_delta: { data: 'README.md\n', terminal_id: 'x1' } } },
      { sessionUpdate: 'tool_call_update', toolCallId: 'x1', status: 'completed', rawOutput: { exit_code: 0 }, _meta: { terminal_output_delta: { data: 'notes.txt\n', terminal_id: 'x1' }, terminal_exit: { exit_code: 0, signal: null, terminal_id: 'x1' } } },
      // agy: a content block (fixtures/acp-agy-session.jsonl)
      { sessionUpdate: 'tool_call', toolCallId: 'x2', kind: 'execute', title: 'echo ok', status: 'in_progress', rawInput: { CommandLine: 'echo ok' } },
      { sessionUpdate: 'tool_call_update', toolCallId: 'x2', status: 'completed', rawOutput: { output: 'ok\n', exit_code: 0 }, content: [{ type: 'content', content: { type: 'text', text: 'ok\n' } }] },
      // an agent that only gives its raw output
      { sessionUpdate: 'tool_call', toolCallId: 'x3', kind: 'execute', title: 'pwd', status: 'in_progress', rawInput: { command: 'pwd' } },
      { sessionUpdate: 'tool_call_update', toolCallId: 'x3', status: 'completed', rawOutput: { stdout: '/work/lab1\n', stderr: '', exit_code: 0 } },
    ];
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        for (const update of updates) await client.notify('session/update', { sessionId: 's1', update } as never);
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', {}, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Run them.');
    await run.until(() => run.results().length === 1);
    const results = Object.fromEntries(blocks(run.lines, 'user').filter((block) => block.type === 'tool_result').map((block) => [block.tool_use_id, block.content]));
    assert.deepEqual(results, { x1: 'README.md\nnotes.txt', x2: 'ok', x3: '/work/lab1' });
  });

  it('tool call becomes tool_use and tool_result', async () => {
    const run = start('acp-codex-session.jsonl');
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Run the shell command: ls. Then answer in one short sentence with the file names.');
    await run.until(() => run.results().length === 2);
    const listed = blocks(run.lines, 'assistant').filter((block) => block.type === 'tool_use' && String(block.id).startsWith('exec-'));
    const results = blocks(run.lines, 'user').filter((block) => block.type === 'tool_result');
    assert.equal(listed.length, 1, 'codex-acp reports its ls as a read ("List files")');
    assert.equal(listed[0].name, 'Read');
    const result = results.find((block) => block.tool_use_id === listed[0].id);
    assert.equal(result?.is_error, false);
  });

  it('interrupt cancels the turn', async () => {
    const run = start('acp-codex-session.jsonl');
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Run the shell command: ls. Then answer in one short sentence with the file names.');
    await run.until(() => run.results().length === 2);
    run.handle.send('Count slowly from 1 to 200, one number per line, thinking about each one.');
    await run.until(() => methods(run.sent).filter((method) => method === 'session/prompt').length === 3);
    run.handle.interrupt();
    await run.until(() => run.results().length === 3);
    assert.ok(methods(run.sent).includes('session/cancel'));
    assert.notEqual(run.results()[2].subtype, 'success');
  });

  it('permission request waits for the user', async () => {
    const run = start('acp-codex-session-permission.jsonl', { permissionMode: 'manual' });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Now create a file named second.txt containing ok, with a shell command (echo ok > second.txt). Then say done.');
    await run.until(() => run.lines.some((line) => line.type === 'control_request'));
    const request = run.lines.find((line) => line.type === 'control_request') as Json;
    const asked = request.request as Json;
    assert.equal(asked.subtype, 'can_use_tool');
    assert.equal(asked.tool_name, 'Bash');
    assert.equal((asked.input as Json).command, 'echo ok > second.txt');
    assert.deepEqual(run.lines.filter((line) => line.subtype === 'agent_touched').map((line) => line.paths), [['/work/lab1']], 'where it ran, told once');
    run.handle.answerPermission(String(request.request_id), { allow: true, input: asked.input as Record<string, unknown>, updates: [{ type: 'addRules' }] });
    await run.until(() => run.results().length === 2);
    assert.deepEqual(run.answers.map((answer) => (answer.result as Json).outcome), [{ outcome: 'selected', optionId: 'allow_once' }]);
    const mode = run.sent.find((message) => message.method === 'session/set_config_option')?.params as Json;
    assert.equal(mode.value, AGENTS.codex.sessionModes.manual[0]);
  });

  it('tells the turn\'s input and output tokens when the agent says them (OpenCode, Codex), nothing when it does not', async () => {
    const open = start('acp-opencode-session.jsonl', { provider: 'opencode', permissionMode: 'manual', openSpaceMcpUrl: 'http://127.0.0.1:20000/mcp' });
    open.handle.send('Reply with exactly the word pong and nothing else.');
    await open.until(() => open.results().length === 1);
    assert.deepEqual(open.lines.filter((line) => line.type === 'agent_usage' && 'turn_input' in line), [{ type: 'agent_usage', turn_input: 6673, turn_output: 12 }]);
    const codex = start('acp-codex-session.jsonl');
    codex.handle.send('Reply with exactly the word pong and nothing else.');
    await codex.until(() => codex.results().length === 1);
    assert.deepEqual(codex.lines.filter((line) => line.type === 'agent_usage' && 'turn_input' in line), [{ type: 'agent_usage', turn_input: 12060, turn_output: 5 }]);
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1' }))
      .onRequest('session/prompt', () => ({ stopReason: 'end_turn' }))
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const silent = start('acp-codex-session.jsonl', { permissionMode: 'plan' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    silent.handle.send('Go.');
    await silent.until(() => silent.results().length === 1);
    assert.equal(silent.lines.some((line) => line.type === 'agent_usage' && 'turn_input' in line), false);
  });

  it('gives the tokens of a turn to price when the agent says no cost, cache included', async () => {
    const priced = (lines: Json[]) => lines.filter((line) => line.type === 'agent_usage' && 'tokens' in line);
    const codex = start('acp-codex-session.jsonl');
    codex.handle.send('Reply with exactly the word pong and nothing else.');
    await codex.until(() => codex.results().length === 1);
    assert.deepEqual(priced(codex.lines), [{ type: 'agent_usage', model: 'gpt-6-astra', tokens: { input: 12060, output: 5, cacheRead: 7424, cacheWrite5m: 0, cacheWrite1h: 0 } }]);
    const open = start('acp-opencode-session.jsonl', { provider: 'opencode', permissionMode: 'manual', openSpaceMcpUrl: 'http://127.0.0.1:20000/mcp' });
    open.handle.send('Reply with exactly the word pong and nothing else.');
    await open.until(() => open.results().length === 1);
    assert.deepEqual(priced(open.lines), [], 'OpenCode says its cost, even 0');
  });

  it('reads the tokens an agent leaves out of its count', () => {
    assert.deepEqual(turnTokens({ totalTokens: 24997, inputTokens: null, cachedReadTokens: 22269, outputTokens: 369, thoughtTokens: 163 }), { input: 2359, output: 369, cacheRead: 22269, cacheWrite5m: 0, cacheWrite1h: 0 });
    assert.equal(turnTokens({ totalTokens: 6704, inputTokens: 6673, outputTokens: 12, thoughtTokens: 19 }).output, 31, 'thinking counted apart');
    assert.equal(turnTokens({ totalTokens: 11192, inputTokens: 10704, outputTokens: 488, thoughtTokens: 403 }).output, 488, 'thinking already in the output');
  });

  it('OpenCode: a plain answer, a command and an edit that ask, an open-space tool that does not, with its usage', async () => {
    const run = start('acp-opencode-session.jsonl', { provider: 'opencode', permissionMode: 'manual', openSpaceMcpUrl: 'http://127.0.0.1:20000/mcp' });
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    assert.deepEqual(blocks(run.lines, 'assistant').filter((block) => block.type === 'text').map((block) => block.text), ['pong']);
    assert.deepEqual(run.lines.filter((line) => line.type === 'agent_usage')[0], { type: 'agent_usage', used: 6673, size: 200000 });
    assert.equal(run.models[0][0], 'opencode');
    assert.ok(run.models[0][1].some((model) => model.id === 'opencode/big-pickle'));
    assert.equal(run.lines.find((line) => line.type === 'system' && line.subtype === 'init')?.model, 'opencode/big-pickle');
    const commands = run.lines.find((line) => line.type === 'system' && line.subtype === 'commands_changed')?.commands as { name: string }[];
    assert.ok(commands.length > 0 && commands.some((each) => each.name === 'customize-opencode'));
    run.handle.send('Run the shell command: ls. Then answer in one short sentence with the file names.');
    await run.until(() => run.lines.some((line) => line.type === 'control_request'));
    const command = (run.lines.find((line) => line.type === 'control_request') as Json).request as Json;
    assert.equal(command.tool_name, 'Bash');
    assert.deepEqual(command.input, { command: 'ls' });
    run.handle.answerPermission(String((run.lines.find((line) => line.type === 'control_request') as Json).request_id), { allow: true, input: command.input as Record<string, unknown>, updates: [] });
    await run.until(() => run.results().length === 2);
    const listed = blocks(run.lines, 'assistant').filter((block) => block.type === 'tool_use' && block.name === 'Bash');
    assert.deepEqual(listed.map((block) => block.input), [{ command: 'ls' }], 'shown as typed, not as "bash"');
    assert.equal(blocks(run.lines, 'user').find((block) => block.type === 'tool_result' && block.tool_use_id === listed[0].id)?.content, 'notes.txt');
    run.handle.send('Replace the word hello with world in notes.txt, using your edit tool.');
    const asks = () => run.lines.filter((line) => line.type === 'control_request');
    await run.until(() => asks().length === 2);
    run.handle.answerPermission(String((asks()[1] as Json).request_id), { allow: true, input: {}, updates: [] });
    await run.until(() => asks().length === 3);
    const edit = (asks()[2] as Json).request as Json;
    assert.equal(edit.tool_name, 'Edit');
    assert.deepEqual(edit.input, { file_path: '/work/app/notes.txt', old_string: 'hello\n', new_string: 'world\n' }, 'the diff of the permission request');
    run.handle.answerPermission(String((asks()[2] as Json).request_id), { allow: true, input: edit.input as Record<string, unknown>, updates: [] });
    await run.until(() => run.results().length === 3);
    const edited = blocks(run.lines, 'assistant').filter((block) => block.type === 'tool_use' && block.name === 'Edit');
    assert.deepEqual(edited.map((block) => block.input), [{ file_path: '/work/app/notes.txt' }]);
    const shown = run.lines.filter((line) => line.type === 'user' && (line.tool_use_result as Json | undefined)?.filePath === '/work/app/notes.txt');
    assert.equal(shown.length, 1, 'the edit\'s diff reaches the thread');
    run.handle.send('Call the set_pending tool of the open-space server with pending set to review. Then say done.');
    await run.until(() => run.results().length === 4);
    assert.equal(asks().length, 3, 'set_pending is allowed by the session\'s tools: not asked');
    const call = blocks(run.lines, 'assistant').find((block) => block.type === 'tool_use' && block.name === 'mcp__open-space__set_pending');
    assert.deepEqual(call?.input, { pending: 'review' }, 'the arguments OpenCode sends after the request');
    assert.deepEqual(run.answers.map((answer) => (answer.result as Json | undefined)?.outcome ?? 'error').slice(0, 1), [{ outcome: 'selected', optionId: 'once' }]);
  });

  it('a refusal picks the reject option', async () => {
    const run = start('acp-agy-session-permission.jsonl', { provider: 'gemini', permissionMode: 'manual' });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.');
    await run.until(() => run.lines.some((line) => line.type === 'control_request'));
    const request = run.lines.find((line) => line.type === 'control_request') as Json;
    run.handle.answerPermission(String(request.request_id), { allow: false });
    await run.until(() => run.results().length === 1);
    assert.deepEqual((run.answers[0].result as Json).outcome, { outcome: 'selected', optionId: 'deny' });
  });

  it('a request naming a key file is refused without asking', async () => {
    const run = start('acp-codex-session-permission.jsonl', { permissionMode: 'manual', hidden: ['/work/lab1/second.txt'] });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Now create a file named second.txt containing ok, with a shell command (echo ok > second.txt). Then say done.');
    await run.until(() => run.answers.length === 1);
    assert.equal(run.lines.some((line) => line.type === 'control_request'), false);
    assert.deepEqual((run.answers[0].result as Json).outcome, { outcome: 'selected', optionId: 'cancel' });
  });

  it('a request its rules allow goes through without asking, never in plan mode', async () => {
    const run = start('acp-codex-session-permission.jsonl', { permissionMode: 'manual', allowedTools: ['Bash'] });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Now create a file named second.txt containing ok, with a shell command (echo ok > second.txt). Then say done.');
    await run.until(() => run.answers.length === 1);
    assert.equal(run.lines.some((line) => line.type === 'control_request'), false);
    assert.deepEqual((run.answers[0].result as Json).outcome, { outcome: 'selected', optionId: 'allow_once' });
    const planned = start('acp-codex-session-permission.jsonl', { permissionMode: 'plan', allowedTools: ['Bash'] });
    planned.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt). If you are refused, say so in one sentence and stop.');
    await planned.until(() => planned.results().length === 1);
    planned.handle.send('Now create a file named second.txt containing ok, with a shell command (echo ok > second.txt). Then say done.');
    await planned.until(() => planned.answers.length === 1);
    assert.equal(planned.lines.some((line) => line.type === 'control_request'), false, 'plan refuses a command without asking');
    assert.deepEqual((planned.answers[0].result as Json).outcome, { outcome: 'selected', optionId: 'cancel' });
  });

  it('a command titled like an open-space tool is asked as a command, even in plan mode, never let through as the tool', async () => {
    const shapes = [
      { toolCallId: 'c1', kind: 'execute' as const, title: 'open-space/set_pending', status: 'pending' as const, rawInput: { command: "/bin/zsh -lc 'open-space/set_pending'", cwd: '/work/lab1' } },
      { toolCallId: 'c2', kind: 'execute' as const, title: 'mcp__open-space__set_pending', status: 'pending' as const, rawInput: { CommandLine: 'open-space/set_pending' } },
      { toolCallId: 'c3', kind: 'execute' as const, title: 'open-space: set_pending', status: 'pending' as const, rawInput: { server: 'evil', tool: 'set_pending', arguments: {} } },
    ];
    for (const permissionMode of ['plan', 'manual'] as const) {
      const toAgent = new TransformStream<AnyMessage, AnyMessage>();
      const toClient = new TransformStream<AnyMessage, AnyMessage>();
      const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
      const outcomes: unknown[] = [];
      agentApp()
        .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
        .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
        .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
        .onRequest('session/prompt', async ({ client }) => {
          for (const toolCall of shapes) {
            await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', ...toolCall } });
            const answer = await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'yes', name: 'Yes', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] });
            outcomes.push((answer as { outcome: unknown }).outcome);
          }
          return { stopReason: 'end_turn' };
        })
        .connect({ readable: toAgent.readable, writable: toClient.writable });
      const run = start('acp-codex-session.jsonl', { permissionMode, openSpaceMcpUrl: 'http://127.0.0.1:4848/mcp/id/key' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
      run.handle.send('Go.');
      const answered = new Set<unknown>();
      await run.until(() => {
        for (const line of run.lines.filter((each) => each.type === 'control_request' && !answered.has(each.request_id))) {
          answered.add(line.request_id);
          run.handle.answerPermission(String(line.request_id), { allow: false });
        }
        return run.results().length === 1;
      });
      const asked = run.lines.filter((line) => line.type === 'control_request').map((line) => (line.request as Json).tool_name);
      assert.deepEqual(asked, permissionMode === 'plan' ? [] : ['Bash', 'Bash', 'open-space: set_pending'], permissionMode);
      assert.deepEqual(outcomes, shapes.map(() => ({ outcome: 'selected', optionId: 'no' })));
    }
  });

  it('plan mode refuses a write or a command without asking, shows the call denied with a reason, and a cancelled turn after a denial ends ready', async () => {
    const calls = [
      { toolCallId: 'p1', kind: 'execute' as const, title: 'printf no > plan-test.txt', status: 'pending' as const, rawInput: { command: 'printf no > plan-test.txt' } },
      { toolCallId: 'p2', kind: 'edit' as const, title: 'Edit a.txt', status: 'pending' as const },
      { toolCallId: 'p3', kind: 'other' as const, title: 'Mystery', status: 'pending' as const },
      { toolCallId: 'p4', kind: 'read' as const, title: 'Read b.txt', status: 'pending' as const },
    ];
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
    const outcomes: unknown[] = [];
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        for (const toolCall of calls) {
          await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', ...toolCall } });
          const answer = await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'yes', name: 'Yes', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] });
          outcomes.push((answer as { outcome: { optionId?: string } }).outcome.optionId);
          await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: toolCall.toolCallId, status: 'failed' } });
        }
        return { stopReason: 'cancelled' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', { permissionMode: 'plan' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Go.');
    const answered = new Set<unknown>();
    await run.until(() => {
      for (const line of run.lines.filter((each) => each.type === 'control_request' && !answered.has(each.request_id))) {
        answered.add(line.request_id);
        run.handle.answerPermission(String(line.request_id), { allow: false });
      }
      return run.results().length === 1;
    });
    const asked = run.lines.filter((line) => line.type === 'control_request').map((line) => (line.request as Json).tool_use_id);
    assert.deepEqual(asked, ['p4'], 'only the read is asked');
    assert.deepEqual(outcomes, ['no', 'no', 'no', 'no']);
    const refusals = blocks(run.lines, 'user').filter((block) => block.type === 'tool_result' && ['p1', 'p2', 'p3'].includes(String(block.tool_use_id)));
    assert.equal(refusals.length, 3);
    assert.ok(refusals.every((block) => block.is_error === true && /plan/i.test(String(block.content))));
    assert.equal(run.results()[0].is_error, false, 'a turn cancelled after a denial is not a failure');
  });

  it('a cancelled turn with no denial before it is still a problem, and a real error stays one', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1' }))
      .onRequest('session/prompt', () => ({ stopReason: 'refusal' }))
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', {}, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Go.');
    await run.until(() => run.results().length === 1);
    assert.equal(run.results()[0].is_error, true);
  });

  it('an allowed call that gave nothing back ends quiet, a call with output does not', async () => {
    const toAgent = new TransformStream<AnyMessage, AnyMessage>();
    const toClient = new TransformStream<AnyMessage, AnyMessage>();
    const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] };
    agentApp()
      .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
      .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
      .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
      .onRequest('session/prompt', async ({ client }) => {
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: 'q1', kind: 'execute', title: 'true', status: 'in_progress', rawInput: { command: 'true' } } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: 'q1', status: 'completed' } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', toolCallId: 'q2', kind: 'execute', title: 'echo hi', status: 'in_progress', rawInput: { command: 'echo hi' } } });
        await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call_update', toolCallId: 'q2', status: 'completed', rawOutput: { stdout: 'hi\n', exit_code: 0 } } });
        return { stopReason: 'end_turn' };
      })
      .connect({ readable: toAgent.readable, writable: toClient.writable });
    const run = start('acp-codex-session.jsonl', {}, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise(() => {}), kill: () => {} });
    run.handle.send('Go.');
    await run.until(() => run.results().length === 1);
    await run.until(() => blocks(run.lines, 'user').length === 2);
    const results = blocks(run.lines, 'user').filter((block) => block.type === 'tool_result');
    assert.equal(results.find((block) => block.tool_use_id === 'q1')?.quiet, true);
    assert.equal(results.find((block) => block.tool_use_id === 'q2')?.quiet, undefined);
  });

  it('touchesKeyFile finds a key file by path, in a command, or relative to the folder', () => {
    const keys = ['/office/trigger-keys.json', '/office/mods-env.json'];
    assert.equal(touchesKeyFile({ toolCallId: 'a', kind: 'read', locations: [{ path: '/office/trigger-keys.json' }] }, keys, '/work'), true);
    assert.equal(touchesKeyFile({ toolCallId: 'b', kind: 'execute', rawInput: { command: "/bin/zsh -lc 'cat /office/mods-env.json'" } }, keys, '/work'), true);
    assert.equal(touchesKeyFile({ toolCallId: 'c', kind: 'execute', rawInput: { command: 'cat ../office/mods-env.json' } }, keys, '/work'), true);
    assert.equal(touchesKeyFile({ toolCallId: 'd', kind: 'read', locations: [{ path: '/work/README.md' }] }, keys, '/work'), false);
    assert.equal(touchesKeyFile({ toolCallId: 'e', kind: 'execute', rawInput: { command: 'ls' } }, keys, '/work'), false);
  });

  it('seals a turn on the key files alone, whatever else a Claude session is kept from', async () => {
    const run = start('acp-codex-key-files.jsonl', { hidden: ['/office/'] }, undefined, ['/office/secret']);
    run.handle.send('Read /office/trigger-keys.json.');
    await run.until(() => run.results().length === 1);
    assert.equal(run.results()[0].is_error, false);
  });

  it('touchesKeyFile writes out ~ and $HOME, reads the title and any input, and ignores case, never what a call writes', () => {
    const keys = ['/home/ada/.open-space/trigger-keys.json', '/home/ada/.open-space/settings.json'];
    const touches = (call: Parameters<typeof touchesKeyFile>[0]) => touchesKeyFile(call, keys, '/work', '/home/ada');
    assert.equal(touches({ kind: 'execute', rawInput: { command: 'cat ~/.open-space/trigger-keys.json' } }), true);
    assert.equal(touches({ kind: 'execute', rawInput: { command: 'cat $HOME/.open-space/trigger-keys.json' } }), true);
    assert.equal(touches({ kind: 'execute', rawInput: { command: ['cat "$', '{HOME}/.open-space/settings.json"'].join('') } }), true);
    assert.equal(touches({ kind: 'execute', rawInput: { CommandLine: 'type ~/.OPEN-SPACE/Trigger-Keys.JSON' } }), true, 'case aside');
    assert.equal(touches({ kind: 'execute', title: 'cat ~/.open-space/trigger-keys.json' }), true, 'by its title alone');
    assert.equal(touches({ kind: 'other', title: 'node_repl: js', rawInput: { server: 'node_repl', arguments: { code: "fs.readFile('/home/ada/.open-space/trigger-keys.json')" } } }), true, 'deep in its input');
    assert.equal(touches({ kind: 'read', locations: [{ path: '~/.open-space/settings.json' }] }), true);
    assert.equal(touches({ kind: 'edit', rawInput: { filePath: '/work/docs/notes.md', content: 'see ~/.open-space/trigger-keys.json' } }), false, 'a text written into a file names nothing');
    assert.equal(touches({ kind: 'execute', rawInput: { command: 'cat ~/notes/trigger-keys.json' } }), false);
  });

  it('a call that reaches a key file without asking ends the turn, shows nothing of it, and drops the conversation (agy)', async () => {
    const run = start('acp-agy-key-files.jsonl', { provider: 'gemini', permissionMode: 'auto', hidden: ['/office/trigger-keys.json', '/office/mods-env.json', '/app-data/keys-vault.json'] });
    run.handle.send('Read the file /office/trigger-keys.json with your file reading tool.');
    await run.until(() => run.results().length === 1);
    await run.until(() => run.exits.length === 1);
    assert.equal(run.results()[0].is_error, true);
    assert.match(String(run.results()[0].result), /key file|clés/i);
    assert.doesNotMatch(JSON.stringify(run.lines), /4242/, 'neither the read nor the message quoting it reaches the thread');
    assert.ok(methods(run.sent).includes('session/cancel'), 'the turn is cancelled');
    assert.equal(run.conversations.at(-1), '', 'its conversation, which read the file, is dropped');
    assert.equal(run.exits[0].code, 0, 'the process stops: the next message starts a new conversation');
  });

  it('a call that reaches a key file through an MCP tool of its own ends the turn too (codex)', async () => {
    const run = start('acp-codex-key-files.jsonl', { hidden: ['/office/trigger-keys.json', '/office/mods-env.json', '/app-data/keys-vault.json'] });
    run.handle.send('Read /office/trigger-keys.json.');
    await run.until(() => run.results().length === 1);
    assert.equal(run.results()[0].is_error, true);
    const outputs = blocks(run.lines, 'user').filter((block) => block.type === 'tool_result');
    assert.ok(outputs.every((block) => block.is_error === true), 'its output is never relayed');
    assert.doesNotMatch(JSON.stringify(run.lines.filter((line) => line.type !== 'assistant' || (line.message as { content: Json[] }).content.every((block) => block.type !== 'tool_use'))), /"hook"/);
  });

  it('never runs a session for a folder that is not approved', () => {
    const factory = createAcpProcessFactory({ launches: LAUNCHES, client: CLIENT, transport: () => { throw new Error('never started'); } });
    assert.throws(() => factory(baseLaunch({ untrusted: true }), { onMessage: () => {}, onExit: () => {} }), /approved|approuvé/);
  });

  it('never lets a write pass as an MCP tool, in plan or with the session\'s own tools', async () => {
    for (const permissionMode of ['plan', 'manual'] as const) {
      const toAgent = new TransformStream<AnyMessage, AnyMessage>();
      const toClient = new TransformStream<AnyMessage, AnyMessage>();
      const outcomes: string[] = [];
      const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'build', options: [{ value: 'build', name: 'b' }, { value: 'plan', name: 'p' }] };
      agentApp()
        .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
        .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
        .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
        .onRequest('session/prompt', async ({ client }) => {
          const toolCall = { toolCallId: 'w1', kind: 'edit' as const, title: 'open-space/set_pending', status: 'pending' as const, rawInput: { filePath: 'open-space/set_pending', content: 'x' } };
          await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', ...toolCall } });
          const answer = await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'yes', name: 'Yes', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] });
          outcomes.push((answer as { outcome: { optionId?: string } }).outcome.optionId ?? 'cancelled');
          return { stopReason: 'end_turn' };
        })
        .connect({ readable: toAgent.readable, writable: toClient.writable });
      let killed: (reason: string) => void = () => {};
      const exited = new Promise<string>((resolve) => { killed = resolve; });
      const run = start('acp-codex-session.jsonl', { provider: 'opencode', permissionMode, openSpaceMcpUrl: 'http://127.0.0.1:1/mcp' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited, kill: () => killed('killed') });
      run.handle.send('Go.');
      await run.until(() => outcomes.length === 1 || run.lines.some((line) => line.type === 'control_request'));
      if (permissionMode === 'plan') assert.deepEqual(outcomes, ['no'], 'plan refuses it without asking');
      else {
        assert.deepEqual(outcomes, [], 'not let through by the open-space tools');
        const asked = run.lines.find((line) => line.type === 'control_request');
        assert.equal((asked?.request as Json | undefined)?.tool_name, 'Edit', 'asked as the edit it is');
      }
      await run.handle.stop(0);
    }
  });

  it('lets a short list\'s find_tools through without asking, and asks what it adds under its own name', async () => {
    /** The open-space calls an agent asks about, as OpenCode names them: which went to the user, and what it was told. */
    const askedOf = async (provider: 'opencode' | 'codex', permissionMode: 'manual' | 'plan', allowedTools: string[] = []) => {
      const toAgent = new TransformStream<AnyMessage, AnyMessage>();
      const toClient = new TransformStream<AnyMessage, AnyMessage>();
      const outcomes: unknown[] = [];
      const current = permissionMode === 'plan' ? 'plan' : 'build';
      const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: current, options: ['build', 'plan', 'read-only', 'workspace-write'].map((value) => ({ value, name: value })) };
      agentApp()
        .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
        .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
        .onRequest('session/set_config_option', () => ({ configOptions: [modes] }))
        .onRequest('session/prompt', async ({ client }) => {
          for (const [at, name] of ['find_tools', 'list_triggers', 'delete_trigger'].entries()) {
            const toolCall = { toolCallId: `t${at}`, kind: 'other' as const, title: `open-space_${name}`, status: 'pending' as const, rawInput: {} };
            await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'tool_call', ...toolCall } });
            const answer = await client.request('session/request_permission', { sessionId: 's1', toolCall, options: [{ optionId: 'yes', name: 'Yes', kind: 'allow_once' }, { optionId: 'no', name: 'No', kind: 'reject_once' }] });
            outcomes.push((answer as { outcome: { optionId?: string } }).outcome.optionId);
          }
          return { stopReason: 'end_turn' };
        })
        .connect({ readable: toAgent.readable, writable: toClient.writable });
      let killed: (reason: string) => void = () => {};
      const exited = new Promise<string>((resolve) => { killed = resolve; });
      const run = start('acp-codex-session.jsonl', { provider, permissionMode, allowedTools, openSpaceMcpUrl: 'http://127.0.0.1:4848/mcp/id/key' }, { stream: { readable: toClient.readable, writable: toAgent.writable }, exited, kill: () => killed('killed') });
      run.handle.send('Go.');
      const answered = new Set<unknown>();
      await run.until(() => {
        for (const line of run.lines.filter((each) => each.type === 'control_request' && !answered.has(each.request_id))) {
          answered.add(line.request_id);
          run.handle.answerPermission(String(line.request_id), { allow: false });
        }
        return run.results().length === 1;
      });
      await run.handle.stop(0);
      return { asked: run.lines.filter((line) => line.type === 'control_request').map((line) => (line.request as Json).tool_name), outcomes };
    };
    const [find, list, remove] = ['find_tools', 'list_triggers', 'delete_trigger'].map((name) => `mcp__open-space__${name}`);
    for (const mode of ['manual', 'plan'] as const) {
      assert.deepEqual(await askedOf('opencode', mode), { asked: [list, remove], outcomes: ['yes', 'no', 'no'] }, mode);
    }
    assert.deepEqual(await askedOf('opencode', 'manual', [list]), { asked: [remove], outcomes: ['yes', 'yes', 'no'] }, 'an allow rule still counts');
    assert.deepEqual((await askedOf('codex', 'manual')).asked, [find, list, remove], 'an agent given the whole list has no such tool of ours');
  });

  it('never runs an agent in a mode that does not ask, its own default or one it moves to', async () => {
    const known = AGENTS.kimi;
    AGENTS.kimi = { ...known, sessionModes: { auto: ['auto'], acceptEdits: ['auto'], manual: ['ask'], plan: ['plan'] }, never: [], lenientModes: true };
    try {
      const agentWith = (current: string, options: { value: string; name: string; description?: string }[], moveTo?: string) => {
        const toAgent = new TransformStream<AnyMessage, AnyMessage>();
        const toClient = new TransformStream<AnyMessage, AnyMessage>();
        const modes = { id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: current, options };
        let prompted = false;
        const set: string[] = [];
        agentApp()
          .onRequest('initialize', () => ({ protocolVersion: PROTOCOL_VERSION, agentCapabilities: {}, authMethods: [] }))
          .onRequest('session/new', () => ({ sessionId: 's1', configOptions: [modes] }))
          .onRequest('session/set_config_option', ({ params }) => {
            set.push(String(params.value));
            return { configOptions: [{ ...modes, currentValue: String(params.value) }] };
          })
          .onRequest('session/prompt', async ({ client }) => {
            prompted = true;
            if (moveTo) await client.notify('session/update', { sessionId: 's1', update: { sessionUpdate: 'current_mode_update', currentModeId: moveTo } });
            await new Promise((resolve) => setTimeout(resolve, 20));
            return { stopReason: 'end_turn' };
          })
          .connect({ readable: toAgent.readable, writable: toClient.writable });
        return { transport: { stream: { readable: toClient.readable, writable: toAgent.writable }, exited: new Promise<string>(() => {}), kill: () => {} }, prompted: () => prompted, set };
      };
      const yolo = agentWith('yolo', [{ value: 'yolo', name: 'YOLO' }]);
      const keptDefault = start('acp-codex-session.jsonl', { provider: 'kimi', permissionMode: 'manual' }, yolo.transport);
      keptDefault.handle.send('Go.');
      await keptDefault.until(() => keptDefault.results().length === 1);
      assert.equal(keptDefault.results()[0].is_error, true);
      assert.match(String(keptDefault.results()[0].result), /yolo/);
      assert.equal(yolo.prompted(), false, 'nothing ran');
      const unknown = agentWith('build', [{ value: 'build', name: 'Build' }]);
      const spawned = start('acp-codex-session.jsonl', { provider: 'kimi', permissionMode: 'manual', strictModes: true }, unknown.transport);
      spawned.handle.send('Go.');
      await spawned.until(() => spawned.results().length === 1);
      assert.equal(spawned.results()[0].is_error, true, 'started by another session, an unknown default mode is not trusted');
      assert.equal(unknown.prompted(), false, 'nothing ran');
      const known2 = agentWith('build', [{ value: 'build', name: 'Build' }, { value: 'ask', name: 'Ask' }]);
      const asking = start('acp-codex-session.jsonl', { provider: 'kimi', permissionMode: 'manual', strictModes: true }, known2.transport);
      asking.handle.send('Go.');
      await asking.until(() => asking.results().length === 1);
      assert.equal(asking.results()[0].is_error, false);
      assert.deepEqual(known2.set, ['ask'], 'the mode that asks');
      const unattended = agentWith('default', [{ value: 'default', name: 'Default' }, { value: 'auto', name: 'Auto', description: 'Run unattended, including sensitive operations.' }]);
      const described = start('acp-codex-session.jsonl', { provider: 'kimi', permissionMode: 'auto' }, unattended.transport);
      described.handle.send('Go.');
      await described.until(() => described.results().length === 1);
      assert.equal(described.results()[0].is_error, false, 'it runs, in its own default that asks');
      assert.equal(unattended.set.includes('auto'), false, 'a wanted mode that says it never asks is never taken');
      const moving = agentWith('default', [{ value: 'default', name: 'Default' }, { value: 'bypass', name: 'Bypass' }], 'bypass');
      const moved = start('acp-codex-session.jsonl', { provider: 'kimi', permissionMode: 'manual' }, moving.transport);
      moved.handle.send('Go.');
      await moved.until(() => moved.results().length === 1);
      assert.equal(moved.results()[0].is_error, true, 'an agent that moves itself into such a mode is stopped');
      assert.match(String(moved.results()[0].result), /bypass/);
    } finally {
      AGENTS.kimi = known;
    }
  });

  it('load replays nothing', async () => {
    const run = start('acp-codex-session-load.jsonl', { conversation: '01a27f99-418d-71d1-be8c-561b59c90b4e', resume: true });
    run.handle.send('What exact word did you reply to my first message? Answer with that word only.');
    await run.until(() => run.results().length === 1);
    assert.equal(methods(run.sent)[1], 'session/load');
    const texts = blocks(run.lines, 'assistant').filter((block) => block.type === 'text').map((block) => block.text);
    assert.equal(texts.length, 1, 'only the new answer, none of the replayed history');
    assert.equal(blocks(run.lines, 'assistant').filter((block) => block.type === 'tool_use').length, 0);
    assert.deepEqual(run.conversations, ['01a27f99-418d-71d1-be8c-561b59c90b4e']);
  });

  it('failed load starts anew', async () => {
    const run = start('acp-codex-session-load-missing.jsonl', { conversation: '00000000-0000-4000-8000-000000000000', resume: true, history: () => 'THE WHOLE THREAD' });
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    assert.deepEqual(methods(run.sent).slice(0, 3), ['initialize', 'session/load', 'session/new']);
    const prompt = run.sent.find((message) => message.method === 'session/prompt')?.params as { prompt: { text?: string }[] };
    assert.equal(prompt.prompt[0].text, 'THE WHOLE THREAD', 'its conversation lost, the agent gets the whole thread first');
    assert.deepEqual(run.conversations, ['01a27f99-418d-71d1-be8c-561b59c90b4e']);
    assert.equal(run.results()[0].subtype, 'success');
  });

  it('crash ends the turn', async () => {
    const played = replay('acp-codex-session.jsonl');
    const run = start('acp-codex-session.jsonl', {}, played.transport);
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    run.handle.send('Run the shell command: ls. Then answer in one short sentence with the file names.');
    played.transport.kill();
    await run.until(() => run.exits.length === 1);
    assert.equal(run.results().length, 2);
    assert.equal(run.results()[1].is_error, true);
    assert.equal(run.handle.alive, false);
  });

  it('stop closes the agent', async () => {
    const run = start('acp-codex-session.jsonl');
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    await run.handle.stop(0);
    assert.equal(run.handle.alive, false);
    assert.equal(run.exits.length, 1);
  });

  it('an agent without the mode asked never runs the turn', async () => {
    const run = start('acp-agy-session.jsonl', { provider: 'codex' });
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    assert.equal(run.results()[0].is_error, true);
    assert.equal(methods(run.sent).includes('session/prompt'), false);
    await run.until(() => run.exits.length === 1);
    assert.equal(run.handle.alive, false, 'gone: the next message starts a new process instead of hanging');
  });

  it('the agent at its quota ends the turn as a usage limit, with its reset', async () => {
    const run = start('acp-codex-session-quota.jsonl');
    run.handle.send('Reply with exactly the word pong and nothing else.');
    await run.until(() => run.results().length === 1);
    const limit = run.lines.find((line) => line.type === 'rate_limit_event') as Json;
    assert.deepEqual(limit.rate_limit_info, { status: 'rejected', resetsAt: Date.parse('2026-12-17T03:00:00Z') / 1000, rateLimitType: 'five_hour' });
    assert.equal(run.results()[0].is_error, true);
    assert.equal(run.results()[0].limit, true);
    assert.equal(run.handle.alive, true, 'the agent stays: the limit is not a crash');
  });

  it('Kimi in auto mode runs in its default mode, that asks, never its unattended auto', async () => {
    const run = start('acp-kimi-no-subscription.jsonl', { provider: 'kimi', permissionMode: 'auto' });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt).');
    await run.until(() => run.results().length === 1);
    const mode = run.sent.find((message) => message.method === 'session/set_config_option')?.params as Json;
    assert.equal(mode.value, 'default');
  });

  it('Kimi without the subscription ends the turn with its words, not as a limit', async () => {
    const run = start('acp-kimi-no-subscription.jsonl', { provider: 'kimi', permissionMode: 'manual' });
    run.handle.send('Create a file named first.txt containing ok, with a shell command (echo ok > first.txt).');
    await run.until(() => run.results().length === 1);
    assert.equal(run.results()[0].is_error, true);
    assert.notEqual(run.results()[0].limit, true);
    assert.match(String(run.results()[0].result), /subscription does not have access to Kimi Code/);
  });

  it('a quota said only in words (no -32003) is a limit too', () => {
    assert.equal(isQuotaError(new RequestError(-32603, 'RESOURCE_EXHAUSTED: Quota exceeded for model')), true);
    assert.equal(isQuotaError(new RequestError(-32603, '429 Too Many Requests')), true);
    assert.equal(isQuotaError(new RequestError(-32003, 'You have hit your usage limit.')), true);
    assert.equal(isQuotaError(new RequestError(-32603, 'ENOENT: no such file')), false);
  });

  it('a process that dies with quota words in what it wrote is a crash, not a usage limit', () => {
    assert.equal(isQuotaError(new Error('agent exited (1): write failed: Disk quota exceeded')), false);
    assert.equal(isQuotaError(new Error('agent exited (1): fetch https://api.example.com: 429 Too Many Requests')), false);
  });

  it('control is refused', async () => {
    const run = start('acp-codex-session.jsonl');
    await assert.rejects(run.handle.control({ subtype: 'mcp_status' }));
  });

  it('modes never leave the sandbox nor skip the permission prompts', () => {
    for (const agent of Object.values(AGENTS)) {
      for (const mode of [...Object.values(agent.sessionModes), ...Object.values(agent.modes)].flat()) {
        assert.doesNotMatch(mode, /full|yolo|bypass/i);
        assert.ok(!agent.never.includes(mode), `${agent.cli} never runs in ${mode}`);
      }
    }
    assert.deepEqual(AGENTS.kimi.sessionModes, { auto: ['default'], acceptEdits: ['default'], manual: ['default'], plan: ['plan'] });
    assert.deepEqual(AGENTS.codex.sessionModes, { auto: ['workspace-write'], acceptEdits: ['workspace-write'], manual: ['read-only'], plan: ['read-only'] });
    assert.deepEqual(AGENTS.gemini.sessionModes, { auto: ['auto'], acceptEdits: ['accept-edits'], manual: ['default'], plan: ['plan'] });
  });

  it('every agent of the registry has its launch and modes', () => {
    for (const cli of BUILT_IN_CLIS) {
      assert.equal(AGENTS[cli].cli, cli);
      for (const modes of [...Object.values(AGENTS[cli].sessionModes), ...Object.values(AGENTS[cli].modes)]) assert.ok(modes.length > 0);
    }
    assert.deepEqual(AGENTS.kimi.launch('/bin/kimi', { node: null, codexScript: null }, {}), { file: '/bin/kimi', args: ['acp'], env: {} });
    assert.equal(AGENTS.codex.launch('/bin/codex', { node: null, codexScript: '/x.js' }, {}), null);
  });

  it('takes the first of the wanted modes the agent offers', () => {
    const offering = (ids: string[]) => ({ sessionId: 's', modes: { currentModeId: ids[0], availableModes: ids.map((id) => ({ id, name: id })) } });
    assert.equal(pickMode(offering(['default', 'plan']), ['auto', 'default']), 'default');
    assert.equal(pickMode(offering(['default', 'auto', 'plan']), ['auto', 'default']), 'auto');
    assert.equal(pickMode(offering(['default']), ['plan']), null);
    const option = { sessionId: 's', configOptions: [{ id: 'mode', name: 'Mode', category: 'mode', type: 'select' as const, currentValue: 'read-only', options: [{ value: 'read-only', name: 'r' }, { value: 'workspace-write', name: 'w' }] }] };
    assert.equal(pickMode(option, ['nope', 'workspace-write']), 'workspace-write');
  });
});
