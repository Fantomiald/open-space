// Words and tones for session states. One place, so the design can restyle the tones without touching logic.
import type { BackgroundTask, PermissionMode, SessionInfo } from '../../shared/protocol.ts';
import { CONNECT_TOOL_TOOL, KEEP_SIGNED_IN_TOOL, SWITCH_BROWSER_TOOL, USE_MAC_APPS_TOOL, WITH_APPROVAL_TOOL } from '../../shared/triggers.ts';
import { t } from '../i18n/index.ts';
import { clockTime, resetLabel } from '../lib/format.ts';
import { displayName, type AttentionKind, isPaused, isWorking } from './queue.ts';

/** Drives the colour of badges and cards (see --tone-* in design/tokens.css). */
export type Tone = 'permission' | 'reply' | 'work' | 'error' | 'idle';

/** `kind` is the session's attention kind (see queue.ts): a finished turn only stands out until the user has seen it. */
export function toneOf(session: SessionInfo, kind: AttentionKind | null): Tone {
  switch (session.state) {
    case 'perm': return 'permission';
    case 'wait': return isPaused(session) ? 'idle' : isWorking(session) ? 'work' : session.turnFailed ? 'error' : kind === 'finished' ? 'reply' : 'idle';
    case 'work': case 'starting': return 'work';
    case 'error': return 'error';
    default: return 'idle';
  }
}

/** What a session left running on its own, which stops with its process ("1 shell en fond"); empty when nothing. */
export function backgroundWork(session: SessionInfo): string[] {
  const words = t.session.status;
  return [
    session.subagents.length ? words.subagents(session.subagents.length) : '',
    session.background ? backgroundLabel(session.background) : '',
    session.scheduled ? words.scheduled(session.scheduled) : '',
  ].filter(Boolean);
}

/** What runs in the background, worded as Claude Code's footer does: "2 shells", "1 monitor", tasks when the kinds mix. */
export function backgroundLabel(tasks: readonly BackgroundTask[]): string {
  const words = t.session.background;
  const kinds = new Set(tasks.map((task) => task.kind));
  if (kinds.size === 1 && kinds.has('shell')) return words.shells(tasks.length);
  if (kinds.size === 1 && kinds.has('monitor')) return words.monitors(tasks.length);
  return words.tasks(tasks.length);
}

/**
 * Until when the usage limit pauses a session: the time alone today ("en pause jusqu’à 19:00"), with its day otherwise.
 */
export function pauseTime(until: number, now: Date): string {
  const date = new Date(until);
  return date.toDateString() === now.toDateString() ? clockTime(date) : resetLabel(until, now);
}

export const pauseLabel = (until: number, now: Date): string => t.session.status.pausedUntil(pauseTime(until, now));

/** The models offered for a session: the alias Claude Code takes, and its name ('' : Claude Code's default). */
export const models = (): readonly (readonly [string, string])[] => [
  ['opus', 'Opus'], ['sonnet', 'Sonnet'], ['haiku', 'Haiku'], ['fable', 'Fable'], ['', t.session.models.default],
];

/** A permission mode in a word or two (`short`, for a chip), or in a sentence. */
export const modeLabel = (mode: PermissionMode, length: 'short' | 'long' = 'long') => t.session.modes[length][mode];

export function stateLabel(session: SessionInfo, kind: AttentionKind | null): string {
  const words = t.session.states;
  if (session.state === 'wait' && session.turnFailed && !isWorking(session)) return words.failed;
  if (kind) return words.attention[kind];
  if (session.compacting) return words.compacting[session.compacting];
  if (isPaused(session)) return words.paused;
  switch (session.state) {
    case 'starting': return words.starting;
    case 'work': return words.work;
    case 'wait': return isWorking(session) ? words.work : words.wait;
    case 'closed': return words.closed;
    case 'done': return words.done;
    case 'error': return words.error;
    default: return session.state;
  }
}

/** A state in the words of the session list, for what speaks for several sessions at once. */
export function statusLabel(status: AttentionKind | 'working' | 'compacting'): string {
  const words = t.session.states;
  if (status === 'working') return words.work;
  return status === 'compacting' ? words.compacting.manual : words.attention[status];
}

/**
 * How full a session's context is, as its meter shows it: calm, filling (half the window, or 200k tokens in a very large
 * one: answers get less sharp in a long context, and every message reads it all again, which eats the usage limits),
 * nearly full (three quarters). Null before the first answer told it.
 */
export function contextLevel(context: SessionInfo['context']): 'calm' | 'rising' | 'high' | null {
  if (!context?.max) return null;
  const share = context.used / context.max;
  if (share >= 0.75) return 'high';
  return share >= 0.5 || context.used >= 200_000 ? 'rising' : 'calm';
}

/** True when the session can still receive a message that makes it work (all of them can: a stopped one is resumed). */
export const isRunning = (session: SessionInfo) => session.state === 'starting' || session.state === 'work' || session.state === 'perm';

/** A permission's title: the tool's name, in words for Snowkite's own (switch_browser, keep_signed_in). */
export function permissionTitle(tool: string): string {
  const words = t.composer.permission;
  switch (tool) {
    case SWITCH_BROWSER_TOOL: return words.switchBrowser;
    case KEEP_SIGNED_IN_TOOL: return words.keepSignedIn;
    case WITH_APPROVAL_TOOL: return words.withApproval;
    case USE_MAC_APPS_TOOL: return words.useMacApps;
    case CONNECT_TOOL_TOOL: return words.connectTool;
    default: return tool;
  }
}

/** What a request wants, said above it: a command is not called by the name of its tool. */
export const requestTitle = (tool: string): string => (tool === 'Bash' ? t.session.list.wantsToRunThis : permissionTitle(tool));

/** What the user has to do for a session, as a to-do line ("Répondre à Lina", "Autoriser Bash pour Iris"). */
export function todoLabel(session: SessionInfo, kind: AttentionKind): string {
  switch (kind) {
    case 'permission': return session.permissions[0]?.tool === SWITCH_BROWSER_TOOL ? t.session.todo.switchBrowser(displayName(session)) : t.session.todo.allow(session.permissions[0] && permissionTitle(session.permissions[0].tool), displayName(session));
    case 'question': return t.session.todo.answer(displayName(session));
    case 'finished': return t.session.todo.read(displayName(session));
    case 'error': return t.session.todo.error(displayName(session));
  }
}
