export const TERMINALS = ['cmd', 'powershell', 'git-bash'] as const;
export type TerminalKind = (typeof TERMINALS)[number];
export interface TerminalChoice { id: TerminalKind; name: string; path: string }

export const EDITORS = ['vscode', 'cursor', 'zed'] as const;
export type EditorKind = (typeof EDITORS)[number];
export interface EditorChoice { id: EditorKind; name: string }

/** Where a session's folder opens (the session menu's Open in…): the file manager, or a code editor found on this computer. */
export const OPEN_TARGETS = ['folder', ...EDITORS] as const;
export type OpenTarget = (typeof OPEN_TARGETS)[number];
/** A file to open in an editor: `path` from `root`, a repository the session works in, else from the session's folder. */
export interface OpenedFile { root?: string; path: string; line?: number }

/** Where the room and the shortcut open a terminal: a window of the computer (the default), or tabs inside Snowkite. */
export const TERMINAL_MODES = ['external', 'internal'] as const;
export type TerminalMode = (typeof TERMINAL_MODES)[number];

/** How a shell's command line reads: its separator between commands and its line continuation (cmd: & and ^, PowerShell: ; and `, the others: ; and \). */
export type ShellFamily = 'cmd' | 'powershell' | 'posix';

/**
 * One shell of the integrated terminal, a tab in its session's panel; `exitCode` once its shell has ended. `shell`: its
 * family, for what the page pastes into it (absent from an older server).
 */
export interface TerminalTab { id: string; sessionId: string; title: string; exitCode?: number; shell?: ShellFamily; /** the project's command it runs, by its name */ run?: string }

/** A command a project offers to run in a terminal tab. */
export interface ProjectCommand { name: string; command: string }

/** A server a session's own programs listen with. */
export interface DevServer { sessionId: string; port: number; name: string; /** the background task that runs it, when it is one */ taskId?: string }

/** At most this much text per `terminalInput` (a paste bigger than this is cut by the page). */
export const MAX_TERMINAL_INPUT = 65_536;
