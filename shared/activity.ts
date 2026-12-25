// What the session thread shows of a tool call or a permission request (a path, a command, a query),
// plus the first names given to sub-agents and small text helpers.
import { CONNECT_TOOL_TOOL, KEEP_SIGNED_IN_TOOL, SWITCH_BROWSER_TOOL, USE_MAC_APPS_TOOL, WITH_APPROVAL_TOOL } from './triggers.ts';

const FORMER_SUBAGENT_NAME = /^(Bob|Lulu|Gaston|Nina|Momo|Kiki|Fifi|Riri|Loulou|Zazie|Titi|Coco|Renfort \d+|Helper \d+)$/;

export const subagentName = ({ name, task }: { name: string; task: string }) => (!name || FORMER_SUBAGENT_NAME.test(name) ? task : name);

export const cut = (s: unknown, n = 60) => {
  const t = String(s ?? '').replace(/\s+/g, ' ').trim();
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};
/** Like `cut`, but keeps the end of the text (where a message usually lands: the conclusion, the question). */
export const tail = (s: unknown, n = 60) => {
  const t = String(s ?? '').replace(/\s+/g, ' ').trim();
  return t.length > n ? `…${t.slice(t.length - n + 1)}` : t;
};

export const fromSentence = (text: string) => {
  if (!text.startsWith('…')) return text;
  const boundary = /[.!?:]\s+(?=\S)/.exec(text);
  return boundary ? text.slice(boundary.index + boundary[0].length) : text;
};

/** The action part of an MCP tool name: mcp__claude_ai_Gmail__search_threads -> "search threads" */
const mcpAction = (tool: string) => (tool.split('__')[2] ?? '').replace(/[_-]+/g, ' ');

/** The detail of a tool call shown in the thread. Never throws on odd input. `within`: the word for "in" (a Grep path). */
export function actDetail(tool: string, input: Record<string, unknown> | undefined, within = 'dans'): string {
  const i = input ?? {};
  switch (tool) {
    case 'WebSearch': case 'ToolSearch': return String(i.query ?? '');
    case 'WebFetch': return String(i.url ?? '');
    case 'Read': case 'Write': case 'Edit': case 'MultiEdit': return String(i.file_path ?? '');
    case 'NotebookEdit': return String(i.notebook_path ?? '');
    case 'Glob': return String(i.pattern ?? '');
    case 'Grep': return `${i.pattern ?? ''}${i.path ? ` ${within} ${i.path}` : ''}`;
    case 'LS': return String(i.path ?? '');
    case 'Bash': return String(i.command ?? '');
    case 'Skill': return String(i.args ?? '');
  }
  return tool.startsWith('mcp__') ? mcpAction(tool) : '';
}

/** Replaces the session folder path with "." wherever it appears in full. */
export function relToFolder(text: string, folder: string): string {
  if (!folder) return text;
  const esc = folder.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return text.replace(new RegExp(`${esc}(?=$|[/"'\\s])`, 'g'), '.').replace(/(^|[\s"'])\.\//g, '$1');
}

/**
 * The command made easier to read: the session folder becomes "." and a leading `cd <folder> &&` is dropped. Runs of
 * blank lines and of spaces are squeezed, so that nothing hides below them in a permission prompt.
 */
export function readableCommand(cmd: unknown, folder: string): string {
  return relToFolder(String(cmd ?? ''), folder).trim().replace(/^cd\s+(?:"\."|'\.'|\.)\s*&&\s*/, '')
    .replace(/\n[ \t]*(?:\n[ \t]*)+\n/g, '\n\n').replace(/[ \t]{20,}/g, ' ');
}

const DETAIL_MAX = 1500;
const shortened = (detail: string, max: number) => (detail.length > max ? `${detail.slice(0, max - 1)}…` : detail);

const reasonGiven = (reason: unknown, asAsked: boolean) => {
  if (typeof reason !== 'string' || !reason.trim()) return '';
  return ` · ${asAsked ? reason : cut(reason.trim(), DETAIL_MAX)}`;
};

/** The tool a with_approval call asks to run, and what it is given. */
function approvedCall(i: Record<string, unknown>, within: string): string {
  const args = i.arguments && typeof i.arguments === 'object' ? i.arguments as Record<string, unknown> : {};
  const given = Object.fromEntries(Object.entries(args).filter(([key]) => key !== 'id'));
  return [`${String(i.tool ?? '')} → ${String(i.name ?? '')}`, ...(Object.keys(given).length ? [relToFolder(JSON.stringify(given, null, 2), within)] : [])].join('\n');
}

/**
 * What a permission request is about: the command, the path, the URL, or the tool input, made short and easy to read.
 * `asAsked`: nothing rewritten nor cut, for an answer given where this text is all that is seen.
 */
export function permissionDetail(tool: string, input: Record<string, unknown> | undefined, folder: string, asAsked = false): string {
  const i = input ?? {};
  const max = asAsked ? Infinity : DETAIL_MAX;
  // no folder: relToFolder leaves the text as it is
  const within = asAsked ? '' : folder;
  if (tool === 'Bash') return asAsked ? String(i.command ?? '') : readableCommand(i.command, folder);
  if (tool === 'Write' || tool === 'Edit' || tool === 'MultiEdit' || tool === 'NotebookEdit') return String(i.file_path ?? i.notebook_path ?? '');
  if (tool === 'WebFetch') return String(i.url ?? '');
  if (tool === SWITCH_BROWSER_TOOL) return `→ ${i.browser === 'shared' ? 'Shared Browser' : 'Chrome'}${reasonGiven(i.reason, asAsked)}`;
  if (tool === KEEP_SIGNED_IN_TOOL) return `${String(i.site ?? '')}${reasonGiven(i.reason, asAsked)}`;
  if (tool === CONNECT_TOOL_TOOL) return `${String(i.tool ?? '')}${reasonGiven(i.reason, asAsked)}`;
  if (tool === USE_MAC_APPS_TOOL) return typeof i.reason !== 'string' ? '' : asAsked ? i.reason : cut(i.reason.trim(), DETAIL_MAX);
  if (tool === WITH_APPROVAL_TOOL) return shortened(approvedCall(i, within), max);
  return shortened(relToFolder(JSON.stringify(i, null, 2), within), max);
}

/**
 * A background sub-agent's report, as Claude Code hands it back to its session: a message "from" the sub-agent that
 * repeats the report its task notification already carried (checked with 2.1.302). It belongs in the sub-agent's tab,
 * not in the conversation as a message from another session.
 */
export const isSubagentHandback = (text: string) => text.trimStart().startsWith('[Subagent hand-back]');
