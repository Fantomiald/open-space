// What the server gives Claude Code at its start: the addresses of the MCP servers of a session, as its agent gets them.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

export interface McpServer { url?: string; args?: string[] }

/**
 * The stand-in of fake-claude.ts in `folder`, its command line noted at each start. `bin`: what CLAUDE_BIN names.
 * `servers`: the MCP servers of the last session started, by name.
 */
export function noted(folder: string) {
  const bin = path.join(folder, 'claude.mjs'), file = path.join(folder, 'launches.jsonl');
  const standIn = pathToFileURL(path.join(import.meta.dirname, 'fake-claude.ts')).href;
  writeFileSync(bin, `#!/usr/bin/env node
import { appendFileSync } from 'node:fs';
appendFileSync(${JSON.stringify(file)}, JSON.stringify(process.argv.slice(2)) + '\\n');
await import(${JSON.stringify(standIn)});
`, { mode: 0o755 });

  function servers(): Record<string, McpServer> {
    const launches = existsSync(file) ? readFileSync(file, 'utf8').trim().split('\n').map((line) => JSON.parse(line) as string[]) : [];
    const args = launches.findLast((each) => each.includes('--session-id') || each.includes('--resume')) ?? [];
    const found: Record<string, McpServer> = {};
    // --mcp-config takes several configurations after it
    for (let at = args.indexOf('--mcp-config') + 1; at > 0 && at < args.length && !args[at].startsWith('--'); at++) {
      Object.assign(found, (JSON.parse(args[at]) as { mcpServers: Record<string, McpServer> }).mcpServers);
    }
    return found;
  }

  return { bin, servers };
}
