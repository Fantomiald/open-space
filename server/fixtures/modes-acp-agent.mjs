// A bare ACP agent for tests, over raw JSON lines: MODES (comma list) are the modes it offers (none: it has no mode at
// all), it answers one prompt with a word and logs the modes it was asked for on stderr.
import { createInterface } from 'node:readline';

const modes = (process.env.MODES ?? '').split(',').filter(Boolean);
const send = (message) => process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', ...message })}\n`);
const answer = (id, result) => send({ id, result });

createInterface({ input: process.stdin }).on('line', (line) => {
  const { id, method, params } = JSON.parse(line);
  if (method === 'initialize') return answer(id, { protocolVersion: 1, agentCapabilities: {}, authMethods: [] });
  if (method === 'session/new') return answer(id, { sessionId: 's1', ...(modes.length ? { modes: { currentModeId: modes[0], availableModes: modes.map((mode) => ({ id: mode, name: mode })) } } : {}) });
  if (method === 'session/set_mode') {
    process.stderr.write(`mode ${params.modeId}\n`);
    return answer(id, {});
  }
  if (method === 'session/prompt') {
    send({ method: 'session/update', params: { sessionId: 's1', update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: 'done' } } } });
    return answer(id, { stopReason: 'end_turn' });
  }
  if (id !== undefined) send({ id, error: { code: -32601, message: `no ${method}` } });
});
