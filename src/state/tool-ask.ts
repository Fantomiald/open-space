import { parseCustomCommand } from '../../shared/custom-command.ts';
import { fold } from '../../shared/search.ts';
import { serverUrl, TOOLS } from '../../shared/tools.ts';

/** What the field of the tools leads to: a tool to open, a server to add with what is known of it, else a search. */
export type ToolAsk = { is: 'tool'; key: string } | { is: 'server'; name: string; url?: string; command?: string } | { is: 'search'; query: string };

const RUNNERS = ['npx', 'bunx', 'uvx', 'uv', 'node', 'bun', 'deno', 'pnpm', 'python', 'python3', 'docker'];
const NOT_A_NAME = ['run', 'exec', 'dlx', 'tool', 'x', 'mcp', 'server', 'www', 'api', 'app', 'com'];

const plain = (words: string) => fold(words).folded.split(/[^a-z0-9]+/).filter(Boolean);
const named = (parts: readonly string[]) => parts.flatMap(plain).find((part) => !NOT_A_NAME.includes(part)) ?? '';
const hostOf = (url: string) => new URL(url).host;

function commandName(args: readonly string[]): string {
  const wanted = args.find((arg) => !arg.startsWith('-') && !NOT_A_NAME.includes(arg)) ?? '';
  return named(wanted.replace(/(?<=.)@[^/]*$/, '').split('/').reverse());
}

/** `own`: the servers of the user's own, by the key of their panel and their name. */
export function toolAsk(asked: string, own: readonly { key: string; name: string }[]): ToolAsk {
  const query = asked.trim();
  const url = query.split(/\s+/).map(serverUrl).find((each) => each !== null);
  if (url) {
    const known = TOOLS.find((tool) => tool.url && hostOf(tool.url) === hostOf(url));
    return known ? { is: 'tool', key: known.id } : { is: 'server', name: named(new URL(url).hostname.split('.')), url };
  }
  const parsed = parseCustomCommand(query);
  if (parsed.ok && parsed.command.args.length > 0 && RUNNERS.includes(parsed.command.program)) return { is: 'server', name: commandName(parsed.command.args), command: query };
  const words = plain(query), said = ` ${words.join(' ')} `;
  const all = [...own.map(({ key, name }) => ({ key, names: [name] })), ...TOOLS.map((tool) => ({ key: tool.id, names: [tool.id, tool.name.fr, tool.name.en, ...(tool.mentions ?? []).map(({ name }) => name)] }))];
  const saying = all.find(({ names }) => names.some((name) => plain(name).length > 0 && said.includes(` ${plain(name).join(' ')} `)));
  if (saying) return { is: 'tool', key: saying.key };
  const begun = words.length === 1 ? all.filter(({ names }) => names.some((name) => plain(name).join(' ').startsWith(words[0]))) : [];
  return begun.length === 1 ? { is: 'tool', key: begun[0].key } : { is: 'search', query };
}
