// Prints how big the tools/list of the open-space MCP server is for each kind of caller: the whole catalogue, and what is
// listed now. A token is about 3.5 characters of JSON. Run: node scripts/mcp-tools-size.ts
import { RUN_TOOLS } from '../server/claude-process.ts';
import { listedFor, MCP_SERVER, toolsFor, type Caller } from '../server/mcp.ts';
import type { WorkerCli } from '../shared/protocol.ts';

const CHARS_PER_TOKEN = 3.5;
const PIPELINE_TOOLS = ['pipeline_status', 'pipeline_say', 'pipeline_verdict', 'start_pipeline_agent', 'pipeline_send_back', 'pipeline_tag', 'pipeline_rename'].map((tool) => `mcp__${MCP_SERVER}__${tool}`);
const WORKERS: WorkerCli[] = ['codex'];

const session: Caller = { session: 's1' };
const callers: { label: string; caller: Caller; workers: WorkerCli[]; allowed: string[] }[] = [
  { label: 'plain session', caller: session, workers: [], allowed: [] },
  { label: 'pipeline agent', caller: session, workers: [], allowed: PIPELINE_TOOLS },
  { label: 'session with workers', caller: session, workers: WORKERS, allowed: [] },
  { label: 'external program', caller: { external: true }, workers: [], allowed: [] },
  { label: "messenger's agent", caller: { messenger: 'bot' }, workers: [], allowed: [] },
];

const size = (tools: unknown[]) => {
  const chars = JSON.stringify(tools).length;
  return { tools: tools.length, chars, tokens: Math.round(chars / CHARS_PER_TOKEN) };
};
const row = (cells: (string | number)[]) => cells.map((cell, at) => String(cell)[at ? 'padStart' : 'padEnd'](at ? 10 : 22)).join(' ');

console.log(row(['caller', 'tools', 'chars', 'tokens', 'tools', 'chars', 'tokens', 'kept']));
console.log(row(['', '(before)', '', '', '(now)', '', '', '']));
for (const { label, caller, workers, allowed } of callers) {
  const before = size(toolsFor(caller, workers));
  const after = size(listedFor(caller, workers, false, allowed));
  console.log(row([label, before.tools, before.chars, before.tokens, after.tools, after.chars, after.tokens, `${Math.round((after.chars / before.chars) * 100)} %`]));
}
const given = RUN_TOOLS.filter((rule) => rule.startsWith(`mcp__${MCP_SERVER}__`)).length;
console.log(`\nThe tools a session is given without asking are listed as before (${given} of them); find_operations, read_operation and run_operation reach the others.`);
