// The commands a session ran, read from Claude Code's transcripts: when, and in which folders (server/shell-writes.ts).
import path from 'node:path';
import { commandFolders } from './code-repo.ts';
import { asArray, asString, isJson } from './json.ts';

export interface ShellRun { folders: string[]; from: number; to: number; commits: boolean }
export type OpenRuns = Map<string, Omit<ShellRun, 'to'>>;

const SHELL_TOOLS = new Set(['Bash', 'PowerShell']);
const COMMITS = /\bgit\b[^\n;&|]*\bcommit\b/;

/** Adds what one line of a transcript says of its commands: one that starts goes in `open`, one that ends in `runs`. */
export function readShellRuns(line: string, open: OpenRuns, runs: ShellRun[]): void {
  const starts = line.includes('"tool_use"'), ends = open.size > 0 && line.includes('"tool_result"');
  if (!starts && !ends) return;
  let record: unknown;
  try { record = JSON.parse(line); } catch { return; }
  if (!isJson(record) || !isJson(record.message)) return;
  const at = Date.parse(asString(record.timestamp));
  if (Number.isNaN(at)) return;
  for (const block of asArray(record.message.content)) {
    if (!isJson(block)) continue;
    if (block.type === 'tool_use' && SHELL_TOOLS.has(asString(block.name)) && isJson(block.input)) {
      const command = asString(block.input.command), cwd = asString(record.cwd);
      open.set(asString(block.id), { folders: [...new Set([...(path.isAbsolute(cwd) ? [cwd] : []), ...commandFolders(command)])], from: at, commits: COMMITS.test(command) });
    }
    const run = block.type === 'tool_result' ? open.get(asString(block.tool_use_id)) : undefined;
    if (!run) continue;
    open.delete(asString(block.tool_use_id));
    runs.push({ ...run, to: at });
  }
}
