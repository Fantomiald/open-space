import { isFullPath } from './paths.ts';
import { isWorkerCli, type Provider } from './providers.ts';
import { isMinutes } from './scripts.ts';

export const SEND_KEYS = ['enter', 'mod'] as const;
export type SendKey = (typeof SEND_KEYS)[number];
export const THREAD_SIZES = ['small', 'medium', 'large', 'larger'] as const;
export type ThreadSize = (typeof THREAD_SIZES)[number];
export const THREAD_WIDTHS = ['narrow', 'medium', 'full'] as const;
export type ThreadWidth = (typeof THREAD_WIDTHS)[number];
export const BANNERS = ['aquarium', 'train', 'kite'] as const;
export type Banner = (typeof BANNERS)[number];
export const BANNER_PLACES = ['bottom', 'top'] as const;
export type BannerPlace = (typeof BANNER_PLACES)[number];
export const APP_ICONS = ['dark', 'light', 'graphite', 'midnight', 'ember'] as const;
export type AppIcon = (typeof APP_ICONS)[number];
/** When the notch opens by itself: for what an agent asks, or for its end as well. */
export const NOTCH_OPENS = ['never', 'asks', 'all'] as const;
export type NotchOpens = (typeof NOTCH_OPENS)[number];
export const NOTCH_SIZES = ['small', 'medium', 'large'] as const;
export type NotchSize = (typeof NOTCH_SIZES)[number];
export const GIT_MODELS = ['haiku', 'sonnet', 'opus'] as const;
export type GitModel = (typeof GIT_MODELS)[number];
/** Days without activity after which a finished worktree goes (0: never). */
export const CLEAN_WORKTREES_DAYS = [0, 7, 14, 30] as const;

/**
 * The settings of a repository: its commands, and what its new sessions start on (left out: as any other). `check`: what
 * the queue runs before it merges a branch, stopped after `checkMinutes` (left out: 20).
 */
export interface ProjectScripts { setup: string; archive: string; commands?: string; check?: string; checkMinutes?: number; provider?: Provider; model?: string; permissionMode?: (typeof PROJECT_MODES)[number]; isolate?: boolean }

export interface AppPreferences {
  /** what the user is told of, by a sound, a notification of the computer or of a phone */
  notifyAsks: boolean;
  notifyDone: boolean;
  notifyErrors: boolean;
  /** the computer does not go to sleep on its own while a session works */
  keepAwake: boolean;
  /** nor with the lid closed: a Mac only, once the user typed their password (server/lid.ts) */
  lidAwake: boolean;
  /** the desktop app asks before quitting while a session works */
  confirmQuit: boolean;
  /** the desktop app keeps the agents at hand above the other apps, in the notch of a Mac or as a pill */
  notch: boolean;
  notchOpens: NotchOpens;
  notchSize: NotchSize;
  /** the desktop app looks for new versions and downloads them on its own */
  autoUpdate: boolean;
  sendKey: SendKey;
  threadSize: ThreadSize;
  threadWidth: ThreadWidth;
  banner: Banner;
  bannerPlace: BannerPlace;
  /** the icon of the Mac app in the Dock, while it runs */
  appIcon: AppIcon;
  /** the Claude model that writes commit messages and pull requests */
  gitModel: GitModel;
  gitDraft: boolean;
  /** what the branches Snowkite makes start with ('' : nothing) */
  branchPrefix: string;
  /** the folder that holds the worktrees, one subfolder per repository ('' : <repo>/.claude/worktrees) */
  worktreesFolder: string;
  cleanWorktreesDays: number;
  /** the caches closed sessions leave (node_modules, build output) are emptied after a day without use */
  cleanCaches: boolean;
  /** the user's commands for each repository, by the path of its main checkout; never a device's nor a session's to change */
  projectScripts: Record<string, ProjectScripts>;
}

export const DEFAULT_BRANCH_PREFIX = 'os/';
export const DEFAULT_APP_PREFERENCES: AppPreferences = {
  notifyAsks: true, notifyDone: true, notifyErrors: true, keepAwake: true, lidAwake: false, confirmQuit: true, notch: true, notchOpens: 'asks', notchSize: 'medium', autoUpdate: true,
  sendKey: 'enter', threadSize: 'medium', threadWidth: 'full', banner: 'aquarium', bannerPlace: 'bottom', appIcon: 'dark',
  gitModel: 'haiku', gitDraft: false, branchPrefix: DEFAULT_BRANCH_PREFIX, worktreesFolder: '', cleanWorktreesDays: 7, cleanCaches: true, projectScripts: {},
};

const SWITCHES = ['notifyAsks', 'notifyDone', 'notifyErrors', 'keepAwake', 'lidAwake', 'confirmQuit', 'notch', 'autoUpdate', 'gitDraft', 'cleanCaches'] as const;

export const MAX_BRANCH_PREFIX = 40;
/** A prefix git takes in a branch name: words joined by "/", "-", "_" or ".", never "..", ".lock" nor a leading "-". */
export const isBranchPrefix = (prefix: string): boolean => prefix === ''
  || (prefix.length <= MAX_BRANCH_PREFIX && /^\w[\w-]*(?:[./][\w-]+)*[/-]?$/.test(prefix) && !/\.lock(?:\/|$)/i.test(prefix) && !prefix.split('/').some((part) => part.startsWith('-')));

const MAX_FOLDER = 1000;
/** '' or a full path that is a folder of its own: never a disk's root nor the home folder, which would open them whole to the sessions. */
export const isWorktreesFolder = (folder: string): boolean => {
  const typed = folder.trim();
  if (!typed) return true;
  const parts = typed.split(/[\\/]+/).filter(Boolean);
  return typed.length <= MAX_FOLDER && isFullPath(typed) && !parts.includes('..') && !parts.includes('.') && parts.length >= 2;
};

export const MAX_SCRIPT = 2000;
export const MAX_PROJECT_SCRIPTS = 50;
const MAX_MODEL = 100;
export const PROJECT_MODES = ['plan', 'manual', 'acceptEdits', 'auto'] as const;

const text = (value: unknown, max: number) => (typeof value === 'string' ? value.replaceAll('\0', '').slice(0, max) : '');
const record = (value: unknown): Record<string, unknown> | null => (value && typeof value === 'object' && !Array.isArray(value) ? value as Record<string, unknown> : null);

export function parseProjectScripts(raw: unknown): Record<string, ProjectScripts> | undefined {
  const projects = record(raw);
  if (!projects) return undefined;
  return Object.fromEntries(Object.entries(projects).flatMap(([root, value]) => {
    const scripts = record(value);
    if (!scripts || !isFullPath(root) || root.length > MAX_FOLDER) return [];
    const commands = text(scripts.commands, MAX_SCRIPT), check = text(scripts.check, MAX_SCRIPT), model = text(scripts.model, MAX_MODEL).trim();
    const provider = scripts.provider === 'claude' || isWorkerCli(scripts.provider) ? scripts.provider : undefined;
    const permissionMode = PROJECT_MODES.find((mode) => mode === scripts.permissionMode);
    return [[root, {
      setup: text(scripts.setup, MAX_SCRIPT), archive: text(scripts.archive, MAX_SCRIPT), ...(commands && { commands }),
      ...(check && { check }), ...(isMinutes(scripts.checkMinutes) && { checkMinutes: scripts.checkMinutes }),
      ...(provider && { provider }), ...(model && { model }), ...(permissionMode && { permissionMode }), ...(typeof scripts.isolate === 'boolean' && { isolate: scripts.isolate }),
    }]];
  }).slice(0, MAX_PROJECT_SCRIPTS));
}

/** What is valid in untrusted JSON, the rest left out. */
export function parseAppPreferences(raw: Record<string, unknown>): Partial<AppPreferences> {
  const found: Partial<AppPreferences> = {};
  for (const key of SWITCHES) if (typeof raw[key] === 'boolean') found[key] = raw[key];
  const pick = <T,>(options: readonly T[], value: unknown) => options.find((option) => option === value);
  const sendKey = pick(SEND_KEYS, raw.sendKey), threadSize = pick(THREAD_SIZES, raw.threadSize), threadWidth = pick(THREAD_WIDTHS, raw.threadWidth);
  const banner = pick(BANNERS, raw.banner), bannerPlace = pick(BANNER_PLACES, raw.bannerPlace), appIcon = pick(APP_ICONS, raw.appIcon);
  const notchOpens = pick(NOTCH_OPENS, raw.notchOpens), notchSize = pick(NOTCH_SIZES, raw.notchSize);
  const gitModel = pick(GIT_MODELS, raw.gitModel), days = pick<number>(CLEAN_WORKTREES_DAYS, raw.cleanWorktreesDays);
  if (sendKey) found.sendKey = sendKey;
  if (threadSize) found.threadSize = threadSize;
  if (threadWidth) found.threadWidth = threadWidth;
  if (banner) found.banner = banner;
  if (bannerPlace) found.bannerPlace = bannerPlace;
  if (appIcon) found.appIcon = appIcon;
  if (notchOpens) found.notchOpens = notchOpens;
  if (notchSize) found.notchSize = notchSize;
  if (gitModel) found.gitModel = gitModel;
  if (days !== undefined) found.cleanWorktreesDays = days;
  if (typeof raw.branchPrefix === 'string' && isBranchPrefix(raw.branchPrefix)) found.branchPrefix = raw.branchPrefix;
  if (typeof raw.worktreesFolder === 'string' && isWorktreesFolder(raw.worktreesFolder)) found.worktreesFolder = raw.worktreesFolder.trim();
  const projectScripts = parseProjectScripts(raw.projectScripts);
  if (projectScripts) found.projectScripts = projectScripts;
  return found;
}

/** Whether the user wants to hear of an event of a session. */
export function wantsNews(kind: 'permission' | 'question' | 'finished' | 'error', preferences: Pick<AppPreferences, 'notifyAsks' | 'notifyDone' | 'notifyErrors'>): boolean {
  return kind === 'error' ? preferences.notifyErrors : kind === 'finished' ? preferences.notifyDone : preferences.notifyAsks;
}
