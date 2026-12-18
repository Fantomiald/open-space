// Which permission requests of an ACP agent a session's rules let through without asking the user (its allowedTools and
// the open-space tools every session or run uses), read the way Claude Code reads --allowedTools. Anything not matched
// is asked as usual: a rule this reader does not understand allows nothing.
import type { ToolKind } from '@agentclientprotocol/sdk';

/** A request as Open Space names it: Claude's tool name (Bash, Edit, Read, mcp__server__tool…), the agent's kind, its command unwrapped. */
export interface AskedCall { tool: string; kind?: ToolKind | null; command?: string }

const RULE = /^([A-Za-z][\w-]*)(?:\(([^()\n]*)\))?$/;
const WRITE_TOOLS: readonly string[] = ['Edit', 'Write', 'MultiEdit', 'NotebookEdit'];
const WRITE_KINDS: readonly ToolKind[] = ['edit', 'delete', 'move'];
/** what a command may not hold to be allowed by a rule: another command inside it, or a redirection that writes or reads a file */
const UNSAFE = /[`<>]|\$\(/;
/** what separates the commands of a compound one: each must be allowed */
const SEPARATORS = /&&|\|\||[;|\n]/;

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

/** Whether the rules allow the call: a Bash command only when each command of it is allowed and it redirects nothing. */
export function allowedByRules(rules: readonly string[], call: AskedCall): boolean {
  const parsed = rules.map(parse).filter((rule): rule is Rule => rule !== null);
  if (parsed.some((rule) => rule.content === undefined && toolMatches(rule, call))) return true;
  if (call.tool !== 'Bash' || !call.command || UNSAFE.test(call.command)) return false;
  const patterns = parsed.filter((rule) => rule.name === 'Bash' && rule.content).map((rule) => rule.content as string);
  const parts = call.command.split(SEPARATORS).map((part) => part.trim()).filter(Boolean);
  return parts.length > 0 && parts.every((part) => patterns.some((pattern) => commandMatches(pattern, part)));
}
