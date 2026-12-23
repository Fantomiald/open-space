// Writes the Rust server's tools of the open-space MCP server (server-rs/src/mcp/server/tools.json) from server/mcp.ts,
// for as long as the old server stays.
//
//   node scripts/convert-mcp-tools.ts            writes the file
//   node scripts/convert-mcp-tools.ts --values   prints it, for the Rust test that compares them
//
// No word is retyped: who is given each tool is what toolsFor answers, and what only a running server says (its
// instructions, find_tools of a short list) is asked of handleMcp.

import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { type Caller, handleMcp, MCP_SETTINGS, type OpenSpaceApi, TOOLS, toolsFor } from '../server/mcp.ts';
import { FIND_TOOLS } from '../server/workers/agents.ts';

const CALLERS = { session: { session: 's' }, external: { external: true }, messenger: { messenger: 'b' } } satisfies Record<string, Caller>;
const given = (caller: Caller, name: string) => toolsFor(caller, ['codex'], false, ['codex']).some((tool) => tool.name === name);

// with a worker and an agent that draws, so that only the audience decides
const tools = TOOLS.map(({ for: _for, ...tool }) => ({ ...tool, for: Object.entries(CALLERS).filter(([, caller]) => given(caller, tool.name)).map(([audience]) => audience) }));

/** A server with one session on an agent of a short list, as far as initialize and tools/list look. */
const api = { sessions: () => [{ id: 's', provider: 'opencode' }], workers: { available: () => [], imageWorkers: () => [] } } as unknown as OpenSpaceApi;
const ask = async (method: string) => {
  const reply = await handleMcp(api, CALLERS.session, JSON.stringify({ jsonrpc: '2.0', id: 1, method }), '');
  return (reply.json as { result: { instructions?: string; tools?: { name: string; description: string; inputSchema: unknown; annotations: unknown }[] } }).result;
};
const { instructions } = await ask('initialize');
const found = (await ask('tools/list')).tools?.find((tool) => tool.name === FIND_TOOLS);
// its description ends with the names of the other tools, which the server adds itself
const names = found?.description.lastIndexOf(': ') ?? -1;
if (!found || names < 0 || !instructions) throw new Error('server/mcp.ts no longer says its instructions or find_tools as this script reads them');
const { name: _name, description, ...findTools } = found;

const written = `${JSON.stringify({ instructions, settings: MCP_SETTINGS, findTools: { description: description.slice(0, names + 2), ...findTools }, tools }, null, 1)}\n`;
if (process.argv.includes('--values')) process.stdout.write(written);
else writeFileSync(fileURLToPath(new URL('../server-rs/src/mcp/server/tools.json', import.meta.url)), written);
