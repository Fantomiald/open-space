// A stand-in for OpenCode over ACP, as much as the MCP tests need: the modes it is run in ("build", "plan"), and the MCP
// servers it was handed, said back to "your servers". "slow" works until it is cancelled; anything else is done at once.
import { createInterface } from 'node:readline';

interface Line { id?: number; method?: string; params: { mcpServers?: unknown; prompt?: { text?: string }[] } }

const send = (message: object) => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
const modes = { currentModeId: 'build', availableModes: ['build', 'plan'].map((mode) => ({ id: mode, name: mode })) };
let servers: unknown;
let slow: number | undefined;

function prompt(id: number, text: string) {
  if (text.includes('slow')) { slow = id; return; }
  const said = text.includes('your servers') ? JSON.stringify(servers) : 'done';
  send({ method: 'session/update', params: { sessionId: 'contract', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: said } } } });
  send({ id, result: { stopReason: 'end_turn' } });
}

createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, method, params } = JSON.parse(line) as Line;
  if (method === 'session/cancel' && slow !== undefined) send({ id: slow, result: { stopReason: 'cancelled' } });
  if (id === undefined) return;
  if (method === 'initialize') send({ id, result: { protocolVersion: 1, agentCapabilities: {}, authMethods: [] } });
  else if (method === 'session/new') {
    servers = params.mcpServers;
    send({ id, result: { sessionId: 'contract', modes } });
  } else if (method === 'session/set_mode') send({ id, result: {} });
  else if (method === 'session/prompt') prompt(id, params.prompt?.map((part) => part.text ?? '').join('') ?? '');
  else send({ id, error: { code: -32601, message: `no ${method}` } });
}).on('close', () => process.exit(0));
