// The user's settings, kept in OFFICE_DIR/settings.json: chosen at the first start (the onboarding, see `onboarded`)
// and changed later in the page. Before the onboarding, the file only holds the notifications, or does not exist.
import { rename, writeFile } from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { keptSitesOf } from '../shared/browser.ts';
import { MAX_MAX_LIVE, MIN_MAX_LIVE } from '../shared/places.ts';
import { isLanguage } from '../shared/i18n.ts';
import { isAutomataFolder } from '../shared/automata.ts';
import { hooksAddressOf } from '../shared/triggers.ts';
import { NOTE_NAME } from '../shared/journal.ts';
import { MAX_CUSTOM_COMMAND } from '../shared/custom-command.ts';
import { DEFAULT_APP_PREFERENCES, parseAppPreferences } from '../shared/app-preferences.ts';
import { parseClaudeSettings } from '../shared/claude-settings.ts';
import { parseDashboards } from '../shared/dashboards.ts';
import { parseListSections } from '../shared/list-sections.ts';
import { isModSort, parseRailMods } from '../shared/mods.ts';
import { parseRailHidden, parseRailShortcuts } from '../shared/rail.ts';
import { parseSavedTags, TAG_FALLBACKS } from '../shared/tags.ts';
import { parseTagRules } from '../shared/tag-rules.ts';
import { isStyleId, parseSavedStyles, parseStyleOverrides } from '../shared/custom-style.ts';
import { CACHE_PREFERENCES } from '../shared/cache.ts';
import { parseShortcuts } from '../shared/shortcuts.ts';
import { isLogoPicture } from '../shared/tool-logos.ts';
import { isConnectionId, isServerName, NO_CONNECTION } from '../shared/tools.ts';
import { DEFAULT_DEVICE_PERMISSIONS, parseDevicePermissions } from '../shared/devices.ts';
import { DEFAULT_PUSH_DETAIL, isPushDetail } from '../shared/push.ts';
import { ACCOUNT_ID, ACCOUNTS_BROWSERS, CACHE_COST_LIMITS, CACHE_COST_STYLES, CACHE_LEADS, CACHE_TTL_CHOICES, DEFAULT_LAYOUT_PREFERENCES, DEFAULT_PERMISSION_MODE, EFFORTS, FORGES, GIT_STYLES, IDLE_COMPACT_MINUTES, IMAGE_AGENTS, ISOLATE_MODES, isPermissionMode, isWorkerCli, QUIET_TABS_DAYS, RUN_PERMISSION_MINUTES, SESSION_LAYOUTS, THREAD_FONTS, TIME_FORMATS, WINDOW_STYLES, DEFAULT_WORKER_PREFERENCES, workerKey, workerModelKey, type Preferences } from '../shared/protocol.ts';
import { type AddedAgent, BUILT_IN_CLIS, isAddedCli, providerOrder, type Relay } from '../shared/providers.ts';
import { MERGE_METHODS } from '../shared/git.ts';
import { asArray, isJson } from './json.ts';
import { readStoredJson } from './stored-file.ts';
import { expandHomePath, isFullPath } from '../shared/paths.ts';
import { isInside } from '../shared/worktrees.ts';
import { TERMINAL_MODES, TERMINALS, type TerminalKind, type TerminalMode } from '../shared/terminal.ts';

const MAX_HIDDEN_SERVERS = 100;

export const DEFAULT_PREFERENCES: Preferences = {
  notifications: true, roots: [], defaultFolder: '', model: '', permissionMode: DEFAULT_PERMISSION_MODE, agentNote: '',
  journalFolder: path.join(os.homedir(), 'Journal'),
  favoriteNotes: [],
  automataFolder: '',
  hooksAddress: '',
  copyOnSelect: false,
  autoPip: true,
  agentCursor: true,
  effort: '',
  claude: {},
  timeFormat: 'auto',
  timestamps: false,
  turnDuration: true,
  detailedActions: false,
  promptSuggestions: true,
  reduceMotion: false,
  windowStyle: 'classic',
  threadFont: 'ui',
  terminalThread: false,
  aquarium: true,
  idleCompact: 0,
  autoTag: false,
  autoTagRule: '',
  gitSuggest: true,
  gitStyle: 'repo',
  gitRule: '',
  gitPullRule: '',
  gitReview: true,
  gitMerge: '',
  savedTags: [],
  autoTagFallback: 'suggest',
  sectionsByTag: true,
  ...DEFAULT_LAYOUT_PREFERENCES,
  pipelineNews: true,
  absenceRecap: true,
  remoteByDefault: false,
  phoneAccess: false,
  tailscaleTrust: false,
  // a settings file from before them has none: these
  devicePermissions: DEFAULT_DEVICE_PERMISSIONS,
  // a settings file from before Web Push has none: the session's name
  pushDetail: DEFAULT_PUSH_DETAIL,
  // a settings file from before worktrees has none: it gets this one
  isolate: 'busy',
  accountsBrowser: 'shared',
  // Google's sites are kept without being listed: these are the user's own
  keptSites: [],
  keepCheckpoints: true,
  defaultAccount: '',
  accountFallback: true,
  automataAccount: '',
  automataPaused: false,
  runPermissionMinutes: 10,
  ...DEFAULT_WORKER_PREFERENCES,
  providerFallback: false,
  providerFallbackOrder: providerOrder({}),
  imageAgent: 'off',
  imageRelay: true,
  defaultProvider: 'claude',
  ...CACHE_PREFERENCES,
  ...DEFAULT_APP_PREFERENCES,
};

export const MAX_AGENT_NOTE = 600;
export const MAX_TAG_RULE = 300;
const MAX_WORKER_MODEL = 100;
const MAX_CUSTOM_NAME = 30;
const MAX_ROOTS = 20;
const MAX_FAVORITE_NOTES = 200;

/** The settings found in untrusted JSON: what is valid is kept, the rest left out. Folders must be absolute (the journal's and the numbers file's may start with "~"). */
const MAX_ADDED_AGENTS = 60;

/** The agents the user added. One line, no control characters: the name shows in labels, the command is parsed at launch (shared/custom-command.ts). */
function parseAgents(raw: readonly unknown[]): AddedAgent[] {
  const seen = new Set<string>();
  return raw.flatMap((each): AddedAgent[] => {
    if (!isJson(each) || !isAddedCli(each.id) || seen.has(each.id)) return [];
    if (typeof each.command !== 'string' || !each.command.trim() || each.command.length > MAX_CUSTOM_COMMAND) return [];
    seen.add(each.id);
    return [{
      id: each.id,
      name: typeof each.name === 'string' ? each.name.replace(/\p{Cc}/gu, ' ').trim().slice(0, MAX_CUSTOM_NAME) : '',
      command: each.command.trim(),
      on: each.on !== false,
      model: typeof each.model === 'string' ? each.model.trim().slice(0, MAX_WORKER_MODEL) : '',
    }];
  }).slice(0, MAX_ADDED_AGENTS);
}

/** A settings file from before several agents could be added holds one, in fields of its own. */
export const withSingleAgent = (raw: unknown): unknown => (isJson(raw) && !raw.agents && typeof raw.customCommand === 'string' && raw.customCommand.trim()
  ? { ...raw, agents: [{ id: 'custom', name: raw.customName, command: raw.customCommand, on: raw.customWorker, model: raw.customModel }] } : raw);

const isRelay = (raw: unknown): raw is Relay => raw === 'claude' || isWorkerCli(raw) || (typeof raw === 'string' && /^account:[a-z0-9-]{1,24}$/.test(raw));

export function parsePreferences(raw: unknown, home = os.homedir()): Partial<Preferences> {
  if (!isJson(raw)) return {};
  const found: Partial<Preferences> = parseAppPreferences(raw);
  if (found.projectScripts) found.projectScripts = Object.fromEntries(Object.entries(found.projectScripts).map(([root, scripts]) => [path.resolve(expandHomePath(root, home)), scripts]));
  if (found.worktreesFolder) found.worktreesFolder = path.resolve(expandHomePath(found.worktreesFolder, home));
  if (found.worktreesFolder && isInside(home, found.worktreesFolder)) delete found.worktreesFolder;
  if (TERMINALS.includes(raw.terminal as TerminalKind)) found.terminal = raw.terminal as TerminalKind;
  if (TERMINAL_MODES.includes(raw.terminalMode as TerminalMode)) found.terminalMode = raw.terminalMode as TerminalMode;
  if (typeof raw.notifications === 'boolean') found.notifications = raw.notifications;
  if (typeof raw.maxLive === 'number' && Number.isInteger(raw.maxLive) && raw.maxLive >= MIN_MAX_LIVE && raw.maxLive <= MAX_MAX_LIVE) found.maxLive = raw.maxLive;
  for (const key of ['copyOnSelect', 'autoPip', 'agentCursor', 'timestamps', 'turnDuration', 'detailedActions', 'promptSuggestions', 'keepCheckpoints', 'reduceMotion', 'autoTag', 'gitSuggest', 'gitReview', 'sectionsByTag', 'tabsBySection', 'restoreTabs', 'nextAfterAnswer', 'pipelineNews', 'absenceRecap', 'remoteByDefault', 'phoneAccess', 'tailscaleTrust', 'aquarium', 'terminalThread', 'automataPaused', 'accountFallback', 'cacheTimer'] as const) if (typeof raw[key] === 'boolean') found[key] = raw[key];
  if (raw.effort === '' || EFFORTS.some((effort) => effort === raw.effort)) found.effort = raw.effort as Preferences['effort'];
  if (RUN_PERMISSION_MINUTES.some((minutes) => minutes === raw.runPermissionMinutes)) found.runPermissionMinutes = raw.runPermissionMinutes as number;
  if (IDLE_COMPACT_MINUTES.some((minutes) => minutes === raw.idleCompact)) found.idleCompact = raw.idleCompact as number;
  if (WINDOW_STYLES.some((style) => style === raw.windowStyle)) found.windowStyle = raw.windowStyle as Preferences['windowStyle'];
  if (SESSION_LAYOUTS.some((layout) => layout === raw.sessionLayout)) found.sessionLayout = raw.sessionLayout as Preferences['sessionLayout'];
  if (QUIET_TABS_DAYS.some((days) => days === raw.quietTabs)) found.quietTabs = raw.quietTabs as number;
  if (THREAD_FONTS.some((font) => font === raw.threadFont)) found.threadFont = raw.threadFont as Preferences['threadFont'];
  if (TIME_FORMATS.some((format) => format === raw.timeFormat)) found.timeFormat = raw.timeFormat as Preferences['timeFormat'];
  if (ISOLATE_MODES.some((mode) => mode === raw.isolate)) found.isolate = raw.isolate as Preferences['isolate'];
  if (ACCOUNTS_BROWSERS.some((browser) => browser === raw.accountsBrowser)) found.accountsBrowser = raw.accountsBrowser as Preferences['accountsBrowser'];
  if (Array.isArray(raw.keptSites)) found.keptSites = keptSitesOf(raw.keptSites);
  if (typeof raw.defaultAccount === 'string' && ACCOUNT_ID.test(raw.defaultAccount)) found.defaultAccount = raw.defaultAccount;
  if (typeof raw.automataAccount === 'string' && (raw.automataAccount === 'main' || ACCOUNT_ID.test(raw.automataAccount))) found.automataAccount = raw.automataAccount;
  if (CACHE_TTL_CHOICES.some((ttl) => ttl === raw.cacheTtl)) found.cacheTtl = raw.cacheTtl as Preferences['cacheTtl'];
  if (CACHE_LEADS.some((minutes) => minutes === raw.cacheLead)) found.cacheLead = raw.cacheLead as number;
  if (CACHE_COST_LIMITS.some((dollars) => dollars === raw.cacheCostLimit)) found.cacheCostLimit = raw.cacheCostLimit as number;
  if (CACHE_COST_STYLES.some((style) => style === raw.cacheCostStyle)) found.cacheCostStyle = raw.cacheCostStyle as Preferences['cacheCostStyle'];
  if (raw.claude !== undefined) found.claude = parseClaudeSettings(raw.claude);
  const devicePermissions = parseDevicePermissions(raw.devicePermissions);
  if (devicePermissions) found.devicePermissions = devicePermissions;
  if (isPushDetail(raw.pushDetail)) found.pushDetail = raw.pushDetail;
  const dashboards = parseDashboards(raw.dashboards);
  if (dashboards) found.dashboards = dashboards;
  const listSections = parseListSections(raw.listSections);
  if (listSections) found.listSections = listSections;
  const tagRules = parseTagRules(raw.tagRules);
  if (tagRules) found.tagRules = tagRules;
  const railMods = parseRailMods(raw.railMods);
  if (railMods) found.railMods = railMods;
  if (isModSort(raw.modSort)) found.modSort = raw.modSort;
  if (isJson(raw.hiddenServers)) {
    found.hiddenServers = Object.fromEntries(Object.entries(raw.hiddenServers).flatMap(([account, names]) => {
      const hidden = [...new Set(asArray(names).filter(isServerName))].slice(0, MAX_HIDDEN_SERVERS);
      return ACCOUNT_ID.test(account) && hidden.length ? [[account, hidden]] : [];
    }));
  }
  if (isJson(raw.toolUses)) {
    found.toolUses = Object.fromEntries(Object.entries(raw.toolUses).flatMap(([runner, own]) => {
      const uses = Object.entries(isJson(own) ? own : {}).filter((entry): entry is [string, string] => isServerName(entry[0]) && (entry[1] === NO_CONNECTION || isConnectionId(entry[1]))).slice(0, MAX_HIDDEN_SERVERS);
      return (ACCOUNT_ID.test(runner) || (runner.startsWith('agent:') && isWorkerCli(runner.slice('agent:'.length)))) && uses.length ? [[runner, Object.fromEntries(uses)]] : [];
    }));
  }
  if (isJson(raw.toolLogos)) found.toolLogos = Object.fromEntries(Object.entries(raw.toolLogos).filter((entry): entry is [string, string] => isServerName(entry[0]) && isLogoPicture(entry[1])).slice(0, MAX_HIDDEN_SERVERS));
  const railShortcuts = parseRailShortcuts(raw.railShortcuts);
  if (railShortcuts) found.railShortcuts = railShortcuts;
  const railHidden = parseRailHidden(raw.railHidden);
  if (railHidden) found.railHidden = railHidden;
  const customStyles = parseSavedStyles(raw.customStyles);
  if (customStyles) found.customStyles = customStyles;
  if (isStyleId(raw.customStyleId)) found.customStyleId = raw.customStyleId;
  const styleOverrides = parseStyleOverrides(raw.styleOverrides, WINDOW_STYLES.filter((style) => style !== 'custom'));
  if (styleOverrides) found.styleOverrides = styleOverrides;
  if (raw.shortcuts !== undefined) found.shortcuts = parseShortcuts(raw.shortcuts);
  if (Array.isArray(raw.roots)) found.roots = [...new Set(asArray(raw.roots).filter((root): root is string => typeof root === 'string' && isFullPath(root)).map((root) => path.resolve(expandHomePath(root, home))))].slice(0, MAX_ROOTS);
  if (typeof raw.defaultFolder === 'string' && (raw.defaultFolder === '' || path.isAbsolute(raw.defaultFolder))) found.defaultFolder = raw.defaultFolder && path.resolve(raw.defaultFolder);
  if (typeof raw.model === 'string' && /^[\w.:[\]-]{0,80}$/.test(raw.model)) found.model = raw.model;
  if (isPermissionMode(raw.permissionMode)) found.permissionMode = raw.permissionMode;
  if (typeof raw.agentNote === 'string') found.agentNote = raw.agentNote.trim().slice(0, MAX_AGENT_NOTE);
  const savedTags = parseSavedTags(raw.savedTags);
  if (savedTags) found.savedTags = savedTags;
  if (TAG_FALLBACKS.some((fallback) => fallback === raw.autoTagFallback)) found.autoTagFallback = raw.autoTagFallback as Preferences['autoTagFallback'];
  if (typeof raw.autoTagRule === 'string') found.autoTagRule = raw.autoTagRule.trim().slice(0, MAX_TAG_RULE);
  for (const key of ['gitRule', 'gitPullRule'] as const) if (typeof raw[key] === 'string') found[key] = raw[key].trim().slice(0, MAX_TAG_RULE);
  if (GIT_STYLES.some((style) => style === raw.gitStyle)) found.gitStyle = raw.gitStyle as Preferences['gitStyle'];
  if (raw.gitMerge === '' || MERGE_METHODS.some((method) => method === raw.gitMerge)) found.gitMerge = raw.gitMerge as Preferences['gitMerge'];
  for (const cli of BUILT_IN_CLIS) {
    const on = raw[workerKey(cli)];
    const model = raw[workerModelKey(cli)];
    if (typeof on === 'boolean') found[workerKey(cli)] = on;
    if (typeof model === 'string') found[workerModelKey(cli)] = model.trim().slice(0, MAX_WORKER_MODEL);
  }
  if (raw.defaultProvider === 'claude' || isWorkerCli(raw.defaultProvider)) found.defaultProvider = raw.defaultProvider;
  if (Array.isArray(raw.agents)) found.agents = parseAgents(raw.agents);
  if (typeof raw.providerFallback === 'boolean') found.providerFallback = raw.providerFallback;
  if (Array.isArray(raw.relaysOff)) found.relaysOff = [...new Set(raw.relaysOff.filter(isRelay))];
  if (Array.isArray(raw.providerFallbackOrder)) {
    const order = raw.providerFallbackOrder.filter(isRelay);
    // an order saved before Claude was in it
    found.providerFallbackOrder = [...new Set([...(order.includes('claude') ? order : ['claude' as const, ...order]), ...BUILT_IN_CLIS])];
  }
  if (raw.imageAgent === 'auto' || raw.imageAgent === 'off' || IMAGE_AGENTS.some((cli) => cli === raw.imageAgent)) found.imageAgent = raw.imageAgent as Preferences['imageAgent'];
  if (typeof raw.imageRelay === 'boolean') found.imageRelay = raw.imageRelay;
  if (isLanguage(raw.language)) found.language = raw.language;
  if (typeof raw.journalFolder === 'string' && isFullPath(raw.journalFolder.trim())) {
    const folder = expandHomePath(raw.journalFolder.trim(), home);
    if (path.isAbsolute(folder) && folder.length <= 1000) found.journalFolder = path.resolve(folder);
  }
  if (Array.isArray(raw.favoriteNotes)) found.favoriteNotes = [...new Set(asArray(raw.favoriteNotes).filter((name): name is string => typeof name === 'string' && NOTE_NAME.test(name)))].slice(0, MAX_FAVORITE_NOTES);
  if (typeof raw.automataFolder === 'string' && isAutomataFolder(raw.automataFolder)) {
    const folder = expandHomePath(raw.automataFolder.trim(), home);
    if (!folder || path.isAbsolute(folder)) found.automataFolder = folder && path.resolve(folder);
  }
  // the forges whose CLI may be called: each true or false, the others left out (off)
  const forges = raw.forges;
  if (isJson(forges)) found.forges = Object.fromEntries(FORGES.filter((forge) => typeof forges[forge] === 'boolean').map((forge) => [forge, forges[forge]]));
  const hooksAddress = typeof raw.hooksAddress === 'string' ? hooksAddressOf(raw.hooksAddress) : null;
  if (hooksAddress !== null) found.hooksAddress = hooksAddress;
  return found;
}

export const ONBOARDING = 2;

export class Settings {
  preferences: Preferences = { ...DEFAULT_PREFERENCES };
  /** false until the user went through the first start */
  onboarded = false;
  returning = false;
  private file: string;

  constructor(file: string) {
    this.file = file;
  }

  /** The settings of the file; none (missing, or unreadable and moved aside): the defaults, and the onboarding. */
  async load() {
    const raw = readStoredJson(this.file, isJson, (message) => console.error(`Atrium: ${message}`));
    if (!isJson(raw)) return;
    this.preferences = { ...DEFAULT_PREFERENCES, ...parsePreferences(withSingleAgent(raw)) };
    this.returning = raw.onboarded === true;
    this.onboarded = this.returning && raw.onboarding === ONBOARDING;
  }

  get notifications() { return this.preferences.notifications; }

  async update(changes: Partial<Preferences>, onboarded = this.onboarded) {
    this.preferences = { ...this.preferences, ...changes };
    this.onboarded = onboarded;
    this.returning ||= onboarded;
    await this.save();
  }

  private async save() {
    const temporary = `${this.file}.${process.pid}.${Date.now()}.tmp`;
    await writeFile(temporary, JSON.stringify({ onboarded: this.returning, ...(this.onboarded ? { onboarding: ONBOARDING } : {}), ...this.preferences }, null, 2), { mode: 0o600 });
    await rename(temporary, this.file);
  }
}
