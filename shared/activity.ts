// What the session thread shows of a tool call or a permission request (a path, a command, a query),
// plus the first names given to sub-agents and small text helpers.
import { FIND_OPERATIONS, KEEP_SIGNED_IN_TOOL, MCP_SERVER_NAME, READ_OPERATION, RUN_OPERATION, SWITCH_BROWSER_TOOL } from './triggers.ts';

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

const OPERATION_PREFIX = `mcp__${MCP_SERVER_NAME}__`;
/** The open-space tools that run another of its operations by name (server/mcp.ts): what runs is in their input, not in their name. */
const isRunner = (tool: string) => tool === `${OPERATION_PREFIX}${RUN_OPERATION}` || tool === `${OPERATION_PREFIX}${READ_OPERATION}`;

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
  if (isRunner(tool) && typeof i.name === 'string' && i.name.trim()) return cut(i.name.replace(/[_-]+/g, ' '), 80);
  if (tool === `${OPERATION_PREFIX}${FIND_OPERATIONS}`) {
    const wanted = Array.isArray(i.names) ? i.names.filter((each): each is string => typeof each === 'string').join(', ') : '';
    return cut(wanted || i.query, 80) || mcpAction(tool);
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
const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

/** What a permission request is about, in full: the command, the path, the URL, or the tool input. */
export function permissionDetail(tool: string, input: Record<string, unknown> | undefined, folder: string): string {
  const i = input ?? {};
  if (tool === 'Bash') return readableCommand(i.command, folder);
  if (tool === 'Write' || tool === 'Edit' || tool === 'MultiEdit' || tool === 'NotebookEdit') return String(i.file_path ?? i.notebook_path ?? '');
  if (tool === 'WebFetch') return String(i.url ?? '');
  if (tool === SWITCH_BROWSER_TOOL) return `→ ${i.browser === 'shared' ? 'Shared Browser' : 'Chrome'}${typeof i.reason === 'string' && i.reason.trim() ? ` · ${cut(i.reason.trim(), DETAIL_MAX)}` : ''}`;
  if (tool === KEEP_SIGNED_IN_TOOL) return `${String(i.site ?? '')}${typeof i.reason === 'string' && i.reason.trim() ? ` · ${cut(i.reason.trim(), DETAIL_MAX)}` : ''}`;
  // the operation first, then its arguments alone: what the user approves is what runs, not a wrapper around it
  if (isRunner(tool)) {
    const { name, arguments: given } = i;
    const shown = (typeof name === 'string' ? name : '') + (given === undefined || (isRecord(given) && !Object.keys(given).length) ? '' : `\n${relToFolder(JSON.stringify(given, null, 2), folder)}`);
    return shown.length > DETAIL_MAX ? `${shown.slice(0, DETAIL_MAX - 1)}…` : shown;
  }
  const detail = relToFolder(JSON.stringify(i, null, 2), folder);
  return detail.length > DETAIL_MAX ? `${detail.slice(0, DETAIL_MAX - 1)}…` : detail;
}

/**
 * A background sub-agent's report, as Claude Code hands it back to its session: a message "from" the sub-agent that
 * repeats the report its task notification already carried (checked with 2.1.302). It belongs in the sub-agent's tab,
 * not in the conversation as a message from another session.
 */
export const isSubagentHandback = (text: string) => text.trimStart().startsWith('[Subagent hand-back]');
