// Every setting by its row, in its part of the settings dialog: the dialog's own search and the search palette find
// them here by their words.
import { t } from '../i18n/index.ts';
import type { SettingEntry } from './search.ts';
import type { SettingsSection } from './sessions.ts';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';
import type { DeviceScope } from '../../shared/devices.ts';
import { type ClientMessage, type Preferences, workerKey, workerModelKey } from '../../shared/protocol.ts';
import { BUILT_IN_CLIS, type BuiltInCli } from '../../shared/providers.ts';
import { can, canSet, isDevice, isLimited } from './scope.ts';

export type SettingRow = keyof typeof t.settings.prefs.rows;

/**
 * What a number field keeps of what is typed: a whole number within bounds, else the value `before` the typing (the 4
 * of 41 is taken back). With none before, nothing is kept unless something was meanwhile, then the `fallback`.
 */
export function typedNumber(text: string, { min, max, fallback, before, current }: { min: number; max: number; fallback: number; before?: number; current?: number }): number | undefined {
  const value = /^\d+$/.test(text) ? Number(text) : Number.NaN;
  if (value >= min && value <= max) return value;
  return before ?? (current === undefined ? undefined : fallback);
}

/** Where each row lives. A section without rows (keys, usage, shortcuts, logs) is found by its own name. */
export const ROWS: Readonly<Record<SettingRow, SettingsSection>> = {
  language: 'general', timeFormat: 'general', reduceMotion: 'office', windowStyle: 'office', threadFont: 'office', terminalThread: 'office', aquarium: 'office', sound: 'general', notifications: 'general', pushPhone: 'general', terminalMode: 'general', terminal: 'general',
  timestamps: 'general', turnDuration: 'general', detailedActions: 'general', copyOnSelect: 'general',
  sessionLayout: 'office', tabsBySection: 'office', quietTabs: 'office', restoreTabs: 'office', nextAfterAnswer: 'sessions', maxLive: 'sessions', model: 'sessions', effort: 'sessions', permissions: 'sessions', agentNote: 'sessions', tagRules: 'tags', savedTags: 'tags', autoTag: 'tags', autoTagFallback: 'tags', autoTagRule: 'tags', gitSuggest: 'git', gitStyle: 'git', gitRule: 'git', gitReview: 'git', gitPullRule: 'git', gitMerge: 'git', sectionsByTag: 'tags', pipelineNews: 'sessions', absenceRecap: 'sessions', remoteByDefault: 'sessions', isolate: 'sessions', accountsBrowser: 'sessions', keptSites: 'sessions', autoPip: 'sessions', agentCursor: 'sessions',
  computerApps: 'sessions', keepCheckpoints: 'sessions',
  cacheTimer: 'sessions', cacheTtl: 'sessions', cacheLead: 'sessions', cacheCostLimit: 'sessions', cacheCostStyle: 'sessions',
  ...(Object.fromEntries(BUILT_IN_CLIS.flatMap((cli) => [[workerKey(cli), 'accounts'], [workerModelKey(cli), 'accounts']])) as Record<`${BuiltInCli}${'Worker' | 'Model'}`, SettingsSection>),
  providerFallback: 'accounts', providerFallbackOrder: 'accounts', agents: 'accounts', defaultProvider: 'accounts', imageAgent: 'accounts', imageRelay: 'accounts',
  thinking: 'claude', outputStyle: 'claude', responseLanguage: 'claude', promptSuggestions: 'claude', autoCompact: 'claude', idleCompact: 'claude', autoContinue: 'claude', autoModeInPlan: 'claude',
  workflows: 'claude', ultracodeKeyword: 'claude', workflowSize: 'claude', inbound: 'claude', artifacts: 'claude',
  roots: 'folders', defaultFolder: 'folders',
  automata: 'connections', automataPaused: 'connections', runPermissionMinutes: 'connections', hooksAddress: 'connections', phoneAccess: 'connections', tailscaleTrust: 'connections',
  journalFolder: 'folders', automataFolder: 'connections',
  version: 'about', claude: 'about', account: 'about', links: 'about', star: 'about', dockApp: 'about',
};

/** The rows that are also in Claude Code's /config, by their name there: shown on the row, and found by it. */
export const CONFIG_LABELS: Readonly<Partial<Record<SettingRow, string>>> = {
  timeFormat: 'Time format', reduceMotion: 'Reduce motion', notifications: 'Notifications', timestamps: 'Show message timestamps',
  turnDuration: 'Show turn duration', copyOnSelect: 'Copy on select', model: 'Model', permissions: 'Default permission mode',
  thinking: 'Thinking mode', outputStyle: 'Output style', responseLanguage: 'Language', promptSuggestions: 'Prompt suggestions', autoCompact: 'Auto-compact', idleCompact: 'Idle compaction',
  autoContinue: 'Continue automatically at usage limit', autoModeInPlan: 'Use auto mode during plan', workflows: 'Dynamic workflows',
  ultracodeKeyword: 'Ultracode keyword trigger', workflowSize: 'Dynamic workflow size', inbound: 'Messages from your other sessions', artifacts: 'Artifacts',
};

/** Shown on a browser of this computer only, or a phone with full access: what is for the room, the keyboard or the Mac app. */
const DESKTOP = 'desktop';
/** Shown on a linked phone only: what is about the phone itself (its notifications). */
const PHONE = 'phone';
/** What a row changes: a setting (`set`), a message it sends (`send`), nothing of the server's (null: this page's own, or only shown), the computer (DESKTOP) or the phone (PHONE). */
type RowNeed = { set: keyof Preferences } | { send: ClientMessage['t'] } | typeof DESKTOP | typeof PHONE | null;
const CLAUDE = { set: 'claude' } as const;
const ROW_NEEDS: Readonly<Record<SettingRow, RowNeed>> = {
  language: { set: 'language' }, timeFormat: { set: 'timeFormat' }, reduceMotion: { set: 'reduceMotion' }, windowStyle: { set: 'windowStyle' }, threadFont: { set: 'threadFont' }, terminalThread: { set: 'terminalThread' },
  aquarium: { set: 'aquarium' }, sound: null, notifications: { set: 'notifications' }, pushPhone: PHONE, terminal: { set: 'terminal' }, timestamps: { set: 'timestamps' },
  turnDuration: { set: 'turnDuration' }, detailedActions: { set: 'detailedActions' }, copyOnSelect: { set: 'copyOnSelect' },
  sessionLayout: { set: 'sessionLayout' }, tabsBySection: { set: 'tabsBySection' }, quietTabs: { set: 'quietTabs' }, restoreTabs: { set: 'restoreTabs' }, nextAfterAnswer: { set: 'nextAfterAnswer' },
  maxLive: { set: 'maxLive' }, model: { set: 'model' }, effort: { set: 'effort' }, permissions: { set: 'permissionMode' }, agentNote: { set: 'agentNote' }, tagRules: { set: 'tagRules' }, savedTags: { set: 'savedTags' }, autoTag: { set: 'autoTag' }, autoTagFallback: { set: 'autoTagFallback' }, autoTagRule: { set: 'autoTagRule' }, gitSuggest: { set: 'gitSuggest' }, gitStyle: { set: 'gitStyle' }, gitRule: { set: 'gitRule' }, gitReview: { set: 'gitReview' }, gitPullRule: { set: 'gitPullRule' }, gitMerge: { set: 'gitMerge' }, sectionsByTag: { set: 'sectionsByTag' }, pipelineNews: { set: 'pipelineNews' }, absenceRecap: { set: 'absenceRecap' },
  remoteByDefault: { set: 'remoteByDefault' }, isolate: { set: 'isolate' }, keepCheckpoints: { set: 'keepCheckpoints' }, accountsBrowser: { set: 'accountsBrowser' }, keptSites: { set: 'keptSites' }, autoPip: { set: 'autoPip' }, agentCursor: { set: 'agentCursor' },
  thinking: CLAUDE, outputStyle: CLAUDE, responseLanguage: CLAUDE, promptSuggestions: { set: 'promptSuggestions' }, autoCompact: CLAUDE, idleCompact: { set: 'idleCompact' },
  autoContinue: CLAUDE, autoModeInPlan: CLAUDE, workflows: CLAUDE, ultracodeKeyword: CLAUDE, workflowSize: CLAUDE, inbound: CLAUDE, artifacts: CLAUDE,
  roots: { set: 'roots' }, defaultFolder: { set: 'defaultFolder' },
  automata: { send: 'saveTrigger' }, hooksAddress: { set: 'hooksAddress' }, phoneAccess: { send: 'deviceOffer' }, tailscaleTrust: { set: 'tailscaleTrust' },
  journalFolder: { set: 'journalFolder' }, automataFolder: { set: 'automataFolder' }, automataPaused: { set: 'automataPaused' }, runPermissionMinutes: { set: 'runPermissionMinutes' },
  computerApps: DESKTOP,
  cacheTimer: { set: 'cacheTimer' }, cacheTtl: { set: 'cacheTtl' }, cacheLead: { set: 'cacheLead' }, cacheCostLimit: { set: 'cacheCostLimit' }, cacheCostStyle: { set: 'cacheCostStyle' },
  ...(Object.fromEntries(BUILT_IN_CLIS.flatMap((cli) => [[workerKey(cli), { set: workerKey(cli) }], [workerModelKey(cli), { set: workerModelKey(cli) }]]))),
  providerFallback: { set: 'providerFallback' }, providerFallbackOrder: { set: 'providerFallbackOrder' }, agents: { set: 'agents' }, defaultProvider: { set: 'defaultProvider' }, imageAgent: { set: 'imageAgent' }, imageRelay: { set: 'imageRelay' },
  version: null, claude: null, account: null, links: null, star: null, dockApp: DESKTOP, terminalMode: DESKTOP,
};
/** The sections without rows, by what they send; the keyboard's shortcuts, by the computer. */
const SECTION_NEEDS: Readonly<Partial<Record<SettingsSection, ClientMessage['t'] | typeof DESKTOP>>> = { accounts: DESKTOP, devices: 'deviceOffer', keys: 'saveKey', usage: 'costs', shortcuts: DESKTOP, logs: 'getLogs' };

/** Whether this page shows a row: every one on a browser of this computer, on a linked phone those it may use (src/state/scope.ts). */
export function rowShown(scope: DeviceScope | null, row: SettingRow): boolean {
  const need = ROW_NEEDS[row];
  if (need === DESKTOP) return !isLimited(scope);
  if (need === PHONE) return isDevice(scope) && can(scope, 'pushSubscribe');
  return need === null || ('set' in need ? canSet(scope, need.set) : can(scope, need.send));
}

/** The sections this page shows: those with a row it shows, or, without rows, whose messages it may send. */
export function sectionsShown<S extends SettingsSection>(scope: DeviceScope | null, sections: readonly S[]): S[] {
  return sections.filter((section) => {
    const need = SECTION_NEEDS[section];
    if (need) return need === DESKTOP ? !isLimited(scope) : can(scope, need);
    const rows = (Object.keys(ROWS) as SettingRow[]).filter((row) => ROWS[row] === section);
    return !rows.length || rows.some((row) => rowShown(scope, row));
  });
}

/** The rows and the sections without rows, with the words they answer to (their title, hint and section); those this page shows. */
export function settingEntries(scope: DeviceScope | null = null): SettingEntry[] {
  const words = t.settings.prefs;
  const rows = (Object.keys(ROWS) as SettingRow[]).filter((row) => ((row !== 'dockApp' && row !== 'computerApps') || IS_MAC) && (row !== 'terminal' || IS_WINDOWS) && rowShown(scope, row)).map((row) => {
    const { title, hint } = words.rows[row] as { title: string; hint?: string };
    return { section: ROWS[row], row, label: title, sectionLabel: words.sections[ROWS[row]], words: `${hint ?? ''} ${CONFIG_LABELS[row] ? `${CONFIG_LABELS[row]} /config` : ''}` };
  });
  const keywords: Partial<Record<SettingsSection, string>> = words.keywords;
  const whole = sectionsShown(scope, ['devices', 'keys', 'usage', 'shortcuts', 'logs'] as const).map((section) => ({
    section, row: section, label: words.sections[section], sectionLabel: words.sections[section],
    words: `${words.intros[section]} ${keywords[section] ?? ''}${section === 'logs' ? ` ${t.settings.logs.words}` : ''}`,
  }));
  return [...whole, ...rows];
}
