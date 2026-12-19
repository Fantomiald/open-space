// Which permission requests of an ACP agent a session's rules let through without asking the user (its allowedTools and
// the open-space tools every session or run uses), read the way Claude Code reads --allowedTools. Anything not matched
// is asked as usual: a rule this reader does not understand allows nothing.
import type { ToolKind } from '@agentclientprotocol/sdk';

/** A request as Open Space names it: Claude's tool name (Bash, Edit, Read, mcp__server__tool…), the agent's kind, its command unwrapped. */
export interface AskedCall { tool: string; kind?: ToolKind | null; command?: string }

const RULE = /^([A-Za-z][\w-]*)(?:\(([^()\n]*)\))?$/;
const WRITE_TOOLS: readonly string[] = ['Edit', 'Write', 'MultiEdit', 'NotebookEdit'];
const WRITE_KINDS: readonly ToolKind[] = ['edit', 'delete', 'move'];
/** what separates the commands of a compound one (`;`, `&`, `&&`, `|`, `||`, `|&`, a new line): each must be allowed */
const SEPARATOR = /[;&|\n]/;
/** the characters of a plain word, outside quotes; anything else (expansions, redirections, groups, globs, escapes) is asked */
const PLAIN = /[\w@%+=:,./^~-]/;
/** what a double-quoted text may not hold: the shell expands it there */
const EXPANDED = /[$`\\!]/;

interface Rule { name: string; content?: string }

function parse(rule: string): Rule | null {
  const match = RULE.exec(rule.trim());
  if (!match) return null;
  return match[2] === undefined ? { name: match[1] } : { name: match[1], content: match[2].trim() };
}

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** `Bash(npm test *)`, `Bash(git push:*)` (a prefix, at a word's end) or `Bash(os-secret list)` (that command only). */
export function commandMatches(pattern: string, command: string): boolean {
  const prefix = pattern.endsWith(':*') ? pattern.slice(0, -2).trimEnd() : null;
  if (prefix !== null) return command === prefix || command.startsWith(`${prefix} `);
  const source = escapeRegExp(pattern).replace(/ \\\*$/, '(?: .*)?').replace(/\\\*/g, '.*');
  return new RegExp(`^${source}$`, 's').test(command);
}

/** Whether a rule without a command covers the call's tool: by name, by MCP server, or by kind for file tools. */
function toolMatches(rule: Rule, call: AskedCall): boolean {
  if (rule.name.startsWith('mcp__')) return call.tool === rule.name || call.tool.startsWith(`${rule.name}__`);
  if (WRITE_TOOLS.includes(rule.name)) return WRITE_TOOLS.includes(call.tool) || (!!call.kind && WRITE_KINDS.includes(call.kind));
  if (rule.name === 'Read') return call.tool === 'Read' || call.kind === 'read';
  return call.tool === rule.name;
}

/**
 * The simple commands of a command line, each as written, or null when it holds anything but plain words separated by
 * spaces, quoted texts the shell does not expand, and separators: then no rule can say what runs, and it is asked.
 */
export function simpleCommands(line: string): string[] | null {
  const commands: string[] = [];
  let current = '';
  const end = () => {
    const command = current.trim();
    current = '';
    if (!command) return true;
    commands.push(command);
    // an assignment first (VAR=value cmd) changes what the command does
    return !/^[^\s'"]*=/.test(command);
  };
  for (let index = 0; index < line.length; index++) {
    const char = line[index];
    if (char === "'" || char === '"') {
      const close = line.indexOf(char, index + 1);
      if (close < 0) return null;
      const quoted = line.slice(index, close + 1);
      if (char === '"' && EXPANDED.test(quoted)) return null;
      current += quoted;
      index = close;
    } else if (SEPARATOR.test(char)) {
      if (!end()) return null;
    } else if (char === ' ') {
      current += char;
    } else if (!PLAIN.test(char) || (char === '~' && !/\w$/.test(current))) {
      // a tilde starting a word is the home folder: only one after a name (HEAD~1) is plain
      return null;
    } else {
      current += char;
    }
  }
  return end() ? commands : null;
}

/** Whether the rules allow the call: a Bash command only when it is made of simple commands, each allowed. */
export function allowedByRules(rules: readonly string[], call: AskedCall): boolean {
  const parsed = rules.map(parse).filter((rule): rule is Rule => rule !== null);
  if (parsed.some((rule) => rule.content === undefined && toolMatches(rule, call))) return true;
  if (call.tool !== 'Bash' || !call.command) return false;
  const patterns = parsed.filter((rule) => rule.name === 'Bash' && rule.content).map((rule) => rule.content as string);
  const commands = simpleCommands(call.command);
  return !!commands?.length && commands.every((command) => patterns.some((pattern) => commandMatches(pattern, command)));
}
