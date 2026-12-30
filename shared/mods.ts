// Mods: small pages the user's agents write, each in a folder of OFFICE_DIR/mods (mod.json + index.html), shown by the
// page as floating windows. Here: what a mod is, and how its manifest is read. Pure, shared by the server and the page.
import { LANGUAGES, type Language } from './i18n.ts';
import { isAbsolutePath } from './paths.ts';
import { isSecretName } from './secrets.ts';
import { TEAM_ID } from './teams.ts';
import { TOOL_LOGOS } from './tool-logos.ts';
import { TRIGGER_ID } from './triggers.ts';

/** The pictures a mod may wear in the panel and on its window (drawn in src/command/Icons.tsx). */
export const MOD_ICONS = [
  'puzzle', 'chart', 'bars', 'coins', 'timer', 'list', 'bell', 'calendar', 'star', 'heart', 'bolt', 'globe', 'note', 'terminal', 'trophy', 'shield', 'message', 'hourglass',
  'pull-request', 'branch', 'merge', 'commit', 'code', 'bug', 'test', 'robot', 'workflow', 'webhook', 'server', 'database', 'cloud', 'cpu', 'package', 'rocket', 'plug', 'key', 'lock', 'wrench',
  'activity', 'gauge', 'trend', 'pie', 'target', 'table', 'layers', 'board', 'dashboard', 'search', 'eye', 'alert',
  'inbox', 'mail', 'send', 'tasks', 'ticket', 'flag', 'pin', 'tag', 'bookmark', 'clock', 'alarm', 'folder', 'file', 'book', 'link', 'briefcase', 'building', 'user', 'users',
  'bulb', 'brain', 'sparkles', 'palette', 'image', 'camera', 'video', 'music', 'headphones', 'mic', 'game', 'phone', 'monitor',
  'card', 'wallet', 'receipt', 'cart', 'store', 'gift',
  'home', 'sun', 'moon', 'fire', 'leaf', 'paw', 'coffee', 'food', 'fitness', 'school', 'car', 'plane', 'map', 'compass',
] as const;
export type ModIcon = (typeof MOD_ICONS)[number];

/** The size a window opens at and the sizes it may be given, in CSS pixels (its title bar aside). */
export const MOD_SIZE = { width: { min: 240, max: 1280, initial: 380 }, height: { min: 120, max: 900, initial: 320 } } as const;
export const MAX_MOD_NAME = 40;
export const MAX_MOD_DESCRIPTION = 120;
/** what the user asks a new mod to be */
export const MAX_MOD_REQUEST = 2000;
/** How often a mod's window refreshes it, in seconds (0: never by itself), as the settings offer it. */
export const MOD_REFRESH = [0, 60, 300, 900, 1800, 3600, 21600] as const;
export const MAX_MOD_ENV = 30;
/** the files outside its folder a mod may ask to read and change */
export const MAX_MOD_FILES = 10;
const MAX_MOD_FILE_PATH = 500;
/** what would make a path or a label read as something else than it is: control and text-direction characters */
const UNSHOWN = /[\p{Cc}\u061c\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/gu;
/** What a mod's page saves (the kit's OpenSpace.store): a name per value, a JSON value of this many bytes at most. */
export const MAX_MOD_STORE = 256 * 1024;
/** The https port `tailscale serve` gives the mods on the phone (server/src/devices/linked/tailscale.rs): <mod>.localhost only reaches the Mac itself. */
export const PHONE_MODS_PORT = 8443;

/** Where the page opens a mod: its own address on the Mac, the same path on the phone's mods port once opened through Tailscale (https). */
export function modPageUrl(url: string, page: { protocol: string; hostname: string }): string {
  if (page.protocol !== 'https:') return url;
  const address = new URL(url);
  return `https://${page.hostname}:${PHONE_MODS_PORT}${address.pathname}`;
}
/** what a mod's page puts in the launcher's field (the kit's OpenSpace.draftSession) */
export const MAX_SESSION_DRAFT = 4000;
/** The outside services a mod may work with once the user connected it (ModConnect.tsx), with keys given to the mod. */
export const MOD_SERVICES = ['jira', 'linear', 'sentry', 'github', 'gitlab'] as const;
export type ModService = (typeof MOD_SERVICES)[number];
/** The connection a mod reads a forge with: its command, not one of the Tools page. */
export const FORGE_COMMANDS = { github: 'gh', gitlab: 'glab' } as const;
type CommandForge = keyof typeof FORGE_COMMANDS;
export const isCommandForge = (service: string): service is CommandForge => Object.hasOwn(FORGE_COMMANDS, service);
/** The services a mod also reaches with a connection of the Tools page, no key to paste, and the name of that tool (shared/tools.ts). */
const SERVICE_TOOLS: Record<ModService, string> = { jira: 'atlassian', linear: 'linear', sentry: 'sentry', ...FORGE_COMMANDS };
export const toolOfMod = ({ connection }: { connection: ModService | null }) => (connection ? SERVICE_TOOLS[connection] : undefined);
/** The largest call a mod's page may make through the server (the kit's OpenSpace.call), in bytes of JSON. */
export const MAX_MOD_CALL = 128 * 1024;
/** the name its windows are told under once an agent acted through a mod (the kit's page then refreshes) */
export const MOD_ACTED = 'atrium-acted';
/** What names an operation of a service the server speaks to (server/mod-jira.ts), or a call waiting for its answer. */
export const isModCallName = (value: unknown): value is string => typeof value === 'string' && /^[\w-]{1,64}$/.test(value);
/** What the server answers a mod's call: what the operation gives, or why not (`disconnected`: nobody is connected, or the service refuses who asks). */
export type ModAnswer = { ok: true; value: unknown } | { ok: false; reason: 'disconnected' | 'failed'; message: string; /** a ticket's fields to fill before asking again */ fields?: readonly unknown[] };
export const isModStoreName =(value: unknown): value is string => typeof value === 'string' && /^[\w-]{1,64}$/.test(value);
export const MAX_MOD_ENV_LABEL = 80;

/** A mod's folder name: what names it everywhere (its address, its place on the screen). */
export const MAX_RAIL_MODS = 6;

export function parseRailMods(raw: unknown): string[] | null {
  return Array.isArray(raw) ? [...new Set(raw.filter(isModId))].slice(0, MAX_RAIL_MODS) : null;
}

export const isModId = (value: unknown): value is string => typeof value === 'string' && /^[a-z0-9][a-z0-9-]{0,39}$/.test(value);

export interface ModManifest {
  name: string;
  description: string;
  icon: ModIcon;
  /** shown instead of its icon: a shipped logo (TOOL_LOGOS) or a PNG of its folder, which ModInfo gives as a picture; null for none */
  logo: string | null;
  width: number;
  height: number;
  /** still being written by its agent: the window says so instead of showing a half-made page */
  draft: boolean;
  /** how often its window refreshes it, in seconds (one of MOD_REFRESH; 0: only when asked) */
  refresh: number;
  /** the variables its page needs (OpenSpace.env in the kit), which the user fills in its settings */
  env: ModEnvNeed[];
  /** the trigger its page may start (the kit's OpenSpace.runTrigger), the user confirming each time; null for none */
  trigger: string | null;
  /** the pipeline its page may launch on a task and follow (the kit's OpenSpace.launchPipeline), the user confirming each time; null for none */
  pipeline: string | null;
  /** the trigger its refresh button starts (instead of loading the page again), the page loading again once its run is over; null: the button only reloads */
  refreshTrigger: string | null;
  /** the mod of the catalogue it was installed from, and at which version; null for a mod of the user's own */
  catalog: ModOrigin | null;
  /** the service its page works with, which the user connects it to; null for none */
  connection: ModService | null;
  /** the files outside its folder its page asks to read and change (the kit's OpenSpace.files), by name; the user allows them first */
  files: ModFile[];
  /** made to be shown in the banner */
  banner?: true;
}

/** A file a mod asks for: the name its page calls it by, its path (absolute or from the home, "~/…") and what the mod says it is. */
export interface ModFile { name: string; path: string; label: string }
/** `ask`: the user has not answered for where it leads; `closed`: Snowkite never opens it to a mod; `missing`: its folder is not there yet. */
export type ModFileAccess = 'ask' | 'allowed' | 'denied' | 'closed' | 'missing';
/** Where a mod's file leads now (`real`, links followed: what the user is asked about) and what may be done with it. */
export interface ModFileState { name: string; real: string; state: ModFileAccess }

export interface ModOrigin { id: string; version: number }

/**
 * A mod Snowkite ships (public/mod-catalog/<id>: a page, and a mod.json whose name and description are given per
 * language): installed, it is a copy in the user's mods, which remembers where it came from.
 */
export interface CatalogMod extends Pick<ModManifest, 'icon' | 'width' | 'height' | 'refresh' | 'connection'> {
  id: string;
  /** goes up when its page changes: an installed copy of an older one may be updated */
  version: number;
  name: Record<Language, string>;
  description: Record<Language, string>;
  env: (Omit<ModEnvNeed, 'label'> & { label: Record<Language, string> })[];
}

/**
 * A variable a mod asks for: its name, and what it is for in the user's words. `url`: the page where it is made;
 * `example`: what one looks like; `plain`: not a secret (an address, an email), typed in clear.
 */
export interface ModEnvNeed { name: string; label: string; url?: string; example?: string; plain?: true }

export interface ModInfo extends ModManifest {
  id: string;
  /** its folder, where a session edits it */
  folder: string;
  /** where its page is served, the key that lets a page without a cookie in included */
  url: string;
  /** changes with its files: the window loads the page again */
  version: number;
  /** its data (the files of its data/ folder) changed since the user last had it open */
  unread: boolean;
  dataAt: number | null;
  /** when it was made or installed */
  addedAt: number;
  opened: boolean;
  /** the names of the variables the user gave it (their values stay on the server until its page asks) */
  envSet: string[];
  /** the connection of the Tools page the user gave it, by id; null: none, it works with its keys if it has them */
  uses: string | null;
  /** it has what its service asks for: a connection, or every variable */
  connected: boolean;
  /** one for each of its `files` */
  fileStates: ModFileState[];
  making?: ModMaking;
  madeIn?: number;
}

export interface ModMaking { request: string; at: number; written: boolean }

export const MOD_SORTS = ['recent', 'oldest', 'name'] as const;
export type ModSort = (typeof MOD_SORTS)[number];
export const isModSort = (value: unknown): value is ModSort => MOD_SORTS.includes(value as ModSort);
const NEW_FOR_MS = 24 * 60 * 60_000;
export const isNewMod = ({ addedAt }: Pick<ModInfo, 'addedAt'>, now: number) => now - addedAt < NEW_FOR_MS;

/** The mods in the order asked, but those just made or installed, which always come first, the latest before the others. */
export function sortedMods<T extends Pick<ModInfo, 'addedAt' | 'name'>>(mods: readonly T[], sort: ModSort, now: number): T[] {
  const latest = (a: T, b: T) => b.addedAt - a.addedAt;
  const order = { recent: latest, oldest: (a: T, b: T) => a.addedAt - b.addedAt, name: (a: T, b: T) => a.name.localeCompare(b.name) }[sort];
  return [...mods.filter((mod) => isNewMod(mod, now)).sort(latest), ...mods.filter((mod) => !isNewMod(mod, now)).sort(order)];
}

/** What the settings change in a mod: written in its mod.json, but `env`, kept by Snowkite (a value of '' keeps the one given before). */
/** `logo`: a shipped logo or a picture, null for none; left out, it stays as it is. */
export interface ModSettings { name: string; description: string; icon: ModIcon; logo?: string | null; refresh: number; refreshTrigger: string | null; env: { name: string; value: string }[] }

const within = (value: unknown, { min, max, initial }: { min: number; max: number; initial: number }) =>
  typeof value === 'number' && Number.isFinite(value) ? Math.round(Math.min(Math.max(value, min), max)) : initial;
const text = (value: unknown, max: number) => (typeof value === 'string' ? value.replace(/\s+/g, ' ').trim().slice(0, max) : '');

const asRecord = (value: unknown) => (value && typeof value === 'object' ? (value as Record<string, unknown>) : {});
const versionOf = (value: unknown) => (typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : null);

function originOf(raw: unknown): ModOrigin | null {
  const { id, version } = asRecord(raw);
  const known = versionOf(version);
  return isModId(id) && known ? { id, version: known } : null;
}

const MAX_MOD_ENV_EXAMPLE = 60;
const HTTPS_URL = /^https:\/\/[^\s"<>]{1,300}$/;

function envNeeds(raw: unknown): Record<string, unknown>[] {
  const needs = (Array.isArray(raw) ? raw : []).map(asRecord).filter((need) => typeof need.name === 'string' && isSecretName(need.name));
  return needs.filter((need, index) => needs.findIndex((each) => each.name === need.name) === index).slice(0, MAX_MOD_ENV);
}

function needOf(need: Record<string, unknown>): Omit<ModEnvNeed, 'label'> {
  const example = text(need.example, MAX_MOD_ENV_EXAMPLE);
  return {
    name: String(need.name), ...(typeof need.url === 'string' && HTTPS_URL.test(need.url) ? { url: need.url } : {}),
    ...(example ? { example } : {}), ...(need.plain === true ? { plain: true as const } : {}),
  };
}

const LOGO_FILE = /^(?:[\w-][\w.-]*\/)*[\w-][\w.-]*\.png$/i;
export const isShippedLogo = (value: unknown): value is string => typeof value === 'string' && Object.hasOwn(TOOL_LOGOS, value);
export const isLogoFile = (value: unknown): value is string => typeof value === 'string' && value.length <= 200 && LOGO_FILE.test(value);

const triggerId = (value: unknown) => (typeof value === 'string' && TRIGGER_ID.test(value) ? value : null);

function filesOf(raw: unknown): ModFile[] {
  const files = new Map<string, ModFile>();
  for (const { name, path, label } of (Array.isArray(raw) ? raw : []).map(asRecord)) {
    if (!isModStoreName(name) || files.has(name) || typeof path !== 'string') continue;
    if (path.length > MAX_MOD_FILE_PATH || path.search(UNSHOWN) >= 0 || !(path.startsWith('~/') || isAbsolutePath(path))) continue;
    files.set(name, { name, path, label: text(text(label, Infinity).replace(UNSHOWN, ''), MAX_MOD_ENV_LABEL) });
  }
  return [...files.values()].slice(0, MAX_MOD_FILES);
}

/** A manifest as written in mod.json, whatever is missing or wrong replaced: a mod half written still shows. */
export function readManifest(raw: unknown, id: string): ModManifest {
  const given = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {};
  return {
    name: text(given.name, MAX_MOD_NAME) || id,
    description: text(given.description, MAX_MOD_DESCRIPTION),
    icon: MOD_ICONS.find((icon) => icon === given.icon) ?? 'puzzle',
    logo: isShippedLogo(given.logo) || isLogoFile(given.logo) ? given.logo : null,
    width: within(given.width, MOD_SIZE.width),
    height: within(given.height, MOD_SIZE.height),
    draft: given.draft === true,
    refresh: MOD_REFRESH.find((each) => each === given.refresh) ?? 0,
    env: envNeeds(given.env).map((need) => ({ ...needOf(need), label: text(need.label, MAX_MOD_ENV_LABEL) })),
    trigger: triggerId(given.trigger),
    pipeline: typeof given.pipeline === 'string' && TEAM_ID.test(given.pipeline) ? given.pipeline : null,
    refreshTrigger: triggerId(given.refreshTrigger),
    catalog: originOf(given.catalog),
    connection: MOD_SERVICES.find((service) => service === given.connection) ?? null,
    files: filesOf(given.files),
    ...(given.banner === true ? { banner: true } : {}),
  };
}

/** A mod of the catalogue as its mod.json describes it; null when it lacks a version or its name in a language. */
export function readCatalogMod(raw: unknown, id: string): CatalogMod | null {
  const given = asRecord(raw);
  const version = versionOf(given.version);
  const names = asRecord(given.name), descriptions = asRecord(given.description);
  const name = Object.fromEntries(LANGUAGES.map((language) => [language, text(names[language], MAX_MOD_NAME)])) as Record<Language, string>;
  const description = Object.fromEntries(LANGUAGES.map((language) => [language, text(descriptions[language], MAX_MOD_DESCRIPTION)])) as Record<Language, string>;
  if (!isModId(id) || !version || LANGUAGES.some((language) => !name[language])) return null;
  const { icon, width, height, refresh, connection } = readManifest(given, id);
  const env = envNeeds(given.env).map((need) => {
    const labels = asRecord(need.label);
    return { ...needOf(need), label: Object.fromEntries(LANGUAGES.map((language) => [language, text(labels[language], MAX_MOD_ENV_LABEL)])) as Record<Language, string> };
  });
  return { id, version, icon, width, height, refresh, connection, name, description, env };
}

/** The mod installed from an entry of the catalogue, if any. */
export const installedFrom = <Mod extends Pick<ModManifest, 'catalog'>>(mods: readonly Mod[], entry: CatalogMod) =>
  mods.find((mod) => mod.catalog?.id === entry.id);

/** The folder name of a new mod asked for with `request`: its first words, free among `taken`. */
export function modIdFor(request: string, taken: ReadonlySet<string>): string {
  const words = request.normalize('NFD').replace(/[̀-ͯ]/g, '').toLowerCase().match(/[a-z0-9]+/g) ?? [];
  const stem = words.filter((word) => word.length > 2).slice(0, 3).join('-').slice(0, 30).replace(/-+$/, '') || 'mod';
  let id = stem;
  for (let copy = 2; taken.has(id); copy++) id = `${stem}-${copy}`;
  return id;
}

/** The files of a mod's folder that are its data: a change there is news for the user, a change elsewhere is its code. */
export const MOD_DATA_FOLDER = 'data';
export const hasNewData = (dataChangedAt: number | null, seenAt: number | undefined) => dataChangedAt !== null && dataChangedAt > (seenAt ?? 0);

/** The mod shown in the banner: none while it is being written, nor once it is deleted. */
export const bannerModOf = <Mod extends Pick<ModInfo, 'id' | 'draft'>>(mods: readonly Mod[] | null | undefined, id: string | undefined) =>
  (id ? mods?.find((mod) => mod.id === id && !mod.draft) : undefined);
