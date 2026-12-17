import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { LANGUAGES, type Language } from '../../shared/i18n.ts';
import { isAutomataFolder } from '../../shared/automata.ts';
import { isFullPath } from '../../shared/paths.ts';
import { hooksAddressOf } from '../../shared/triggers.ts';
import { keptSiteOf, keptSitesOf } from '../../shared/browser.ts';
import { TERMINAL_MODES, type TerminalKind, type TerminalMode } from '../../shared/terminal.ts';
import { useTerminals } from '../state/terminals.ts';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';
import { INBOUND_POLICIES, WORKFLOW_SIZES, type ClaudeSettings, type ClaudeSwitch } from '../../shared/claude-settings.ts';
import { StylePicker } from './StylePicker.tsx';
import { ACCOUNTS_BROWSERS, CACHE_COST_LIMITS, CACHE_COST_STYLES, CACHE_LEADS, CACHE_TTL_CHOICES, EFFORTS, THREAD_FONTS, IDLE_COMPACT_MINUTES, ISOLATE_MODES, PERMISSION_MODES, RUN_PERMISSION_MINUTES, TIME_FORMATS, PROVIDER_NAMES, WORKER_CLIS, workerKey, workerModelKey, type Preferences, type WorkerCli, type WorkerDetails, type WorkerLimit } from '../../shared/protocol.ts';
import { ROOM_THEMES, type RoomTheme } from '../../shared/room-themes.ts';
import { matchesAll } from '../../shared/search.ts';
import { t } from '../i18n/index.ts';
import { capitalized, formatDollars, homeRelative, resetLabel } from '../lib/format.ts';
import { modeLabel, models } from '../state/labels.ts';
import { outdatedSessions, SETTINGS_SECTIONS, useSessions, type SettingsSection } from '../state/sessions.ts';
import { CONFIG_LABELS, rowShown, sectionsShown, settingEntries, type SettingRow } from '../state/settings-index.ts';
import { can, changedSettings, isDevice, isLimited } from '../state/scope.ts';
import {
  ActivityIcon, AgentIcon, AutomatonIcon, CacheIcon, CostIcon, PipelineIcon, TagIcon, BellIcon, DiffIcon, BranchIcon, PipIcon, CursorIcon, DownloadIcon, CalendarIcon, ChangelogIcon, ChartIcon, ClockIcon, CloseIcon, CoffeeIcon, CopyIcon, CrewIcon, DeskIcon, ExternalLinkIcon, FestivalIcon, FolderIcon, GeminiIcon,
  CompactIcon, FreeWindowsIcon, GaugeIcon, GlobeIcon, InboxIcon, InfoIcon, ItsMeIcon, KeyIcon, LockIcon, KeyboardIcon, LanguageIcon, LogsIcon, MessageIcon, NotesIcon, PlanIcon, RefreshIcon, SearchIcon, SettingsIcon, SoundIcon,
  PaletteIcon, PauseIcon, PhoneIcon, SparklesIcon, TerminalIcon, TypeIcon, ThinkingIcon, TimerIcon, TuneIcon, UltracodeIcon, WebhookIcon, WorkflowIcon,
} from './Icons.tsx';
import { Ring } from './QuotaMeter.tsx';
import { Copyable } from './Copyable.tsx';
import { AccountsPanel } from './Accounts.tsx';
import { AppUpdateAction, CheckButton } from './AppUpdateAction.tsx';
import { Modal } from './Modal.tsx';
import { FoldersPicker, LANGUAGE_NAMES } from './PreferenceFields.tsx';
import { PreviewFestival, PreviewHour } from './PreviewFields.tsx';
import { SaveNote } from './SaveNote.tsx';
import { Shortcuts } from './Shortcuts.tsx';
import { AccessGroup, ConnectionsGroups, ForgesGroup } from './ConnectionsPage.tsx';
import { Switch } from './Switch.tsx';
import { UsagePanel } from './UsagePanel.tsx';
import { KeysPanel } from './KeysPanel.tsx';
import { LogsPanel } from './LogsPanel.tsx';
import { DevicesPanel } from './DevicesPanel.tsx';
import { PushPhoneRow } from './PushPhoneRow.tsx';
import { useAutosave } from './useAutosave.ts';
import { useCan } from './useCan.ts';
import { Row } from './PrefsRow.tsx';

export const REPOSITORY = 'https://github.com/Fantomiald/open-space';
/** The page runs in the Mac app (its window is Electron's), not in a browser. */
const IN_APP = /Electron/.test(navigator.userAgent);

/** The agents tried at Claude's limit, the chosen one first, the others in the registry's order. */
const fallbackOrder = (first: string): WorkerCli[] => [...WORKER_CLIS.filter((cli) => cli === first), ...WORKER_CLIS.filter((cli) => cli !== first)];

function workerLimit(details: WorkerDetails | undefined): WorkerLimit | null {
  const now = Date.now();
  const live = (details?.limits ?? []).map((limit) => (limit.resetsAt <= now ? { ...limit, percent: 0 } : limit));
  return live.reduce<WorkerLimit | null>((most, limit) => (!most || limit.percent > most.percent ? limit : most), null);
}

const SECTION_ICONS: Record<SettingsSection, () => ReactNode> = {
  general: SettingsIcon, sessions: TuneIcon, claude: TerminalIcon, accounts: ItsMeIcon, external: AgentIcon, folders: FolderIcon, office: PaletteIcon, connections: MessageIcon, devices: PhoneIcon, keys: KeyIcon, usage: ChartIcon, shortcuts: KeyboardIcon, logs: LogsIcon, about: InfoIcon,
};

type Group = keyof typeof t.settings.prefs.groups;
/** The rows of each section, by group, in the order shown. */
const LAYOUT: Readonly<Partial<Record<SettingsSection, readonly (readonly [Group, readonly SettingRow[]])[]>>> = {
  general: [['appearance', ['language', 'timeFormat']], ['system', IS_WINDOWS ? ['terminalMode', 'terminal'] : ['terminalMode']], ['text', ['timestamps', 'turnDuration', 'detailedActions', 'copyOnSelect']], ['alerts', ['sound', 'notifications', 'pushPhone']]],
  sessions: [['defaults', ['model', 'effort', 'permissions', 'remoteByDefault']], ['agents', ['agentNote', 'autoTag', 'autoTagRule', 'pipelineNews']], ['branches', ['isolate']], ['browser', ['accountsBrowser', 'keptSites', 'autoPip', 'agentCursor']], ['cache', ['cacheTimer', 'cacheTtl', 'cacheLead', 'cacheCostLimit', 'cacheCostStyle']]],
  external: [['workers', WORKER_CLIS.flatMap((cli) => [workerKey(cli), workerModelKey(cli)])], ['limit', ['providerFallback', 'providerFallbackOrder']]],
  claude: [
    ['reasoning', ['thinking', 'outputStyle', 'responseLanguage', 'promptSuggestions']], ['autonomy', ['autoCompact', 'idleCompact', 'autoContinue', 'autoModeInPlan']],
    ['workflows', ['workflows', 'ultracodeKeyword', 'workflowSize']], ['together', ['inbound', 'artifacts']],
  ],
  folders: [['places', ['roots', 'defaultFolder']], ['files', ['journalFolder']]],
  // what Open Space looks like: the windows, then the room and its people
  office: [['appearance', ['windowStyle', 'threadFont', 'terminalThread', 'tagColors', 'reduceMotion']], ['life', ['theme', 'festivals', 'officeLife', 'hideNames', 'previewFestival', 'previewHour']], ['crew', ['crew']]],
  // what starts sessions without the user at the keyboard, and the chat bots and programs that reach Open Space (body())
  connections: [['automata', ['automata', 'automataPaused', 'runPermissionMinutes', 'hooksAddress', 'automataFolder']], ['phone', ['phoneAccess', 'tailscaleTrust']]],
  about: [['appearance', ['version', 'claude', 'links', 'dockApp']]],
};

/** At the top of the settings while the Mac app downloads a new Open Space, then to restart on it. */
function AppUpdateBanner() {
  const update = useSessions((s) => s.appUpdate);
  // the Mac app restarts from the computer only
  const restarts = useCan('restartApp');
  const words = t.settings.prefs.update;
  if (!restarts || (update?.state !== 'downloading' && update?.state !== 'ready')) return null;
  const ready = update.state === 'ready';
  return (
    <div className="cp-prefs__banner" role="status">
      <span className="cp-prefs__banner-icon"><DownloadIcon /></span>
      <div className="cp-prefs__row-text">
        <strong>{ready ? words.appReady(update.version) : words.appDownloading(update.version)}</strong>
        <span className="cp-prefs__row-hint">{ready ? words.appReadyHint : words.appDownloadingHint}</span>
      </div>
      <AppUpdateAction />
    </div>
  );
}

/** At the top of the settings while sessions still run an older Claude Code than the one installed. */
function UpdateBanner() {
  const version = useSessions((s) => s.claude?.version);
  const sessions = useSessions((s) => s.sessions);
  const outdated = useMemo(() => outdatedSessions(Object.values(sessions), version), [sessions, version]);
  const restarts = useCan('restartOutdated');
  const words = t.settings.prefs.update;
  if (!version || !outdated.length) return null;
  const waiting = outdated.some((session) => session.state === 'wait');
  return (
    <div className="cp-prefs__banner" role="status">
      <span className="cp-prefs__banner-icon"><SparklesIcon /></span>
      <div className="cp-prefs__row-text">
        <strong>{words.installed(version)}</strong>
        <span className="cp-prefs__row-hint">{words.outdated(outdated.length, outdated[0].claudeVersion ?? '')}</span>
      </div>
      {waiting && restarts && <button type="button" className="cp-button" data-variant="primary" onClick={() => useSessions.getState().restartOutdated()}>{words.restart}</button>}
    </div>
  );
}

export function SettingsDialog() {
  const open = useSessions((s) => s.settingsOpen);
  return open ? <SettingsEditor /> : null;
}

/** Each row of the Claude Code section, by the settings key it sets. */
const CLAUDE_SWITCH_ROWS: Readonly<Partial<Record<SettingRow, readonly [ClaudeSwitch, () => ReactNode]>>> = {
  thinking: ['alwaysThinkingEnabled', ThinkingIcon], autoCompact: ['autoCompactEnabled', CompactIcon], autoContinue: ['autoContinueAtUsageLimit', RefreshIcon],
  autoModeInPlan: ['useAutoModeDuringPlan', PlanIcon], workflows: ['enableWorkflows', WorkflowIcon], ultracodeKeyword: ['workflowKeywordTriggerEnabled', UltracodeIcon],
  artifacts: ['enableArtifact', FreeWindowsIcon],
};


/** The Claude Code settings with `key` set to `value`, or left to Claude Code when that is what it does anyway. */
function withSetting<K extends keyof ClaudeSettings>(settings: ClaudeSettings, key: K, value: ClaudeSettings[K], inherited: ClaudeSettings[K]): ClaudeSettings {
  const { [key]: _, ...rest } = settings;
  return value === undefined || value === inherited ? rest : { ...rest, [key]: value };
}

/** The settings, in sections: changes are saved as they are made. */
function SettingsEditor() {
  const preferences = useSessions((s) => s.preferences);
  const rootsLocked = useSessions((s) => s.rootsLocked);
  const workerStatus = useSessions((s) => s.workerStatus);
  const workerDetails = useSessions((s) => s.workerDetails);
  const roots = useSessions((s) => s.roots);
  const suggestions = useSessions((s) => s.rootSuggestions);
  const claude = useSessions((s) => s.claude);
  const claudeUpdate = useSessions((s) => s.claudeUpdate);
  const claudeDefaults = useSessions((s) => s.claudeDefaults.current);
  const outputStyles = useSessions((s) => s.claudeDefaults.outputStyles);
  const sound = useSessions((s) => s.sound);
  const section = useSessions((s) => s.settingsSection);
  const flashRow = useSessions((s) => s.settingsRow);
  const language = useSessions((s) => s.language);
  const terminals = useSessions((s) => s.terminals);
  const terminalsAvailable = useTerminals((s) => s.available);
  const hooksPort = useSessions((s) => s.triggers.hooksPort);
  // a linked phone has only the sections and rows it may change (server/device-scope.ts): never Devices, Keys, the folders…
  // unless the desktop gave it full access: then all of them, as on the computer
  const scope = useSessions((s) => s.scope);
  const onDevice = isDevice(scope);
  const limited = isLimited(scope);
  const appUpdate = useSessions((s) => s.appUpdate);
  const sections = useMemo(() => sectionsShown(scope, SETTINGS_SECTIONS), [scope]);
  const store = useSessions.getState;
  const [query, setQuery] = useState('');
  const content = useRef<HTMLDivElement>(null);
  // the notes and automatons' folders as the page shows paths ("~/Journal"): the server expands "~"
  const [draft, setDraft] = useState<Preferences>(() => ({
    ...preferences, roots: rootsLocked ? roots : preferences.roots, journalFolder: homeRelative(preferences.journalFolder), automataFolder: homeRelative(preferences.automataFolder),
  }));
  const terminal = draft.terminal ?? 'cmd';
  const change = (changes: Partial<Preferences>) => setDraft((current) => ({ ...current, ...changes }));

  // the folders offered are the computer's business
  useEffect(() => { if (!limited) store().send({ t: 'suggestRoots' }); }, [store, limited]);
  // a section the phone no longer has (the desktop took a permission back) gives way to the first one left
  useEffect(() => { if (!sections.includes(section)) store().openSettings(true, sections[0]); }, [sections, section, store]);

  const close = () => store().openSettings(false);
  const words = t.settings.prefs;
  const { status } = useAutosave(draft, (next) => {
    if (!next.roots.length) return t.settings.dialog.noFolder;
    if (!isFullPath(next.journalFolder.trim())) return t.settings.dialog.journalFolderInvalid;
    if (!isAutomataFolder(next.automataFolder)) return t.settings.dialog.automataFolderInvalid;
    // a server older than this page sends no hooksAddress
    if (hooksAddressOf(next.hooksAddress ?? '') === null) return t.settings.dialog.hooksAddressInvalid;
    // the kept sites as typed, one per line (none from a server older than this page): a wrong one is shown, never dropped without a word
    const wrongSite = (next.keptSites ?? []).find((site) => site.trim() && !keptSiteOf(site));
    if (wrongSite !== undefined) return t.settings.dialog.keptSiteInvalid(wrongSite.trim());
    // a phone sends only what it changed of the settings it may change: the server refuses a message with any other
    const changes = changedSettings(scope, preferences, { ...next, keptSites: keptSitesOf(next.keptSites ?? []) });
    if (!Object.keys(changes).length) return null;
    return store().setPreferences(changes) ? null : t.settings.noServer;
  });

  // a row picked in the search palette comes into view, lit for a moment
  useEffect(() => {
    if (flashRow) document.getElementById(`setting-${flashRow}`)?.scrollIntoView({ block: 'center' });
    else content.current?.scrollTo({ top: 0 });
  }, [section, flashRow]);

  const goTo = (next: SettingsSection) => { setQuery(''); store().openSettings(true, next); };

  const matches = useMemo(() => (query.trim() ? settingEntries(scope).filter((entry) => matchesAll(`${entry.label} ${entry.sectionLabel} ${entry.words}`, query)) : null), [query, scope]);

  const setClaude = <K extends keyof ClaudeSettings>(key: K, value: ClaudeSettings[K]) => change({ claude: withSetting(draft.claude, key, value, claudeDefaults[key]) });
  /** Under a Claude Code row that Open Space sets: Claude Code's own value, and the way back to it. */
  const inheritButton = (key: keyof ClaudeSettings, shown: string) => draft.claude[key] !== undefined && (
    <button type="button" className="cp-prefs__inherit" title={words.inheritTitle} onClick={() => setClaude(key, undefined)}>{words.inherit(shown)}</button>
  );
  const onOff = (value: boolean | undefined) => (value === false ? words.off : words.on);

  const row = (id: SettingRow): ReactNode => {
    if (!rowShown(scope, id)) return null;
    const rows = words.rows;
    const flash = flashRow === id;
    const config = CONFIG_LABELS[id];
    const claudeSwitch = CLAUDE_SWITCH_ROWS[id];
    if (claudeSwitch) {
      const [key, Icon] = claudeSwitch;
      const { title, hint } = rows[id as keyof typeof rows] as { title: string; hint: string };
      const value = draft.claude[key] ?? claudeDefaults[key] ?? true;
      return (
        <Row key={id} id={id} flash={flash} icon={<Icon />} title={title} hint={hint} config={config} extra={inheritButton(key, onOff(claudeDefaults[key]))}>
          <Switch checked={value} onChange={(next) => setClaude(key, next)} label={title} />
        </Row>
      );
    }
    const onOffAgent = WORKER_CLIS.find((cli) => workerKey(cli) === id);
    if (onOffAgent) {
      const key = workerKey(onOffAgent);
      const words = rows[key];
      const status = workerStatus[onOffAgent];
      const limit = status === 'ready' ? workerLimit(workerDetails[onOffAgent]) : null;
      const plan = workerDetails[onOffAgent]?.plan;
      const ready = [words.hint, plan && rows.codexWorker.plan(plan), limit && rows.codexWorker.usage(Math.round(limit.percent), rows.codexWorker.window(limit.windowMinutes), resetLabel(limit.resetsAt, new Date()))].filter(Boolean).join(' ');
      return (
        <Row key={id} id={id} flash={flash} icon={onOffAgent === 'gemini' ? <GeminiIcon /> : <AgentIcon />} title={words.title} hint={!status ? words.missing : status === 'signedOut' ? words.signedOut : ready}>
          {limit && <Ring name={words.title} utilization={limit.percent / 100} />}
          {status && <Switch checked={draft[key]} onChange={(on) => change({ [key]: on })} label={words.title} />}
        </Row>
      );
    }
    const modelAgent = WORKER_CLIS.find((cli) => workerModelKey(cli) === id);
    if (modelAgent) {
      const key = workerModelKey(modelAgent);
      const words = rows[key];
      const chosen = draft[key];
      const models = workerDetails[modelAgent]?.models ?? [];
      return !draft[workerKey(modelAgent)] || !workerStatus[modelAgent] ? null : (
        <Row key={id} id={id} flash={flash} icon={<ThinkingIcon />} title={words.title} hint={words.hint}>
          {models.length ? (
            <select aria-labelledby={`setting-${id}-title`} value={chosen} onChange={(e) => change({ [key]: e.target.value })}>
              <option value="">{words.placeholder}</option>
              {models.map((model) => <option key={model.id} value={model.id}>{model.name}</option>)}
              {chosen && !models.some((model) => model.id === chosen) && <option value={chosen}>{chosen}</option>}
            </select>
          ) : <input aria-labelledby={`setting-${id}-title`} maxLength={100} value={chosen} onChange={(e) => change({ [key]: e.target.value })} placeholder={words.placeholder} spellCheck={false} />}
        </Row>
      );
    }
    switch (id) {
      case 'terminalMode': {
        const mode = draft.terminalMode ?? 'external';
        return (
          <Row key={id} id={id} flash={flash} icon={<TerminalIcon />} title={rows.terminalMode.title} hint={terminalsAvailable ? rows.terminalMode.hint : `${rows.terminalMode.hint} ${rows.terminalMode.unavailable}`}>
            <select aria-labelledby={`setting-${id}-title`} value={mode} onChange={(e) => change({ terminalMode: e.target.value as TerminalMode })}>
              {TERMINAL_MODES.map((option) => <option key={option} value={option} disabled={option === 'internal' && !terminalsAvailable && mode !== 'internal'}>{rows.terminalMode.options[option]}</option>)}
            </select>
          </Row>
        );
      }
      case 'terminal': return !IS_WINDOWS ? null : (
        <Row key={id} id={id} flash={flash} icon={<TerminalIcon />} title={rows.terminal.title} hint={rows.terminal.hint}>
          <select aria-labelledby={`setting-${id}-title`} title={terminals.find((choice) => choice.id === terminal)?.path} value={terminal} disabled={!terminals.length} onChange={(e) => change({ terminal: e.target.value as TerminalKind })}>
            {!terminals.some((choice) => choice.id === terminal) && <option value={terminal} disabled>{rows.terminal.unavailable}</option>}
            {terminals.map((choice) => <option key={choice.id} value={choice.id}>{choice.name}</option>)}
          </select>
        </Row>
      );
      case 'language': return (
        <Row key={id} id={id} flash={flash} icon={<LanguageIcon />} title={rows.language.title} hint={rows.language.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.language ?? language} onChange={(e) => change({ language: e.target.value as Language })}>
            {LANGUAGES.map((option) => <option key={option} value={option} lang={option}>{LANGUAGE_NAMES[option]}</option>)}
          </select>
        </Row>
      );
      case 'timeFormat': return (
        <Row key={id} id={id} flash={flash} icon={<ClockIcon />} title={rows.timeFormat.title} hint={rows.timeFormat.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.timeFormat} onChange={(e) => change({ timeFormat: e.target.value as Preferences['timeFormat'] })}>
            {TIME_FORMATS.map((format) => <option key={format} value={format}>{rows.timeFormat.options[format]}</option>)}
          </select>
        </Row>
      );
      case 'reduceMotion': return (
        <Row key={id} id={id} flash={flash} icon={<ActivityIcon />} title={rows.reduceMotion.title} hint={rows.reduceMotion.hint} config={config}>
          <Switch checked={draft.reduceMotion} onChange={(reduceMotion) => change({ reduceMotion })} label={rows.reduceMotion.title} />
        </Row>
      );
      case 'threadFont': return (
        <Row key={id} id={id} flash={flash} icon={<TypeIcon />} title={rows.threadFont.title} hint={rows.threadFont.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.threadFont} onChange={(e) => change({ threadFont: e.target.value as Preferences['threadFont'] })}>
            {THREAD_FONTS.map((font) => <option key={font} value={font}>{rows.threadFont.options[font]}</option>)}
          </select>
        </Row>
      );
      case 'windowStyle': return (
        <Row key={id} id={id} flash={flash} wide icon={<PaletteIcon />} title={rows.windowStyle.title} hint={rows.windowStyle.hint}>
          <StylePicker windowStyle={draft.windowStyle} customStyles={draft.customStyles ?? []} customStyleId={draft.customStyleId} styleOverrides={draft.styleOverrides ?? {}} onChange={change} />
        </Row>
      );
      case 'terminalThread': return (
        <Row key={id} id={id} flash={flash} icon={<TerminalIcon />} title={rows.terminalThread.title} hint={rows.terminalThread.hint}>
          <Switch checked={draft.terminalThread} onChange={(terminalThread) => change({ terminalThread })} label={rows.terminalThread.title} />
        </Row>
      );
      case 'tagColors': return (
        <Row key={id} id={id} flash={flash} icon={<TagIcon />} title={rows.tagColors.title} hint={rows.tagColors.hint}>
          <Switch checked={draft.tagColors} onChange={(tagColors) => change({ tagColors })} label={rows.tagColors.title} />
        </Row>
      );
      case 'timestamps': return (
        <Row key={id} id={id} flash={flash} icon={<MessageIcon />} title={rows.timestamps.title} hint={rows.timestamps.hint} config={config}>
          <Switch checked={draft.timestamps} onChange={(timestamps) => change({ timestamps })} label={rows.timestamps.title} />
        </Row>
      );
      case 'detailedActions': return (
        <Row key={id} id={id} flash={flash} icon={<DiffIcon />} title={rows.detailedActions.title} hint={rows.detailedActions.hint}>
          <Switch checked={draft.detailedActions} onChange={(detailedActions) => change({ detailedActions })} label={rows.detailedActions.title} />
        </Row>
      );
      case 'turnDuration': return (
        <Row key={id} id={id} flash={flash} icon={<TimerIcon />} title={rows.turnDuration.title} hint={rows.turnDuration.hint} config={config}>
          <Switch checked={draft.turnDuration} onChange={(turnDuration) => change({ turnDuration })} label={rows.turnDuration.title} />
        </Row>
      );
      case 'effort': return (
        <Row key={id} id={id} flash={flash} icon={<GaugeIcon />} title={rows.effort.title} hint={rows.effort.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.effort} onChange={(e) => change({ effort: e.target.value as Preferences['effort'] })}>
            <option value="">{rows.effort.auto}</option>
            {EFFORTS.map((effort) => <option key={effort} value={effort}>{capitalized(t.composer.tune.efforts[effort])}</option>)}
          </select>
        </Row>
      );
      case 'outputStyle': {
        const styleName = (style: string | undefined) => (!style || style === 'default' ? rows.outputStyle.default : style);
        const styles = draft.claude.outputStyle && !outputStyles.includes(draft.claude.outputStyle) ? [...outputStyles, draft.claude.outputStyle] : outputStyles;
        return (
          <Row key={id} id={id} flash={flash} icon={<NotesIcon />} title={rows.outputStyle.title} hint={rows.outputStyle.hint} config={config}>
            <select aria-labelledby={`setting-${id}-title`} value={draft.claude.outputStyle ?? ''} onChange={(e) => setClaude('outputStyle', e.target.value || undefined)}>
              <option value="">{words.inherit(styleName(claudeDefaults.outputStyle))}</option>
              {styles.map((style) => <option key={style} value={style}>{styleName(style)}</option>)}
            </select>
          </Row>
        );
      }
      case 'responseLanguage': return (
        <Row key={id} id={id} flash={flash} icon={<LanguageIcon />} title={rows.responseLanguage.title} hint={rows.responseLanguage.hint} config={config}>
          <input
            aria-labelledby={`setting-${id}-title`} value={draft.claude.language ?? ''} maxLength={40} spellCheck={false}
            onChange={(e) => change({ claude: withSetting(draft.claude, 'language', e.target.value.trim() ? e.target.value : undefined, undefined) })}
            placeholder={claudeDefaults.language ?? rows.responseLanguage.english}
          />
        </Row>
      );
      case 'promptSuggestions': return (
        <Row key={id} id={id} flash={flash} icon={<KeyboardIcon />} title={rows.promptSuggestions.title} hint={rows.promptSuggestions.hint} config={config}>
          <Switch checked={draft.promptSuggestions} onChange={(promptSuggestions) => change({ promptSuggestions })} label={rows.promptSuggestions.title} />
        </Row>
      );
      case 'idleCompact': return (
        <Row key={id} id={id} flash={flash} icon={<TimerIcon />} title={rows.idleCompact.title} hint={rows.idleCompact.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.idleCompact} onChange={(e) => change({ idleCompact: Number(e.target.value) })}>
            {IDLE_COMPACT_MINUTES.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.idleCompact.after(minutes) : rows.idleCompact.off}</option>)}
          </select>
        </Row>
      );
      case 'cacheTimer': return (
        <Row key={id} id={id} flash={flash} icon={<CacheIcon />} title={rows.cacheTimer.title} hint={rows.cacheTimer.hint}>
          <Switch checked={draft.cacheTimer} onChange={(cacheTimer) => change({ cacheTimer })} label={rows.cacheTimer.title} />
        </Row>
      );
      // the timer's own choices, off while it is
      case 'cacheTtl': return (
        <Row key={id} id={id} flash={flash} icon={<TimerIcon />} title={rows.cacheTtl.title} hint={rows.cacheTtl.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheTtl} onChange={(e) => change({ cacheTtl: e.target.value as Preferences['cacheTtl'] })}>
            {CACHE_TTL_CHOICES.map((ttl) => <option key={ttl} value={ttl}>{rows.cacheTtl.options[ttl]}</option>)}
          </select>
        </Row>
      );
      case 'cacheLead': return (
        <Row key={id} id={id} flash={flash} icon={<BellIcon muted={false} />} title={rows.cacheLead.title} hint={rows.cacheLead.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheLead} onChange={(e) => change({ cacheLead: Number(e.target.value) })}>
            {CACHE_LEADS.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.cacheLead.before(minutes) : rows.cacheLead.auto}</option>)}
          </select>
        </Row>
      );
      case 'cacheCostLimit': return (
        <Row key={id} id={id} flash={flash} icon={<CostIcon />} title={rows.cacheCostLimit.title} hint={rows.cacheCostLimit.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheCostLimit} onChange={(e) => change({ cacheCostLimit: Number(e.target.value) })}>
            {CACHE_COST_LIMITS.map((dollars) => <option key={dollars} value={dollars}>{formatDollars(dollars)}</option>)}
          </select>
        </Row>
      );
      case 'cacheCostStyle': return (
        <Row key={id} id={id} flash={flash} icon={<GaugeIcon />} title={rows.cacheCostStyle.title} hint={rows.cacheCostStyle.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheCostStyle} onChange={(e) => change({ cacheCostStyle: e.target.value as Preferences['cacheCostStyle'] })}>
            {CACHE_COST_STYLES.map((style) => <option key={style} value={style}>{rows.cacheCostStyle.options[style]}</option>)}
          </select>
        </Row>
      );
      case 'workflowSize': return (
        <Row key={id} id={id} flash={flash} icon={<CrewIcon />} title={rows.workflowSize.title} hint={rows.workflowSize.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.claude.workflowSizeGuideline ?? ''} onChange={(e) => setClaude('workflowSizeGuideline', (e.target.value || undefined) as ClaudeSettings['workflowSizeGuideline'])}>
            <option value="">{words.inherit(rows.workflowSize.options[claudeDefaults.workflowSizeGuideline ?? 'medium'])}</option>
            {WORKFLOW_SIZES.map((size) => <option key={size} value={size}>{rows.workflowSize.options[size]}</option>)}
          </select>
        </Row>
      );
      case 'inbound': return (
        <Row key={id} id={id} flash={flash} icon={<InboxIcon />} title={rows.inbound.title} hint={rows.inbound.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.claude.crossSessionInbound ?? ''} onChange={(e) => setClaude('crossSessionInbound', (e.target.value || undefined) as ClaudeSettings['crossSessionInbound'])}>
            <option value="">{words.inherit(rows.inbound.options[claudeDefaults.crossSessionInbound ?? 'default'])}</option>
            {INBOUND_POLICIES.map((policy) => <option key={policy} value={policy}>{rows.inbound.options[policy]}</option>)}
          </select>
        </Row>
      );
      case 'sound': return (
        <Row key={id} id={id} flash={flash} icon={<SoundIcon muted={!sound} />} title={rows.sound.title} hint={rows.sound.hint}>
          <Switch checked={sound} onChange={() => store().toggleSound()} label={rows.sound.title} />
        </Row>
      );
      case 'notifications': return (
        <Row key={id} id={id} flash={flash} icon={<BellIcon muted={!draft.notifications} />} title={rows.notifications.title} hint={rows.notifications.hint} config={config}>
          <Switch checked={draft.notifications} onChange={(notifications) => change({ notifications })} label={rows.notifications.title} />
        </Row>
      );
      case 'pushPhone': return <PushPhoneRow key={id} id={id} flash={flash} />;
      case 'copyOnSelect': return (
        <Row key={id} id={id} flash={flash} icon={<CopyIcon />} title={rows.copyOnSelect.title} hint={rows.copyOnSelect.hint} config={config}>
          <Switch checked={draft.copyOnSelect} onChange={(copyOnSelect) => change({ copyOnSelect })} label={rows.copyOnSelect.title} />
        </Row>
      );
      case 'model': return (
        <Row key={id} id={id} flash={flash} icon={<SparklesIcon />} title={rows.model.title} hint={rows.model.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.model} onChange={(e) => change({ model: e.target.value })}>
            {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </Row>
      );
      case 'permissions': return (
        <Row key={id} id={id} flash={flash} icon={<TuneIcon />} title={rows.permissions.title} hint={rows.permissions.hint} config={config}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.permissionMode} onChange={(e) => change({ permissionMode: e.target.value as Preferences['permissionMode'] })}>
            {PERMISSION_MODES.map((mode) => <option key={mode} value={mode}>{modeLabel(mode)}</option>)}
          </select>
        </Row>
      );
      case 'remoteByDefault': return (
        <Row key={id} id={id} flash={flash} icon={<PhoneIcon />} title={rows.remoteByDefault.title} hint={rows.remoteByDefault.hint}>
          <Switch checked={draft.remoteByDefault} onChange={(remoteByDefault) => change({ remoteByDefault })} label={rows.remoteByDefault.title} />
        </Row>
      );
      case 'pipelineNews': return (
        <Row key={id} id={id} flash={flash} icon={<PipelineIcon />} title={rows.pipelineNews.title} hint={rows.pipelineNews.hint}>
          <Switch checked={draft.pipelineNews} onChange={(pipelineNews) => change({ pipelineNews })} label={rows.pipelineNews.title} />
        </Row>
      );
      case 'providerFallback': return (
        <Row key={id} id={id} flash={flash} icon={<AgentIcon />} title={rows.providerFallback.title} hint={rows.providerFallback.hint}>
          <Switch checked={draft.providerFallback} onChange={(providerFallback) => change({ providerFallback })} label={rows.providerFallback.title} />
        </Row>
      );
      case 'providerFallbackOrder': {
        const found = WORKER_CLIS.filter((cli) => workerStatus[cli]);
        const first = draft.providerFallbackOrder.find((cli) => found.includes(cli)) ?? found[0];
        return found.length < 2 ? null : (
          <Row key={id} id={id} flash={flash} icon={<AgentIcon />} title={rows.providerFallbackOrder.title} hint={rows.providerFallbackOrder.hint}>
            <select aria-labelledby={`setting-${id}-title`} value={first} onChange={(e) => change({ providerFallbackOrder: fallbackOrder(e.target.value) })}>
              {found.map((cli) => <option key={cli} value={cli}>{PROVIDER_NAMES[cli]}</option>)}
            </select>
          </Row>
        );
      }
      case 'autoTag': return (
        <Row key={id} id={id} flash={flash} icon={<TagIcon />} title={rows.autoTag.title} hint={rows.autoTag.hint}>
          <Switch checked={draft.autoTag} onChange={(autoTag) => change({ autoTag })} label={rows.autoTag.title} />
        </Row>
      );
      case 'autoTagRule': return !draft.autoTag ? null : (
        <Row key={id} id={id} flash={flash} wide icon={<TagIcon />} title={rows.autoTagRule.title} hint={rows.autoTagRule.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={2} maxLength={300} value={draft.autoTagRule} onChange={(e) => change({ autoTagRule: e.target.value })} placeholder={rows.autoTagRule.placeholder} />
        </Row>
      );
      case 'agentNote': return (
        <Row key={id} id={id} flash={flash} wide icon={<AgentIcon />} title={rows.agentNote.title} hint={rows.agentNote.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={3} maxLength={600} value={draft.agentNote} onChange={(e) => change({ agentNote: e.target.value })} placeholder={t.settings.habits.agentNotePlaceholder} />
        </Row>
      );
      case 'isolate': return (
        <Row key={id} id={id} flash={flash} icon={<BranchIcon />} title={rows.isolate.title} hint={rows.isolate.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.isolate} onChange={(e) => change({ isolate: e.target.value as Preferences['isolate'] })}>
            {ISOLATE_MODES.map((mode) => <option key={mode} value={mode}>{rows.isolate.options[mode]}</option>)}
          </select>
        </Row>
      );
      case 'accountsBrowser': return (
        <Row key={id} id={id} flash={flash} icon={<GlobeIcon />} title={rows.accountsBrowser.title} hint={rows.accountsBrowser.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.accountsBrowser} onChange={(e) => change({ accountsBrowser: e.target.value as Preferences['accountsBrowser'] })}>
            {ACCOUNTS_BROWSERS.map((browser) => <option key={browser} value={browser}>{rows.accountsBrowser.options[browser]}</option>)}
          </select>
        </Row>
      );
      case 'keptSites': return (
        <Row key={id} id={id} flash={flash} wide icon={<LockIcon />} title={rows.keptSites.title} hint={rows.keptSites.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={3} value={(draft.keptSites ?? []).join('\n')} onChange={(e) => change({ keptSites: e.target.value.split('\n') })} placeholder={rows.keptSites.placeholder} spellCheck={false} autoCapitalize="none" />
        </Row>
      );
      case 'autoPip': return (
        <Row key={id} id={id} flash={flash} icon={<PipIcon />} title={rows.autoPip.title} hint={rows.autoPip.hint}>
          <Switch checked={draft.autoPip} onChange={(autoPip) => change({ autoPip })} label={rows.autoPip.title} />
        </Row>
      );
      case 'agentCursor': return (
        <Row key={id} id={id} flash={flash} icon={<CursorIcon />} title={rows.agentCursor.title} hint={rows.agentCursor.hint}>
          <Switch checked={draft.agentCursor} onChange={(agentCursor) => change({ agentCursor })} label={rows.agentCursor.title} />
        </Row>
      );
      case 'roots': return (
        <Row key={id} id={id} flash={flash} wide icon={<FolderIcon />} title={rows.roots.title} hint={rows.roots.hint}>
          <FoldersPicker
            roots={draft.roots} onRoots={(next) => change({ roots: next })} defaultFolder={draft.defaultFolder}
            onDefaultFolder={(defaultFolder) => change({ defaultFolder })} suggestions={suggestions} locked={rootsLocked} withDefault={false}
          />
        </Row>
      );
      case 'defaultFolder': return (
        <Row key={id} id={id} flash={flash} icon={<TerminalIcon />} title={rows.defaultFolder.title} hint={rows.defaultFolder.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.roots.includes(draft.defaultFolder) ? draft.defaultFolder : draft.roots[0]} onChange={(e) => change({ defaultFolder: e.target.value })} disabled={draft.roots.length < 2}>
            {draft.roots.map((root) => <option key={root} value={root}>{homeRelative(root)}</option>)}
          </select>
        </Row>
      );
      case 'theme': return (
        <Row key={id} id={id} flash={flash} icon={<PaletteIcon />} title={rows.theme.title} hint={rows.theme.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.theme} onChange={(e) => change({ theme: e.target.value as RoomTheme })}>
            {ROOM_THEMES.map((theme) => <option key={theme} value={theme}>{rows.theme.options[theme]}</option>)}
          </select>
        </Row>
      );
      case 'festivals': return (
        <Row key={id} id={id} flash={flash} icon={<FestivalIcon />} title={rows.festivals.title} hint={rows.festivals.hint}>
          <Switch checked={draft.festivals} onChange={(festivals) => change({ festivals })} label={rows.festivals.title} />
        </Row>
      );
      case 'officeLife': return (
        <Row key={id} id={id} flash={flash} icon={<CoffeeIcon />} title={rows.officeLife.title} hint={rows.officeLife.hint}>
          <Switch checked={draft.officeLife} onChange={(officeLife) => change({ officeLife })} label={rows.officeLife.title} />
        </Row>
      );
      case 'hideNames': return (
        <Row key={id} id={id} flash={flash} icon={<TagIcon />} title={rows.hideNames.title} hint={rows.hideNames.hint}>
          <Switch checked={draft.hideNames === true} onChange={(hideNames) => change({ hideNames })} label={rows.hideNames.title} />
        </Row>
      );
      case 'previewFestival': return (
        <Row key={id} id={id} flash={flash} icon={<CalendarIcon />} title={rows.previewFestival.title} hint={rows.previewFestival.hint}>
          <PreviewFestival labelledBy={`setting-${id}-title`} />
        </Row>
      );
      case 'previewHour': return (
        <Row key={id} id={id} flash={flash} icon={<ClockIcon />} title={rows.previewHour.title} hint={rows.previewHour.hint}>
          <PreviewHour labelledBy={`setting-${id}-title`} />
        </Row>
      );
      case 'crew': return (
        <Row key={id} id={id} flash={flash} icon={<CrewIcon />} title={rows.crew.title} hint={rows.crew.hint}>
          <button type="button" className="cp-button" onClick={() => { close(); store().openCrew(true); }}>{rows.crew.action}</button>
        </Row>
      );
      case 'automata': return (
        <Row key={id} id={id} flash={flash} icon={<AutomatonIcon />} title={rows.automata.title} hint={rows.automata.hint}>
          <button type="button" className="cp-button" onClick={() => { close(); store().openAutomata(true); }}>{rows.automata.action}</button>
        </Row>
      );
      case 'automataPaused': return (
        <Row key={id} id={id} flash={flash} icon={<PauseIcon />} title={rows.automataPaused.title} hint={rows.automataPaused.hint}>
          <Switch checked={draft.automataPaused} onChange={(automataPaused) => change({ automataPaused })} label={rows.automataPaused.title} />
        </Row>
      );
      case 'runPermissionMinutes': return (
        <Row key={id} id={id} flash={flash} icon={<TimerIcon />} title={rows.runPermissionMinutes.title} hint={rows.runPermissionMinutes.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.runPermissionMinutes} onChange={(e) => change({ runPermissionMinutes: Number(e.target.value) })}>
            {RUN_PERMISSION_MINUTES.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.runPermissionMinutes.after(minutes) : rows.runPermissionMinutes.off}</option>)}
          </select>
        </Row>
      );
      case 'hooksAddress': return (
        <Row key={id} id={id} flash={flash} wide icon={<WebhookIcon />} title={rows.hooksAddress.title} hint={rows.hooksAddress.hint}>
          <input aria-labelledby={`setting-${id}-title`} value={draft.hooksAddress ?? ''} onChange={(e) => change({ hooksAddress: e.target.value })} placeholder="https://hooks.example.com" spellCheck={false} />
          {hooksPort === null ? <p className="cp-trigger__note">{rows.hooksAddress.closed}</p> : (
            <div className="cp-hooks-guide">
              <p className="cp-trigger__note">{rows.hooksAddress.guide(hooksPort)}</p>
              <ul className="cp-hooks-guide__options">
                <li>
                  <p className="cp-trigger__note"><strong>ngrok</strong> · {rows.hooksAddress.ngrok}</p>
                  <Copyable text={`ngrok http --url=${rows.hooksAddress.ngrokDomain} ${hooksPort}`} />
                </li>
                <li>
                  <p className="cp-trigger__note"><strong>Cloudflare</strong> · {rows.hooksAddress.cloudflare} <code>http://localhost:{hooksPort}</code></p>
                </li>
                <li>
                  <p className="cp-trigger__note"><strong>{rows.hooksAddress.quickName}</strong> · {rows.hooksAddress.quick}</p>
                  <Copyable text={`cloudflared tunnel --url http://localhost:${hooksPort}`} />
                </li>
              </ul>
            </div>
          )}
        </Row>
      );
      // phone access lives in Devices, which a linked phone has none of without full access
      case 'phoneAccess': return (
        <Row key={id} id={id} flash={flash} icon={<PhoneIcon />} title={rows.phoneAccess.title} hint={rows.phoneAccess.hint}>
          {!limited && <button type="button" className="cp-button" onClick={() => goTo('devices')}>{rows.phoneAccess.open}</button>}
        </Row>
      );
      case 'tailscaleTrust': return (
        <Row key={id} id={id} flash={flash} icon={<PhoneIcon />} title={rows.tailscaleTrust.title} hint={rows.tailscaleTrust.hint}>
          <Switch checked={draft.tailscaleTrust} onChange={(tailscaleTrust) => change({ tailscaleTrust })} label={rows.tailscaleTrust.title} />
        </Row>
      );
      case 'journalFolder': return (
        <Row key={id} id={id} flash={flash} wide icon={<NotesIcon />} title={rows.journalFolder.title} hint={rows.journalFolder.hint}>
          <input aria-labelledby={`setting-${id}-title`} title={preferences.journalFolder} value={draft.journalFolder} onChange={(e) => change({ journalFolder: e.target.value })} spellCheck={false} />
        </Row>
      );
      case 'automataFolder': return (
        <Row key={id} id={id} flash={flash} wide icon={<AutomatonIcon />} title={rows.automataFolder.title} hint={rows.automataFolder.hint}>
          <input aria-labelledby={`setting-${id}-title`} title={preferences.automataFolder || undefined} value={draft.automataFolder} onChange={(e) => change({ automataFolder: e.target.value })} placeholder={t.settings.dialog.automataFolderPlaceholder} spellCheck={false} />
        </Row>
      );
      case 'version': return (
        <Row key={id} id={id} flash={flash} icon={<SparklesIcon />} title={rows.version.title} hint={limited ? undefined : rows.version.hint}>
          <span className="cp-prefs__value">{__APP_VERSION__}</span>
          {/* a phone with full access drives the Mac app's update, when the server runs in it (it says how its update goes) */}
          {(IN_APP || (onDevice && !limited && appUpdate)) && <AppUpdateAction />}
        </Row>
      );
      case 'claude': return (
        <Row key={id} id={id} flash={flash} icon={<TerminalIcon />} title={rows.claude.title} hint={claude?.found ? claude.path && homeRelative(claude.path) : rows.claude.missing}>
          <span className="cp-prefs__value">{claude?.found ? rows.claude.found(claude.version ?? '') : '-'}</span>
          {claude?.found && can(scope, 'updateClaude') && (
            <CheckButton
              busy={claudeUpdate?.state === 'checking'}
              done={claudeUpdate?.state === 'upToDate' ? words.update.upToDate : claudeUpdate?.state === 'updated' ? words.update.updated : undefined}
              failure={claudeUpdate?.state === 'failed' ? claudeUpdate.text : undefined} onClick={() => store().updateClaude()}
            />
          )}
        </Row>
      );
      case 'links': return (
        <Row key={id} id={id} flash={flash} icon={<ChangelogIcon />} title={rows.links.title}>
          <span className="cp-prefs__links">
            <button type="button" className="cp-button" onClick={() => { close(); store().openShowcase('whatsNew'); }}>{t.showcase.whatsNew.reopen}</button>
            {/* the tour shows the computer's layout */}
            {!onDevice && <button type="button" className="cp-button" onClick={() => { close(); store().openShowcase('tour'); }}>{t.showcase.whatsNew.tour}</button>}
            <a className="cp-button" href={`${REPOSITORY}/releases`} target="_blank" rel="noreferrer">{rows.links.changelog} <ExternalLinkIcon /></a>
            <a className="cp-button" href={REPOSITORY} target="_blank" rel="noreferrer">{rows.links.source} <ExternalLinkIcon /></a>
          </span>
        </Row>
      );
      case 'dockApp': return IN_APP || !IS_MAC ? null : (
        <Row key={id} id={id} flash={flash} icon={<DeskIcon />} title={rows.dockApp.title} hint={rows.dockApp.hint}>{null}</Row>
      );
    }
  };

  /** What a section shows: its groups of rows, or the usage view, or the shortcuts. */
  const body = (shown: SettingsSection) => {
    if (shown === 'usage') return <UsagePanel />;
    if (shown === 'keys') return <KeysPanel />;
    if (shown === 'accounts') return <AccountsPanel />;
    if (shown === 'devices') return limited ? null : <DevicesPanel wanted={draft} change={change} />;
    if (shown === 'shortcuts') return <Shortcuts />;
    if (shown === 'logs') return <LogsPanel />;
    const groups = (LAYOUT[shown] ?? []).filter(([, rows]) => rows.some((id) => rowShown(scope, id))).map(([group, rows]) => (
      <section key={group} className="cp-prefs__group" aria-label={words.groups[group]}>
        {((LAYOUT[shown]?.length ?? 0) > 1 || shown === 'connections') && <h4 className="cp-prefs__group-title">{words.groups[group]}</h4>}
        <div className="cp-prefs__card">{rows.map(row)}</div>
      </section>
    ));
    return shown === 'connections' && !limited ? <>{groups}<ConnectionsGroups /><ForgesGroup /><AccessGroup /></> : groups;
  };

  const SectionIcon = SECTION_ICONS[section];
  return (
    <Modal title={t.settings.dialog.title} onClose={close} look="panel">
      <div className="cp-prefs">
        <aside className="cp-prefs__side">
          <div className="cp-prefs__brand"><SettingsIcon /><span>{t.settings.dialog.title}</span></div>
          <label className="cp-prefs__search">
            <SearchIcon />
            <span className="cp-sr-only">{words.search}</span>
            <input id="settings-search" type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={words.search} spellCheck={false} />
          </label>
          <nav className="cp-prefs__menu" aria-label={words.menu}>
            {sections.map((id) => {
              const Icon = SECTION_ICONS[id];
              return (
                <button key={id} type="button" aria-current={!matches && id === section ? 'page' : undefined} onClick={() => goTo(id)}>
                  <Icon /><span>{words.sections[id]}</span>
                </button>
              );
            })}
          </nav>
          <div className="cp-prefs__foot">
            <SaveNote status={status} />
            <span className="cp-prefs__version">Open Space {__APP_VERSION__}</span>
          </div>
        </aside>
        <div className="cp-prefs__main">
          <header className="cp-prefs__head">
            {matches ? (
              <div><h3>{words.search}</h3></div>
            ) : (
              <>
                <span className="cp-prefs__head-icon"><SectionIcon /></span>
                <div><h3>{words.sections[section]}</h3><p>{words.intros[section]}</p></div>
              </>
            )}
            <button type="button" className="cp-icon-button cp-prefs__close cp-own-close" aria-label={t.settings.close} title={t.settings.close} onClick={close}><CloseIcon /></button>
          </header>
          <div className="cp-prefs__content" ref={content} data-section={matches ? 'search' : section}>
            {!matches && <>{section !== 'about' && <AppUpdateBanner />}<UpdateBanner /></>}
            {matches ? (
              matches.length ? sections.filter((id) => matches.some((entry) => entry.section === id)).map((id) => {
                const found = matches.filter((entry) => entry.section === id);
                const whole = found.some((entry) => entry.row === id);
                return (
                  <section key={id} className="cp-prefs__group" aria-label={words.sections[id]}>
                    <h4 className="cp-prefs__group-title">{words.sections[id]}</h4>
                    {whole ? (
                      <div className="cp-prefs__card">
                        <Row id={id} icon={(() => { const Icon = SECTION_ICONS[id]; return <Icon />; })()} title={words.sections[id]} hint={words.intros[id]}>
                          <button type="button" className="cp-button" onClick={() => goTo(id)}>{words.open}</button>
                        </Row>
                      </div>
                    ) : <div className="cp-prefs__card">{found.map((entry) => row(entry.row as SettingRow))}</div>}
                  </section>
                );
              }) : <p className="cp-prefs__empty">{words.noMatch(query.trim())}</p>
            ) : body(section)}
          </div>
        </div>
      </div>
    </Modal>
  );
}
