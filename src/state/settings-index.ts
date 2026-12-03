// Every setting by its row, in its part of the settings dialog: the dialog's own search and the search palette find
// them here by their words.
import { t } from '../i18n/index.ts';
import type { SettingEntry } from './search.ts';
import type { SettingsSection } from './sessions.ts';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';

export type SettingRow = keyof typeof t.settings.prefs.rows;

/** Where each row lives. A section without rows (keys, usage, shortcuts, logs) is found by its own name. */
export const ROWS: Readonly<Record<SettingRow, SettingsSection>> = {
  language: 'general', timeFormat: 'general', reduceMotion: 'office', glassOpacity: 'office', windowStyle: 'office', tagColors: 'office', sound: 'general', notifications: 'general', terminal: 'general',
  timestamps: 'general', turnDuration: 'general', detailedActions: 'general', copyOnSelect: 'general',
  model: 'sessions', effort: 'sessions', permissions: 'sessions', agentNote: 'sessions', autoTag: 'sessions', autoTagRule: 'sessions', remoteByDefault: 'sessions', isolate: 'sessions', accountsBrowser: 'sessions', autoPip: 'sessions', agentCursor: 'sessions',
  thinking: 'claude', outputStyle: 'claude', responseLanguage: 'claude', promptSuggestions: 'claude', autoCompact: 'claude', idleCompact: 'claude', autoContinue: 'claude', autoModeInPlan: 'claude',
  workflows: 'claude', ultracodeKeyword: 'claude', workflowSize: 'claude', inbound: 'claude', artifacts: 'claude',
  roots: 'folders', defaultFolder: 'folders',
  theme: 'office', festivals: 'office', officeLife: 'office', radio: 'office', hideNames: 'office', previewFestival: 'office', previewHour: 'office', crew: 'office', automata: 'connections', automataPaused: 'connections', runPermissionMinutes: 'connections', hooksAddress: 'connections', phoneAccess: 'connections',
  journalFolder: 'folders', automataFolder: 'connections',
  version: 'about', claude: 'about', account: 'about', links: 'about', dockApp: 'about',
};

/** The rows that are also in Claude Code's /config, by their name there: shown on the row, and found by it. */
export const CONFIG_LABELS: Readonly<Partial<Record<SettingRow, string>>> = {
  timeFormat: 'Time format', reduceMotion: 'Reduce motion', notifications: 'Notifications', timestamps: 'Show message timestamps',
  turnDuration: 'Show turn duration', copyOnSelect: 'Copy on select', model: 'Model', permissions: 'Default permission mode',
  thinking: 'Thinking mode', outputStyle: 'Output style', responseLanguage: 'Language', promptSuggestions: 'Prompt suggestions', autoCompact: 'Auto-compact', idleCompact: 'Idle compaction',
  autoContinue: 'Continue automatically at usage limit', autoModeInPlan: 'Use auto mode during plan', workflows: 'Dynamic workflows',
  ultracodeKeyword: 'Ultracode keyword trigger', workflowSize: 'Dynamic workflow size', inbound: 'Messages from your other sessions', artifacts: 'Artifacts',
};

/** The rows and the sections without rows, with the words they answer to (their title, hint and section). */
export function settingEntries(): SettingEntry[] {
  const words = t.settings.prefs;
  const rows = (Object.keys(ROWS) as SettingRow[]).filter((row) => (row !== 'dockApp' || IS_MAC) && (row !== 'terminal' || IS_WINDOWS)).map((row) => {
    const { title, hint } = words.rows[row] as { title: string; hint?: string };
    return { section: ROWS[row], row, label: title, sectionLabel: words.sections[ROWS[row]], words: `${hint ?? ''} ${CONFIG_LABELS[row] ? `${CONFIG_LABELS[row]} /config` : ''}` };
  });
  const whole = (['keys', 'usage', 'shortcuts', 'logs'] as const).map((section) => ({
    section, row: section, label: words.sections[section], sectionLabel: words.sections[section], words: `${words.intros[section]}${section === 'logs' ? ` ${t.settings.logs.words}` : ''}`,
  }));
  return [...whole, ...rows];
}
