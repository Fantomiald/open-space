import { useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { LANGUAGES, type Language } from '../../shared/i18n.ts';
import { isAutomataFolder } from '../../shared/automata.ts';
import { isFullPath } from '../../shared/paths.ts';
import { hooksAddressOf } from '../../shared/triggers.ts';
import { AgreedAppsRow } from './AgreedAppsRow.tsx';
import { keptSiteOf, keptSitesOf } from '../../shared/browser.ts';
import { TERMINAL_MODES, type TerminalKind, type TerminalMode } from '../../shared/terminal.ts';
import { useTerminals } from '../state/terminals.ts';
import { IS_MAC, IS_WINDOWS } from '../lib/platform.ts';
import { INBOUND_POLICIES, WORKFLOW_SIZES, type ClaudeSettings, type ClaudeSwitch } from '../../shared/claude-settings.ts';
import { BannerPicker } from './BannerPicker.tsx';
import { BannerStudio } from './BannerStudio.tsx';
import { StylePicker } from './StylePicker.tsx';
import { PanelOpacityRow, useWallpaperPreview, WallpaperRow, WallpaperVersionRow } from './Wallpaper.tsx';
import { BANNER_PLACES, CLEAN_WORKTREES_DAYS, GIT_MODELS, isBranchPrefix, isWorktreesFolder, MAX_BRANCH_PREFIX, SEND_KEYS, THREAD_SIZES, THREAD_WIDTHS } from '../../shared/app-preferences.ts';
import { worktreeNames } from '../../shared/worktrees.ts';
import { ACCOUNTS_BROWSERS, CACHE_COST_LIMITS, CACHE_COST_STYLES, CACHE_LEADS, CACHE_TTL_CHOICES, EFFORTS, SESSION_LAYOUTS, QUIET_TABS_DAYS, THREAD_FONTS, IDLE_COMPACT_MINUTES, ISOLATE_MODES, PERMISSION_MODES, RUN_PERMISSION_MINUTES, TIME_FORMATS, GIT_STYLES, workerKey, workerModelKey, type Preferences } from '../../shared/protocol.ts';
import { matchesAll } from '../../shared/search.ts';
import { t } from '../i18n/index.ts';
import { formatDollars, homeRelative } from '../lib/format.ts';
import { modeLabel, models } from '../state/labels.ts';
import { outdatedSessions, selectOutdatedCount, SETTINGS_SECTIONS, useSessions, type SettingsSection } from '../state/sessions.ts';
import { isOfClaudeCode, rowShown, sectionsShown, settingEntries, type SettingRow } from '../state/settings-index.ts';
import { changedSettings, isDevice, isLimited } from '../state/scope.ts';
import {
  ChevronRightIcon, LayersIcon, AutomatonIcon, BranchIcon, DownloadIcon, ChartIcon, CloseIcon, FolderIcon, GlobeIcon, InfoIcon, ItsMeIcon, KeyIcon, KeyboardIcon, LogsIcon, MemoryIcon, WorktreesIcon, SearchIcon,
  SettingsIcon, PaletteIcon, PhoneIcon, SparklesIcon, StarIcon, TerminalIcon, TuneIcon, BackIcon,
} from './Icons.tsx';
import { Copyable } from './Copyable.tsx';
import { AccountsPanel } from './Accounts.tsx';
import { AppUpdateAction } from './AppUpdateAction.tsx';
import { BUILT_IN_CLIS } from '../../shared/providers.ts';
import { AccountDialog } from './AccountDialog.tsx';
import { NoticeBand } from './Notices.tsx';
import { FoldersPicker, LANGUAGE_NAMES } from './PreferenceFields.tsx';
import { SaveNote } from './SaveNote.tsx';
import { Shortcuts } from './Shortcuts.tsx';
import { AccessGroup, ForgesGroup } from './ConnectionsPage.tsx';
import { MessengersGroup } from './Messengers.tsx';
import { CreateButton, Group, SheetHead } from './Group.tsx';
import { SearchField } from './SearchField.tsx';
import { LookPreview } from './LookPreview.tsx';
import { Switch } from './Switch.tsx';
import { UsagePanel } from './UsagePanel.tsx';
import { KeysPanel } from './KeysPanel.tsx';
import { LogsPanel, LogsTools } from './LogsPanel.tsx';
import { MemoryPanel } from './MemoryPanel.tsx';
import { DevicesPanel } from './DevicesPanel.tsx';
import { PushPhoneRow } from './PushPhoneRow.tsx';
import { followedFolders } from '../state/settings-follow.ts';
import { useAutosave } from './useAutosave.ts';
import { useCan } from './useCan.ts';
import { Block, Choice, EmptyState, Row } from './PrefsRow.tsx';
import { LiveSessions } from './LiveSessions.tsx';
import { TagRules } from './TagRules.tsx';
import { NO_RULES } from '../../shared/tag-rules.ts';
import { markStarred } from './StarPrompt.tsx';
import { IntroReplay } from './Intro.tsx';
import { SavedTags } from './SavedTags.tsx';
import { ProjectScripts } from './ProjectScripts.tsx';
import { AboutHero, AboutMore, AboutPrograms, AgentsCheckup, ToolsCheckup } from './Checkup.tsx';
import { MERGE_METHODS } from '../../shared/git.ts';
import { TAG_FALLBACKS } from '../../shared/tags.ts';

export const REPOSITORY = 'https://github.com/Fantomiald/snowkite';

/** The rows of the agents, kept in Settings > Accounts itself: a search finds them and opens that section. */
const ACCOUNT_ROWS: ReadonlySet<string> = new Set([...BUILT_IN_CLIS.flatMap((cli) => [workerKey(cli), workerModelKey(cli)]), 'agents', 'defaultProvider', 'providerFallback', 'providerFallbackOrder', 'imageAgent', 'imageRelay']);

const CACHE_ROWS: ReadonlySet<SettingRow> = new Set(['cacheTtl', 'cacheLead', 'cacheCostLimit', 'cacheCostStyle']);
const WORKFLOW_ROWS: ReadonlySet<SettingRow> = new Set(['ultracodeKeyword', 'workflowSize']);

const SECTION_ICONS: Record<SettingsSection, () => ReactNode> = {
  worktrees: WorktreesIcon, browser: GlobeIcon,
  general: SettingsIcon, sessions: TuneIcon, memory: MemoryIcon, tags: LayersIcon, git: BranchIcon, claude: TerminalIcon, accounts: ItsMeIcon, folders: FolderIcon, office: PaletteIcon, connections: AutomatonIcon, devices: PhoneIcon, keys: KeyIcon, usage: ChartIcon, shortcuts: KeyboardIcon, logs: LogsIcon, about: InfoIcon,
};

const PLAIN_SECTIONS: ReadonlySet<SettingsSection> = new Set(['usage', 'keys', 'logs', 'memory']);

const NAV: readonly (readonly [keyof typeof t.settings.prefs.navGroups | null, readonly SettingsSection[]])[] = [
  [null, ['general', 'office', 'shortcuts']],
  ['agents', ['sessions', 'memory', 'claude', 'browser', 'tags']],
  ['code', ['folders', 'worktrees', 'git']],
  ['access', ['accounts', 'keys', 'devices', 'connections']],
  ['follow', ['usage', 'logs', 'about']],
];

type GroupId = keyof typeof t.settings.prefs.groups;
/** The rows of each section, by group, in the order shown. */
const LAYOUT: Readonly<Partial<Record<SettingsSection, readonly (readonly [GroupId, readonly SettingRow[]])[]>>> = {
  general: [
    ['locale', ['language', 'timeFormat']], ['input', ['sendKey', 'copyOnSelect', 'nextAfterAnswer']],
    ['news', ['notifyAsks', 'notifyDone', 'notifyErrors']], ['alerts', ['notifications', 'sound', 'pushPhone', 'absenceRecap']],
    ['system', ['keepAwake', 'lidAwake', 'confirmQuit', 'notch', 'notchOpens', 'notchSize', 'terminalMode', ...(IS_WINDOWS ? ['terminal'] as const : [])]],
  ],
  office: [
    ['theme', ['windowStyle']], ['wallpaper', ['wallpaper', 'wallpaperVersion', 'panelOpacity']], ['text', ['threadFont', 'threadSize', 'threadWidth', 'terminalThread', 'timestamps', 'turnDuration', 'detailedActions']],
    ['banner', ['aquarium', 'bannerPlace']], ['openSessions', ['sessionLayout', 'tabsBySection', 'quietTabs', 'restoreTabs', 'reduceMotion', 'appIcon']],
  ],
  sessions: [['defaults', ['model', 'effort', 'permissions', 'agentNote']], ['running', ['maxLive', 'resumeWork', 'keepCheckpoints', 'pipelineNews']]],
  memory: [['sharing', ['shareMemory']]],
  claude: [
    ['reasoning', ['thinking', 'outputStyle', 'responseLanguage', 'promptSuggestions']], ['autonomy', ['autoCompact', 'idleCompact', 'autoContinue', 'autoModeInPlan']],
    ['workflows', ['workflows', 'ultracodeKeyword', 'workflowSize']], ['together', ['inbound', 'remoteByDefault', 'artifacts']],
    ['cache', ['cacheTimer', 'cacheTtl', 'cacheLead', 'cacheCostLimit', 'cacheCostStyle']],
  ],
  browser: [['browser', ['accountsBrowser', 'keptSites', 'autoPip', 'agentCursor']], ...(IS_MAC ? [['computer', ['computerApps']] as const] : [])],
  tags: [['rules', ['tagRules']], ['yourTags', ['tagColors', 'savedTags']], ['autoTag', ['autoTag', 'autoTagFallback', 'autoTagRule', 'sectionsByTag']]],
  folders: [['places', ['roots', 'defaultFolder']], ['files', ['journalFolder']]],
  worktrees: [['creation', ['isolate', 'branchPrefix', 'worktreesFolder']], ['scripts', ['projectScripts']], ['cleanup', ['cleanCaches', 'cleanWorktreesDays']]],
  git: [['commits', ['gitSuggest', 'gitModel', 'gitStyle', 'gitRule']], ['pullRequests', ['gitDraft', 'gitReview', 'gitMerge', 'gitPullRule']]],
  // what starts sessions without the user at the keyboard, and the chat bots and programs that reach Snowkite (body())
  connections: [['automata', ['automata', 'automataPaused', 'runPermissionMinutes', 'hooksAddress', 'automataFolder']]],
  about: [],
};

/** At the top of the settings while the Mac app downloads a new Snowkite, then to restart on it. */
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
      <div className="cp-row__text">
        <strong>{ready ? words.appReady(update.version) : words.appDownloading(update.version)}</strong>
        <span className="cp-row__hint">{ready ? words.appReadyHint : words.appDownloadingHint}</span>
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
      <div className="cp-row__text">
        <strong>{words.installed(version)}</strong>
        <span className="cp-row__hint">{words.outdated(outdated.length, outdated[0].claudeVersion ?? '')}</span>
      </div>
      {waiting && restarts && <button type="button" className="cp-button" data-variant="primary" onClick={() => useSessions.getState().restartOutdated()}>{words.restart}</button>}
    </div>
  );
}

const EFFORT_STEPS = ['', ...EFFORTS] as const;

const TOC_HEADINGS = '.cp-prefs__content h4.cp-group__title';
const REACHED = 120;

function SettingsToc({ scroller, section }: { scroller: RefObject<HTMLDivElement | null>; section: string }) {
  const [heads, setHeads] = useState<readonly { text: string; id: string }[]>([]);
  const [current, setCurrent] = useState(0);
  const pressed = useRef(false);
  useEffect(() => {
    const root = scroller.current;
    if (!root) return;
    const found = () => [...root.querySelectorAll<HTMLElement>(TOC_HEADINGS)];
    const read = () => {
      const texts = found().map((head) => [...head.childNodes].filter((node) => !(node instanceof HTMLElement && node.matches('.cp-devices__tools'))).map((node) => node.textContent).join('').trim());
      const next = texts.map((text, at) => ({ text, id: `${text}#${texts.slice(0, at).filter((other) => other === text).length}` }));
      setHeads((current) => (current.map((head) => head.id).join('\n') === next.map((head) => head.id).join('\n') ? current : next));
    };
    read();
    const watch = new MutationObserver(read);
    watch.observe(root, { subtree: true, childList: true, characterData: true });
    return () => watch.disconnect();
  }, [scroller, section]);
  useEffect(() => {
    const root = scroller.current;
    if (!root) return;
    setCurrent(0);
    const follow = () => {
      if (pressed.current) return;
      const top = root.getBoundingClientRect().top + REACHED;
      const found = [...root.querySelectorAll<HTMLElement>(TOC_HEADINGS)];
      const ended = root.scrollTop > 0 && root.scrollTop >= root.scrollHeight - root.clientHeight - 4;
      setCurrent(ended ? found.length - 1 : Math.max(0, found.findLastIndex((head) => head.getBoundingClientRect().top <= top)));
    };
    const free = () => { pressed.current = false; };
    root.addEventListener('scroll', follow, { passive: true });
    for (const kind of ['wheel', 'touchmove', 'keydown', 'pointerdown']) root.addEventListener(kind, free, { passive: true });
    return () => {
      root.removeEventListener('scroll', follow);
      for (const kind of ['wheel', 'touchmove', 'keydown', 'pointerdown']) root.removeEventListener(kind, free);
    };
  }, [scroller, section]);
  if (heads.length < 3) return null;
  const go = (index: number) => {
    pressed.current = true;
    setCurrent(index);
    scroller.current?.querySelectorAll<HTMLElement>(TOC_HEADINGS)[index]?.scrollIntoView({ block: 'start', behavior: 'smooth' });
  };
  return (
    <nav className="cp-settings__toc" aria-label={t.settings.prefs.onThisPage}>
      {heads.map((head, index) => <button key={head.id} type="button" aria-current={index === current ? 'true' : undefined} onClick={() => go(index)}>{head.text}</button>)}
    </nav>
  );
}

export function SettingsDialog() {
  const open = useSessions((s) => s.settingsOpen);
  return open ? <SettingsEditor /> : null;
}

/** Each row of the Claude Code section, by the settings key it sets. */
const CLAUDE_SWITCH_ROWS: Readonly<Partial<Record<SettingRow, ClaudeSwitch>>> = {
  thinking: 'alwaysThinkingEnabled', autoCompact: 'autoCompactEnabled', autoContinue: 'autoContinueAtUsageLimit', autoModeInPlan: 'useAutoModeDuringPlan',
  workflows: 'enableWorkflows', ultracodeKeyword: 'workflowKeywordTriggerEnabled', artifacts: 'enableArtifact',
};


/** The Claude Code settings with `key` set to `value`, or left to Claude Code when that is what it does anyway. */
function withSetting<K extends keyof ClaudeSettings>(settings: ClaudeSettings, key: K, value: ClaudeSettings[K], inherited: ClaudeSettings[K]): ClaudeSettings {
  const { [key]: _, ...rest } = settings;
  return value === undefined || value === inherited ? rest : { ...rest, [key]: value };
}

/** The draft as the server takes it: the kept sites as a list of sites rather than the lines typed. */
const sendable = (draft: Preferences): Preferences => ({ ...draft, keptSites: keptSitesOf(draft.keptSites ?? []) });

/** The settings, in sections: changes are saved as they are made, and only the settings changed here are sent. */
function SettingsEditor() {
  const preferences = useSessions((s) => s.preferences);
  const rootsLocked = useSessions((s) => s.rootsLocked);
  const roots = useSessions((s) => s.roots);
  const suggestions = useSessions((s) => s.rootSuggestions);
  const claudeDefaults = useSessions((s) => s.claudeDefaults.current);
  const outputStyles = useSessions((s) => s.claudeDefaults.outputStyles);
  const sound = useSessions((s) => s.sound);
  const section = useSessions((s) => s.settingsSection);
  const flashRow = useSessions((s) => s.settingsRow);
  const language = useSessions((s) => s.language);
  const terminals = useSessions((s) => s.terminals);
  const terminalsAvailable = useTerminals((s) => s.available);
  const hooksPort = useSessions((s) => s.triggers.hooksPort);
  // a linked phone has only the sections and rows it may change (server/src/devices/linked/device_scope.rs): never Devices, Keys, the folders…
  // unless the desktop gave it full access: then all of them, as on the computer
  const scope = useSessions((s) => s.scope);
  const onDevice = isDevice(scope);
  const limited = isLimited(scope);
  const appUpdate = useSessions((s) => s.appUpdate);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const sections = useMemo(() => sectionsShown(scope, SETTINGS_SECTIONS).filter((section) => claudeFound || section !== 'claude'), [scope, claudeFound]);
  const store = useSessions.getState;
  const [query, setQuery] = useState('');
  const [adding, setAdding] = useState(false);
  const [keysTools, setKeysTools] = useState<HTMLElement | null>(null);
  const [replaying, setReplaying] = useState(false);
  const [step, setStep] = useState<'menu' | 'section'>(() => (section !== 'general' || flashRow ? 'section' : 'menu'));
  const content = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const accountCount = useSessions((s) => s.accounts.length + Object.keys(s.workerStatus).length);
  const keyCount = useSessions((s) => s.keys.keys.length);
  const deviceCount = useSessions((s) => s.devices.devices.length + Object.keys(s.machines).length);
  const outdated = useSessions(selectOutdatedCount);
  const news = appUpdate?.state === 'ready' || appUpdate?.state === 'downloading' || outdated > 0;
  const counts: Partial<Record<SettingsSection, number>> = { accounts: accountCount, keys: keyCount, devices: deviceCount };
  // the notes and automatons' folders as the page shows paths ("~/Journal"): the server expands "~"
  const [draft, setDraft] = useState<Preferences>(() => ({
    ...preferences, roots: rootsLocked ? roots : preferences.roots, journalFolder: homeRelative(preferences.journalFolder), automataFolder: homeRelative(preferences.automataFolder), worktreesFolder: homeRelative(preferences.worktreesFolder),
  }));
  const sent = useRef(draft);
  const shown = useRef(draft);
  shown.current = draft;
  const terminal = draft.terminal ?? 'cmd';
  const change = (changes: Partial<Preferences>) => setDraft((current) => ({ ...current, ...changes }));
  useWallpaperPreview(draft);

  // the folders offered are the computer's business
  useEffect(() => { if (!limited) store().send({ t: 'suggestRoots' }); }, [store, limited]);
  // a section the phone no longer has (the desktop took a permission back) gives way to the first one left
  useEffect(() => { if (!sections.includes(section)) store().openSettings(true, sections[0]); }, [sections, section, store]);

  const close = () => store().openSettings(false);

  useEffect(() => useSessions.subscribe((now, before) => {
    if (now.settingsSection !== before.settingsSection || (now.settingsRow && now.settingsRow !== before.settingsRow)) setStep('section');
  }), []);

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() !== 'f' || !(IS_MAC ? event.metaKey : event.ctrlKey) || event.shiftKey || event.altKey || document.querySelector('dialog[open]')) return;
      event.preventDefault();
      event.stopPropagation();
      setStep('menu');
      search.current?.focus();
      search.current?.select();
    };
    const onEscape = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open]')) return;
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (target?.id === 'settings-search' && search.current?.value) return;
      if (target?.matches('input, textarea, select') && target.id !== 'settings-search') { target.blur(); return; }
      event.preventDefault();
      event.stopPropagation();
      useSessions.getState().openSettings(false);
    };
    const onHeader = (event: MouseEvent) => {
      if (event.target instanceof Element && event.target.closest('.cp-header :is(.cp-header__tabs, .cp-header__mode) button')) useSessions.getState().openSettings(false);
    };
    window.addEventListener('keydown', onKey, true);
    document.addEventListener('keydown', onEscape);
    document.addEventListener('click', onHeader, true);
    return () => { window.removeEventListener('keydown', onKey, true); document.removeEventListener('keydown', onEscape); document.removeEventListener('click', onHeader, true); };
  }, []);
  const words = t.settings.prefs;
  const { status } = useAutosave(draft, (next) => {
    if (!next.roots.length) return t.settings.dialog.noFolder;
    if (!isFullPath(next.journalFolder.trim())) return t.settings.dialog.journalFolderInvalid;
    if (!isAutomataFolder(next.automataFolder)) return t.settings.dialog.automataFolderInvalid;
    if (!isBranchPrefix(next.branchPrefix)) return `${words.rows.branchPrefix.title}: ${words.rows.branchPrefix.invalid}`;
    if (!isWorktreesFolder(next.worktreesFolder)) return `${words.rows.worktreesFolder.title}: ${words.rows.worktreesFolder.invalid}`;
    // a server older than this page sends no hooksAddress
    if (hooksAddressOf(next.hooksAddress ?? '') === null) return t.settings.dialog.hooksAddressInvalid;
    // the kept sites as typed, one per line (none from a server older than this page): a wrong one is shown, never dropped without a word
    const wrongSite = (next.keptSites ?? []).find((site) => site.trim() && !keptSiteOf(site));
    if (wrongSite !== undefined) return t.settings.dialog.keptSiteInvalid(wrongSite.trim());
    const changes = changedSettings(scope, sendable(sent.current), sendable(next));
    if (!Object.keys(changes).length) return null;
    if (!store().setPreferences(changes)) return t.settings.noServer;
    sent.current = next;
    return null;
  });

  // the number of sessions may also change from outside the page (MCP): the field follows, without sending it back
  useEffect(() => {
    sent.current = { ...sent.current, maxLive: preferences.maxLive };
    setDraft((current) => ({ ...current, maxLive: preferences.maxLive }));
  }, [preferences.maxLive]);

  // the server said its settings: folders it refused, or changed elsewhere, show as it has them
  useEffect(() => {
    if (rootsLocked) return;
    const told = followedFolders(sent.current, shown.current, preferences);
    sent.current = { ...sent.current, ...told };
    setDraft((current) => ({ ...current, ...told }));
  }, [preferences, rootsLocked]);

  // a row picked in the search palette comes into view, lit for a moment
  useEffect(() => {
    if (flashRow) document.getElementById(`setting-${flashRow}`)?.scrollIntoView({ block: 'center' });
    else content.current?.scrollTo({ top: 0 });
  }, [section, flashRow]);

  const goTo = (next: SettingsSection) => { setQuery(''); store().openSettings(true, next); };

  const matches = useMemo(() => (query.trim() ? settingEntries(scope).filter((entry) => (claudeFound || !isOfClaudeCode(entry.row as SettingRow)) && matchesAll(`${entry.label} ${entry.sectionLabel} ${entry.words}`, query)) : null), [query, scope, claudeFound]);

  const setClaude = <K extends keyof ClaudeSettings>(key: K, value: ClaudeSettings[K]) => change({ claude: withSetting(draft.claude, key, value, claudeDefaults[key]) });
  /** Under a Claude Code row that Snowkite sets: Claude Code's own value, and the way back to it. */
  const inheritButton = (key: keyof ClaudeSettings, shown: string) => draft.claude[key] !== undefined && (
    <button type="button" className="cp-row__inherit" onClick={() => setClaude(key, undefined)}>{words.inherit(shown)}</button>
  );
  const onOff = (value: boolean | undefined) => (value === false ? words.off : words.on);

  const row = (id: SettingRow): ReactNode => {
    if (!rowShown(scope, id) || (!claudeFound && isOfClaudeCode(id))) return null;
    const rows = words.rows, freed = Math.round((preferences.cachesFreed ?? 0) / 1e9);
    const flash = flashRow === id;
    const hidden = !matches && !flash && ((CACHE_ROWS.has(id) && !draft.cacheTimer) || (WORKFLOW_ROWS.has(id) && !(draft.claude.enableWorkflows ?? claudeDefaults.enableWorkflows ?? true)) || (id === 'lidAwake' && !draft.keepAwake));
    if (hidden) return null;
    const key = CLAUDE_SWITCH_ROWS[id];
    if (key) {
      const { title, hint } = rows[id as keyof typeof rows] as { title: string; hint: string };
      const value = draft.claude[key] ?? claudeDefaults[key] ?? true;
      return (
        <Row key={id} id={id} flash={flash} title={title} hint={hint} extra={inheritButton(key, onOff(claudeDefaults[key]))}>
          <Switch checked={value} onChange={(next) => setClaude(key, next)} label={title} />
        </Row>
      );
    }
    if (ACCOUNT_ROWS.has(id)) {
      const { title, hint } = rows[id as keyof typeof rows] as { title: string; hint?: string };
      return (
        <Row key={id} id={`found-${id}`} title={title} hint={hint}>
          <button type="button" className="cp-button" onClick={() => { goTo('accounts'); setStep('section'); }}>{words.open}</button>
        </Row>
      );
    }
    switch (id) {
      case 'terminalMode': {
        const mode = draft.terminalMode ?? 'external';
        return (
          <Row key={id} id={id} flash={flash} title={rows.terminalMode.title} hint={terminalsAvailable ? rows.terminalMode.hint : rows.terminalMode.unavailable}>
            <Choice
              labelledBy={`setting-${id}-title`} value={mode} onChange={(terminalMode: TerminalMode) => change({ terminalMode })}
              options={TERMINAL_MODES.map((option) => [option, rows.terminalMode.options[option], option === 'internal' && !terminalsAvailable && mode !== 'internal'] as const)}
            />
          </Row>
        );
      }
      case 'terminal': return !IS_WINDOWS ? null : (
        <Row key={id} id={id} flash={flash} title={rows.terminal.title} hint={rows.terminal.hint}>
          <select aria-labelledby={`setting-${id}-title`} title={terminals.find((choice) => choice.id === terminal)?.path} value={terminal} disabled={!terminals.length} onChange={(e) => change({ terminal: e.target.value as TerminalKind })}>
            {!terminals.some((choice) => choice.id === terminal) && <option value={terminal} disabled>{rows.terminal.unavailable}</option>}
            {terminals.map((choice) => <option key={choice.id} value={choice.id}>{choice.name}</option>)}
          </select>
        </Row>
      );
      case 'language': return (
        <Row key={id} id={id} flash={flash} title={rows.language.title} hint={rows.language.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.language ?? language} onChange={(e) => change({ language: e.target.value as Language })}>
            {LANGUAGES.map((option) => <option key={option} value={option} lang={option}>{LANGUAGE_NAMES[option]}</option>)}
          </select>
        </Row>
      );
      case 'notifyAsks': case 'notifyDone': case 'notifyErrors': return (
        <Row key={id} id={id} flash={flash} title={rows[id].title} hint={rows[id].hint}>
          <Switch checked={draft[id]} onChange={(on) => change({ [id]: on })} label={rows[id].title} />
        </Row>
      );
      case 'sendKey': return (
        <Row key={id} id={id} flash={flash} title={rows.sendKey.title} hint={rows.sendKey.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.sendKey} onChange={(sendKey) => change({ sendKey })} options={SEND_KEYS.map((option) => [option, rows.sendKey.options[option]] as const)} />
        </Row>
      );
      case 'threadSize': return (
        <Row key={id} id={id} flash={flash} title={rows.threadSize.title} hint={rows.threadSize.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.threadSize} onChange={(threadSize) => change({ threadSize })} options={THREAD_SIZES.map((option) => [option, rows.threadSize.options[option]] as const)} />
        </Row>
      );
      case 'threadWidth': return (
        <Row key={id} id={id} flash={flash} title={rows.threadWidth.title} hint={rows.threadWidth.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.threadWidth} onChange={(threadWidth) => change({ threadWidth })} options={THREAD_WIDTHS.map((option) => [option, rows.threadWidth.options[option]] as const)} />
        </Row>
      );
      case 'gitModel': return (
        <Row key={id} id={id} flash={flash} title={rows.gitModel.title} hint={rows.gitModel.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.gitModel} onChange={(gitModel) => change({ gitModel })} options={GIT_MODELS.map((option) => [option, rows.gitModel.options[option]] as const)} />
        </Row>
      );
      case 'keepAwake': return (
        <Row key={id} id={id} flash={flash} title={rows.keepAwake.title} hint={rows.keepAwake.hint}>
          <Switch checked={draft.keepAwake} onChange={(keepAwake) => change({ keepAwake })} label={rows.keepAwake.title} />
        </Row>
      );
      case 'lidAwake': return !IS_MAC ? null : (
        <Row key={id} id={id} flash={flash} title={rows.lidAwake.title} hint={rows.lidAwake.hint}>
          <Switch checked={draft.keepAwake && preferences.lidAwake} disabled={!draft.keepAwake} onChange={(lidAwake) => store().setPreferences({ lidAwake })} label={rows.lidAwake.title} />
        </Row>
      );
      case 'gitDraft': return (
        <Row key={id} id={id} flash={flash} title={rows.gitDraft.title} hint={rows.gitDraft.hint}>
          <Switch checked={draft.gitDraft} onChange={(gitDraft) => change({ gitDraft })} label={rows.gitDraft.title} />
        </Row>
      );
      // the native window's own: a browser cannot quit nor update the app from here
      case 'confirmQuit':
      case 'appIcon':
      case 'notch':
      case 'notchOpens':
      case 'notchSize':
      case 'autoUpdate': return null;
      case 'branchPrefix': return (
        <Row key={id} id={id} flash={flash} title={rows.branchPrefix.title} hint={<>{rows.branchPrefix.hint} <code>{worktreeNames('', 'apple pay', 1, draft.branchPrefix.trim()).branch}</code></>}>
          <input aria-labelledby={`setting-${id}-title`} value={draft.branchPrefix} maxLength={MAX_BRANCH_PREFIX} spellCheck={false} autoCapitalize="none" onChange={(e) => change({ branchPrefix: e.target.value.trim() })} />
        </Row>
      );
      case 'worktreesFolder': return (
        <Row key={id} id={id} flash={flash} wide title={rows.worktreesFolder.title} hint={rows.worktreesFolder.hint}>
          <input aria-labelledby={`setting-${id}-title`} value={draft.worktreesFolder} placeholder={rows.worktreesFolder.placeholder} spellCheck={false} autoCapitalize="none" onChange={(e) => change({ worktreesFolder: e.target.value })} />
        </Row>
      );
      case 'cleanCaches': return (
        <Row key={id} id={id} flash={flash} title={rows.cleanCaches.title} hint={freed ? `${rows.cleanCaches.hint} ${rows.cleanCaches.freed(freed)}` : rows.cleanCaches.hint}>
          <Switch checked={draft.cleanCaches} onChange={(cleanCaches) => change({ cleanCaches })} label={rows.cleanCaches.title} />
        </Row>
      );
      case 'cleanWorktreesDays': return (
        <Row key={id} id={id} flash={flash} title={rows.cleanWorktreesDays.title} hint={rows.cleanWorktreesDays.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={String(draft.cleanWorktreesDays)} onChange={(days) => change({ cleanWorktreesDays: Number(days) })} options={CLEAN_WORKTREES_DAYS.map((days) => [String(days), days ? rows.cleanWorktreesDays.after(days) : rows.cleanWorktreesDays.never] as const)} />
        </Row>
      );
      case 'projectScripts': return (
        <Block key={id} id={id} flash={flash} hint={matches && rows.projectScripts.hint}>
          <ProjectScripts value={draft.projectScripts} onChange={(projectScripts) => change({ projectScripts })} />
        </Block>
      );
      case 'checkup': return <ToolsCheckup key={id} />;
      case 'timeFormat': return (
        <Row key={id} id={id} flash={flash} title={rows.timeFormat.title} hint={rows.timeFormat.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.timeFormat} onChange={(timeFormat) => change({ timeFormat })} options={TIME_FORMATS.map((format) => [format, rows.timeFormat.options[format]] as const)} />
        </Row>
      );
      case 'reduceMotion': return (
        <Row key={id} id={id} flash={flash} title={rows.reduceMotion.title} hint={rows.reduceMotion.hint}>
          <Switch checked={draft.reduceMotion} onChange={(reduceMotion) => change({ reduceMotion })} label={rows.reduceMotion.title} />
        </Row>
      );
      case 'threadFont': return (
        <Row key={id} id={id} flash={flash} title={rows.threadFont.title} hint={rows.threadFont.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.threadFont} onChange={(e) => change({ threadFont: e.target.value as Preferences['threadFont'] })}>
            {THREAD_FONTS.map((font) => <option key={font} value={font}>{rows.threadFont.options[font]}</option>)}
          </select>
        </Row>
      );
      case 'windowStyle': return (
        <Block key={id} id={id} flash={flash} hint={matches && rows.windowStyle.hint}>
          <div className="cp-row__control"><StylePicker windowStyle={draft.windowStyle} customStyles={draft.customStyles ?? []} customStyleId={draft.customStyleId} styleOverrides={draft.styleOverrides ?? {}} onChange={change} /></div>
        </Block>
      );
      case 'wallpaper': return <WallpaperRow key={id} draft={draft} change={change} flash={flash} hint={matches ? rows.wallpaper.hint : undefined} />;
      case 'wallpaperVersion': return <WallpaperVersionRow key={id} draft={draft} change={change} flash={flash} />;
      case 'panelOpacity': return <PanelOpacityRow key={id} draft={draft} change={change} flash={flash} />;
      case 'terminalThread': return (
        <Row key={id} id={id} flash={flash} title={rows.terminalThread.title} hint={rows.terminalThread.hint}>
          <Switch checked={draft.terminalThread} onChange={(terminalThread) => change({ terminalThread })} label={rows.terminalThread.title} />
        </Row>
      );
      case 'aquarium': return (
        <Row key={id} id={id} flash={flash} title={rows.aquarium.title} hint={rows.aquarium.hint} below={draft.aquarium && <BannerPicker chosen={draft.banner} mod={draft.bannerMod} onChange={change} />}>
          <Switch checked={draft.aquarium} onChange={(aquarium) => change({ aquarium })} label={rows.aquarium.title} />
        </Row>
      );
      case 'bannerPlace': return draft.aquarium && (
        <Row key={id} id={id} flash={flash} title={rows.bannerPlace.title} hint={rows.bannerPlace.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.bannerPlace} onChange={(bannerPlace) => change({ bannerPlace })} options={BANNER_PLACES.map((option) => [option, rows.bannerPlace.options[option]] as const)} />
        </Row>
      );
      case 'timestamps': return (
        <Row key={id} id={id} flash={flash} title={rows.timestamps.title} hint={rows.timestamps.hint}>
          <Switch checked={draft.timestamps} onChange={(timestamps) => change({ timestamps })} label={rows.timestamps.title} />
        </Row>
      );
      case 'detailedActions': return (
        <Row key={id} id={id} flash={flash} title={rows.detailedActions.title} hint={rows.detailedActions.hint}>
          <Switch checked={draft.detailedActions} onChange={(detailedActions) => change({ detailedActions })} label={rows.detailedActions.title} />
        </Row>
      );
      case 'turnDuration': return (
        <Row key={id} id={id} flash={flash} title={rows.turnDuration.title} hint={rows.turnDuration.hint}>
          <Switch checked={draft.turnDuration} onChange={(turnDuration) => change({ turnDuration })} label={rows.turnDuration.title} />
        </Row>
      );
      case 'effort': return (
        <Row key={id} id={id} flash={flash} title={rows.effort.title} hint={rows.effort.hint}>
          <Choice
            labelledBy={`setting-${id}-title`} value={draft.effort} onChange={(effort) => change({ effort })} mono
            options={EFFORT_STEPS.map((step) => [step, step ? t.composer.tune.effortSteps[step] : t.composer.tune.defaultEffort] as const)}
          />
        </Row>
      );
      case 'outputStyle': {
        const styleName = (style: string | undefined) => (!style || style === 'default' ? rows.outputStyle.default : style);
        const styles = draft.claude.outputStyle && !outputStyles.includes(draft.claude.outputStyle) ? [...outputStyles, draft.claude.outputStyle] : outputStyles;
        return (
          <Row key={id} id={id} flash={flash} title={rows.outputStyle.title} hint={rows.outputStyle.hint}>
            <select aria-labelledby={`setting-${id}-title`} value={draft.claude.outputStyle ?? ''} onChange={(e) => setClaude('outputStyle', e.target.value || undefined)}>
              <option value="">{words.inherit(styleName(claudeDefaults.outputStyle))}</option>
              {styles.map((style) => <option key={style} value={style}>{styleName(style)}</option>)}
            </select>
          </Row>
        );
      }
      case 'responseLanguage': return (
        <Row key={id} id={id} flash={flash} title={rows.responseLanguage.title} hint={rows.responseLanguage.hint}>
          <input
            aria-labelledby={`setting-${id}-title`} value={draft.claude.language ?? ''} maxLength={40} spellCheck={false}
            onChange={(e) => change({ claude: withSetting(draft.claude, 'language', e.target.value.trim() ? e.target.value : undefined, undefined) })}
            placeholder={claudeDefaults.language ?? rows.responseLanguage.english}
          />
        </Row>
      );
      case 'promptSuggestions': return (
        <Row key={id} id={id} flash={flash} title={rows.promptSuggestions.title} hint={rows.promptSuggestions.hint}>
          <Switch checked={draft.promptSuggestions} onChange={(promptSuggestions) => change({ promptSuggestions })} label={rows.promptSuggestions.title} />
        </Row>
      );
      case 'idleCompact': return (
        <Row key={id} id={id} flash={flash} title={rows.idleCompact.title} hint={rows.idleCompact.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.idleCompact} onChange={(e) => change({ idleCompact: Number(e.target.value) })}>
            {IDLE_COMPACT_MINUTES.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.idleCompact.after(minutes) : rows.idleCompact.off}</option>)}
          </select>
        </Row>
      );
      case 'cacheTimer': return (
        <Row key={id} id={id} flash={flash} title={rows.cacheTimer.title} hint={rows.cacheTimer.hint}>
          <Switch checked={draft.cacheTimer} onChange={(cacheTimer) => change({ cacheTimer })} label={rows.cacheTimer.title} />
        </Row>
      );
      case 'cacheTtl': return (
        <Row key={id} id={id} flash={flash} title={rows.cacheTtl.title} hint={rows.cacheTtl.hint}>
          <Choice labelledBy={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheTtl} onChange={(cacheTtl) => change({ cacheTtl })} options={CACHE_TTL_CHOICES.map((ttl) => [ttl, rows.cacheTtl.options[ttl]] as const)} />
        </Row>
      );
      case 'cacheLead': return (
        <Row key={id} id={id} flash={flash} title={rows.cacheLead.title} hint={rows.cacheLead.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheLead} onChange={(e) => change({ cacheLead: Number(e.target.value) })}>
            {CACHE_LEADS.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.cacheLead.before(minutes) : rows.cacheLead.auto}</option>)}
          </select>
        </Row>
      );
      case 'cacheCostLimit': return (
        <Row key={id} id={id} flash={flash} title={rows.cacheCostLimit.title} hint={rows.cacheCostLimit.hint}>
          <select aria-labelledby={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheCostLimit} onChange={(e) => change({ cacheCostLimit: Number(e.target.value) })}>
            {CACHE_COST_LIMITS.map((dollars) => <option key={dollars} value={dollars}>{formatDollars(dollars)}</option>)}
          </select>
        </Row>
      );
      case 'cacheCostStyle': return (
        <Row key={id} id={id} flash={flash} title={rows.cacheCostStyle.title} hint={rows.cacheCostStyle.hint}>
          <Choice labelledBy={`setting-${id}-title`} disabled={!draft.cacheTimer} value={draft.cacheCostStyle} onChange={(cacheCostStyle) => change({ cacheCostStyle })} options={CACHE_COST_STYLES.map((style) => [style, rows.cacheCostStyle.options[style]] as const)} />
        </Row>
      );
      case 'workflowSize': return (
        <Row key={id} id={id} flash={flash} title={rows.workflowSize.title} hint={rows.workflowSize.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.claude.workflowSizeGuideline ?? ''} onChange={(e) => setClaude('workflowSizeGuideline', (e.target.value || undefined) as ClaudeSettings['workflowSizeGuideline'])}>
            <option value="">{words.inherit(rows.workflowSize.options[claudeDefaults.workflowSizeGuideline ?? 'medium'])}</option>
            {WORKFLOW_SIZES.map((size) => <option key={size} value={size}>{rows.workflowSize.options[size]}</option>)}
          </select>
        </Row>
      );
      case 'inbound': return (
        <Row key={id} id={id} flash={flash} title={rows.inbound.title} hint={rows.inbound.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.claude.crossSessionInbound ?? ''} onChange={(e) => setClaude('crossSessionInbound', (e.target.value || undefined) as ClaudeSettings['crossSessionInbound'])}>
            <option value="">{words.inherit(rows.inbound.options[claudeDefaults.crossSessionInbound ?? 'default'])}</option>
            {INBOUND_POLICIES.map((policy) => <option key={policy} value={policy}>{rows.inbound.options[policy]}</option>)}
          </select>
        </Row>
      );
      case 'sound': return (
        <Row key={id} id={id} flash={flash} title={rows.sound.title} hint={rows.sound.hint}>
          <Switch checked={sound} onChange={() => store().toggleSound()} label={rows.sound.title} />
        </Row>
      );
      case 'notifications': return (
        <Row key={id} id={id} flash={flash} title={rows.notifications.title} hint={rows.notifications.hint}>
          <Switch checked={draft.notifications} onChange={(notifications) => change({ notifications })} label={rows.notifications.title} />
        </Row>
      );
      case 'pushPhone': return <PushPhoneRow key={id} id={id} flash={flash} />;
      case 'copyOnSelect': return (
        <Row key={id} id={id} flash={flash} title={rows.copyOnSelect.title} hint={rows.copyOnSelect.hint}>
          <Switch checked={draft.copyOnSelect} onChange={(copyOnSelect) => change({ copyOnSelect })} label={rows.copyOnSelect.title} />
        </Row>
      );
      case 'maxLive': return <LiveSessions key={id} flash={flash} value={draft.maxLive} onChange={(maxLive) => change({ maxLive })} />;
      case 'model': return (
        <Row key={id} id={id} flash={flash} title={rows.model.title} hint={rows.model.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.model} onChange={(e) => change({ model: e.target.value })}>
            {models().map(([value, label]) => <option key={value} value={value}>{label}</option>)}
          </select>
        </Row>
      );
      case 'permissions': return (
        <Row key={id} id={id} flash={flash} title={rows.permissions.title} hint={rows.permissions.hint}>
          <div className="cp-segmented cp-settings__choice cp-settings__modes" role="radiogroup" aria-labelledby={`setting-${id}-title`}>
            {PERMISSION_MODES.map((mode) => <button key={mode} type="button" role="radio" aria-checked={draft.permissionMode === mode} title={modeLabel(mode)} onClick={() => change({ permissionMode: mode })}>{t.composer.tune.modes[mode]}</button>)}
          </div>
        </Row>
      );
      case 'remoteByDefault': return (
        <Row key={id} id={id} flash={flash} title={rows.remoteByDefault.title} hint={rows.remoteByDefault.hint}>
          <Switch checked={draft.remoteByDefault} onChange={(remoteByDefault) => change({ remoteByDefault })} label={rows.remoteByDefault.title} />
        </Row>
      );
      case 'absenceRecap': return (
        <Row key={id} id={id} flash={flash} title={rows.absenceRecap.title} hint={rows.absenceRecap.hint}>
          <Switch checked={draft.absenceRecap} onChange={(absenceRecap) => change({ absenceRecap })} label={rows.absenceRecap.title} />
        </Row>
      );
      case 'nextAfterAnswer': return (
        <Row key={id} id={id} flash={flash} title={rows.nextAfterAnswer.title} hint={rows.nextAfterAnswer.hint}>
          <Switch checked={draft.nextAfterAnswer} onChange={(nextAfterAnswer) => change({ nextAfterAnswer })} label={rows.nextAfterAnswer.title} />
        </Row>
      );
      case 'pipelineNews': return (
        <Row key={id} id={id} flash={flash} title={rows.pipelineNews.title} hint={rows.pipelineNews.hint}>
          <Switch checked={draft.pipelineNews} onChange={(pipelineNews) => change({ pipelineNews })} label={rows.pipelineNews.title} />
        </Row>
      );
      case 'tagRules': return (
        <Block key={id} id={id} flash={flash} hint={matches && t.settings.rules.intro}>
          <TagRules value={draft.tagRules ?? NO_RULES} savedTags={draft.savedTags ?? []} onChange={change} />
        </Block>
      );
      case 'tagColors': return (
        <Row key={id} id={id} flash={flash} title={rows.tagColors.title} hint={rows.tagColors.hint}>
          <Switch checked={draft.tagColors ?? true} onChange={(tagColors) => change({ tagColors })} label={rows.tagColors.title} />
        </Row>
      );
      case 'savedTags': return (
        <Block key={id} id={id} flash={flash} hint={matches && rows.savedTags.hint}>
          <SavedTags value={draft.savedTags ?? []} colored={draft.tagColors ?? true} onChange={(savedTags) => change({ savedTags })} />
        </Block>
      );
      case 'autoTagFallback': return !draft.autoTag || !draft.savedTags?.length ? null : (
        <Row key={id} id={id} flash={flash} title={rows.autoTagFallback.title} hint={rows.autoTagFallback.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.autoTagFallback ?? 'suggest'} onChange={(autoTagFallback) => change({ autoTagFallback })} options={TAG_FALLBACKS.map((fallback) => [fallback, rows.autoTagFallback.options[fallback]] as const)} />
        </Row>
      );
      case 'autoTag': return (
        <Row key={id} id={id} flash={flash} title={rows.autoTag.title} hint={rows.autoTag.hint}>
          <Switch checked={draft.autoTag} onChange={(autoTag) => change({ autoTag })} label={rows.autoTag.title} />
        </Row>
      );
      case 'sessionLayout': return (
        <Row key={id} id={id} flash={flash} title={rows.sessionLayout.title} hint={rows.sessionLayout.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.sessionLayout} onChange={(sessionLayout) => change({ sessionLayout })} options={SESSION_LAYOUTS.map((layout) => [layout, rows.sessionLayout.options[layout]] as const)} />
        </Row>
      );
      case 'tabsBySection': return draft.sessionLayout !== 'tabs' ? null : (
        <Row key={id} id={id} flash={flash} title={rows.tabsBySection.title} hint={rows.tabsBySection.hint}>
          <Switch checked={draft.tabsBySection} onChange={(tabsBySection) => change({ tabsBySection })} label={rows.tabsBySection.title} />
        </Row>
      );
      case 'quietTabs': return draft.sessionLayout !== 'tabs' ? null : (
        <Row key={id} id={id} flash={flash} title={rows.quietTabs.title} hint={rows.quietTabs.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={String(draft.quietTabs)} onChange={(days) => change({ quietTabs: Number(days) })} options={QUIET_TABS_DAYS.map((days) => [String(days), days ? rows.quietTabs.after(days) : rows.quietTabs.never] as const)} />
        </Row>
      );
      case 'restoreTabs': return draft.sessionLayout !== 'tabs' ? null : (
        <Row key={id} id={id} flash={flash} title={rows.restoreTabs.title} hint={rows.restoreTabs.hint}>
          <Switch checked={draft.restoreTabs} onChange={(restoreTabs) => change({ restoreTabs })} label={rows.restoreTabs.title} />
        </Row>
      );
      case 'sectionsByTag': return (
        <Row key={id} id={id} flash={flash} title={rows.sectionsByTag.title} hint={rows.sectionsByTag.hint}>
          <Switch checked={draft.sectionsByTag} onChange={(sectionsByTag) => change({ sectionsByTag })} label={rows.sectionsByTag.title} />
        </Row>
      );
      case 'autoTagRule': return !draft.autoTag ? null : (
        <Row key={id} id={id} flash={flash} wide title={rows.autoTagRule.title} hint={rows.autoTagRule.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={2} maxLength={300} value={draft.autoTagRule} onChange={(e) => change({ autoTagRule: e.target.value })} placeholder={rows.autoTagRule.placeholder} />
        </Row>
      );
      case 'gitSuggest': return (
        <Row key={id} id={id} flash={flash} title={rows.gitSuggest.title} hint={rows.gitSuggest.hint}>
          <Switch checked={draft.gitSuggest} onChange={(gitSuggest) => change({ gitSuggest })} label={rows.gitSuggest.title} />
        </Row>
      );
      case 'gitStyle': return (
        <Row key={id} id={id} flash={flash} title={rows.gitStyle.title} hint={rows.gitStyle.hints[draft.gitStyle]}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.gitStyle} onChange={(gitStyle) => change({ gitStyle })} options={GIT_STYLES.map((style) => [style, rows.gitStyle.options[style]] as const)} />
        </Row>
      );
      case 'gitReview': return (
        <Row key={id} id={id} flash={flash} title={rows.gitReview.title} hint={rows.gitReview.hint}>
          <Switch checked={draft.gitReview} onChange={(gitReview) => change({ gitReview })} label={rows.gitReview.title} />
        </Row>
      );
      case 'gitRule': case 'gitPullRule': return (
        <Row key={id} id={id} flash={flash} wide title={rows[id].title} hint={rows[id].hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={2} maxLength={300} value={draft[id]} onChange={(e) => change({ [id]: e.target.value })} placeholder={rows[id].placeholder} />
        </Row>
      );
      case 'gitMerge': return (
        <Row key={id} id={id} flash={flash} title={rows.gitMerge.title} hint={rows.gitMerge.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.gitMerge} onChange={(gitMerge) => change({ gitMerge })} options={(['', ...MERGE_METHODS] as const).map((method) => [method, method ? t.git.pr.methods[method] : rows.gitMerge.repository] as const)} />
        </Row>
      );
      case 'agentNote': return (
        <Row key={id} id={id} flash={flash} wide title={rows.agentNote.title} hint={rows.agentNote.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={3} maxLength={600} value={draft.agentNote} onChange={(e) => change({ agentNote: e.target.value })} placeholder={t.settings.habits.agentNotePlaceholder} />
        </Row>
      );
      case 'isolate': return (
        <Row key={id} id={id} flash={flash} title={rows.isolate.title} hint={rows.isolate.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.isolate} onChange={(e) => change({ isolate: e.target.value as Preferences['isolate'] })}>
            {ISOLATE_MODES.map((mode) => <option key={mode} value={mode}>{rows.isolate.options[mode]}</option>)}
          </select>
        </Row>
      );
      case 'accountsBrowser': return (
        <Row key={id} id={id} flash={flash} title={rows.accountsBrowser.title} hint={rows.accountsBrowser.hint}>
          <Choice labelledBy={`setting-${id}-title`} value={draft.accountsBrowser} onChange={(accountsBrowser) => change({ accountsBrowser })} options={ACCOUNTS_BROWSERS.map((browser) => [browser, rows.accountsBrowser.options[browser]] as const)} />
        </Row>
      );
      case 'keptSites': return (
        <Row key={id} id={id} flash={flash} wide title={rows.keptSites.title} hint={rows.keptSites.hint}>
          <textarea aria-labelledby={`setting-${id}-title`} rows={3} value={(draft.keptSites ?? []).join('\n')} onChange={(e) => change({ keptSites: e.target.value.split('\n') })} placeholder={rows.keptSites.placeholder} spellCheck={false} autoCapitalize="none" />
        </Row>
      );
      case 'shareMemory': return (
        <Row key={id} id={id} flash={flash} title={rows.shareMemory.title} hint={rows.shareMemory.hint}>
          <Switch checked={draft.shareMemory === true} onChange={(shareMemory) => change({ shareMemory })} label={rows.shareMemory.title} />
        </Row>
      );
      case 'resumeWork': return (
        <Row key={id} id={id} flash={flash} title={rows.resumeWork.title} hint={rows.resumeWork.hint}>
          <Switch checked={draft.resumeWork !== false} onChange={(resumeWork) => change({ resumeWork })} label={rows.resumeWork.title} />
        </Row>
      );
      case 'keepCheckpoints': return (
        <Row key={id} id={id} flash={flash} title={rows.keepCheckpoints.title} hint={rows.keepCheckpoints.hint}>
          <Switch checked={draft.keepCheckpoints !== false} onChange={(keepCheckpoints) => change({ keepCheckpoints })} label={rows.keepCheckpoints.title} />
        </Row>
      );
      case 'autoPip': return (
        <Row key={id} id={id} flash={flash} title={rows.autoPip.title} hint={rows.autoPip.hint}>
          <Switch checked={draft.autoPip} onChange={(autoPip) => change({ autoPip })} label={rows.autoPip.title} />
        </Row>
      );
      case 'agentCursor': return (
        <Row key={id} id={id} flash={flash} title={rows.agentCursor.title} hint={rows.agentCursor.hint}>
          <Switch checked={draft.agentCursor} onChange={(agentCursor) => change({ agentCursor })} label={rows.agentCursor.title} />
        </Row>
      );
      case 'roots': return (
        <Row key={id} id={id} flash={flash} wide title={rows.roots.title} hint={rows.roots.hint}>
          <FoldersPicker
            roots={draft.roots} onRoots={(next) => change({ roots: next })} defaultFolder={draft.defaultFolder}
            onDefaultFolder={(defaultFolder) => change({ defaultFolder })} suggestions={suggestions} locked={rootsLocked} withDefault={false}
          />
        </Row>
      );
      case 'defaultFolder': return (
        <Row key={id} id={id} flash={flash} title={rows.defaultFolder.title} hint={rows.defaultFolder.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.roots.includes(draft.defaultFolder) ? draft.defaultFolder : draft.roots[0]} onChange={(e) => change({ defaultFolder: e.target.value })} disabled={draft.roots.length < 2}>
            {draft.roots.map((root) => <option key={root} value={root}>{homeRelative(root)}</option>)}
          </select>
        </Row>
      );
      case 'automata': return (
        <Row key={id} id={id} flash={flash} title={rows.automata.title} hint={rows.automata.hint}>
          <button type="button" className="cp-button" onClick={() => { close(); store().openAutomata(true); }}>{rows.automata.action}</button>
        </Row>
      );
      case 'automataPaused': return (
        <Row key={id} id={id} flash={flash} title={rows.automataPaused.title} hint={rows.automataPaused.hint}>
          <Switch checked={draft.automataPaused} onChange={(automataPaused) => change({ automataPaused })} label={rows.automataPaused.title} />
        </Row>
      );
      case 'runPermissionMinutes': return (
        <Row key={id} id={id} flash={flash} title={rows.runPermissionMinutes.title} hint={rows.runPermissionMinutes.hint}>
          <select aria-labelledby={`setting-${id}-title`} value={draft.runPermissionMinutes} onChange={(e) => change({ runPermissionMinutes: Number(e.target.value) })}>
            {RUN_PERMISSION_MINUTES.map((minutes) => <option key={minutes} value={minutes}>{minutes ? rows.runPermissionMinutes.after(minutes) : rows.runPermissionMinutes.off}</option>)}
          </select>
        </Row>
      );
      case 'hooksAddress': return (
        <Row key={id} id={id} flash={flash} wide title={rows.hooksAddress.title} hint={rows.hooksAddress.hint}>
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
      case 'tailscaleTrust': return (
        <Row key={id} id={id} flash={flash} title={rows.tailscaleTrust.title} hint={rows.tailscaleTrust.hint}>
          <Switch checked={draft.tailscaleTrust} onChange={(tailscaleTrust) => change({ tailscaleTrust })} label={rows.tailscaleTrust.title} />
        </Row>
      );
      case 'journalFolder': return (
        <Row key={id} id={id} flash={flash} wide title={rows.journalFolder.title} hint={rows.journalFolder.hint}>
          <input aria-labelledby={`setting-${id}-title`} title={preferences.journalFolder} value={draft.journalFolder} onChange={(e) => change({ journalFolder: e.target.value })} spellCheck={false} />
        </Row>
      );
      case 'automataFolder': return (
        <Row key={id} id={id} flash={flash} wide title={rows.automataFolder.title} hint={rows.automataFolder.hint}>
          <input aria-labelledby={`setting-${id}-title`} title={preferences.automataFolder || undefined} value={draft.automataFolder} onChange={(e) => change({ automataFolder: e.target.value })} placeholder={t.settings.dialog.automataFolderPlaceholder} spellCheck={false} />
        </Row>
      );
      case 'version': return (
        <Row key={id} id={id} flash={flash} title={rows.version.title} badge={__APP_VERSION__} hint={limited ? undefined : rows.version.hint}>
          {/* a phone with full access drives the Mac app's update, when the server runs in it (it says how its update goes) */}
          {onDevice && !limited && appUpdate && <AppUpdateAction />}
        </Row>
      );
      case 'claude': return <AgentsCheckup key={id} />;
      case 'links': return (
        <Row key={id} id={id} flash={flash} title={rows.links.title}>
          <span className="cp-prefs__links">
            <button type="button" className="cp-button" onClick={showNews}>{t.showcase.whatsNew.reopen}</button>
            <button type="button" className="cp-button" onClick={() => setReplaying(true)}>{rows.links.intro}</button>
            {replaying && <IntroReplay onDone={() => setReplaying(false)} />}
          </span>
        </Row>
      );
      case 'star': return (
        <Row key={id} id={id} flash={flash} title={rows.star.title} hint={rows.star.hint}>
          <a className="cp-button" href={REPOSITORY} target="_blank" rel="noreferrer" onClick={markStarred}><StarIcon />{rows.star.action}</a>
        </Row>
      );
      case 'computerApps': return onDevice ? null : <AgreedAppsRow key={id} id={id} flash={flash} />;
    }
  };

  /** What a section shows: its groups of rows, or the usage view, or the shortcuts. */
  const showNews = () => store().openShowcase('whatsNew');
  /** what the one row of a group would only say again under its title */
  const groupNotes: Partial<Record<GroupId, string>> = {
    theme: words.rows.windowStyle.hint, wallpaper: words.rows.wallpaper.hint, rules: t.settings.rules.intro, yourTags: words.rows.savedTags.hint, scripts: words.rows.projectScripts.hint,
  };
  const body = (shown: SettingsSection) => {
    if (shown === 'usage') return <UsagePanel />;
    if (shown === 'keys') return <KeysPanel tools={keysTools} />;
    if (shown === 'devices') return limited ? null : <DevicesPanel wanted={draft} change={change} />;
    if (shown === 'shortcuts') return <Shortcuts />;
    if (shown === 'logs') return <LogsPanel />;
    const groups = (LAYOUT[shown] ?? []).filter(([, rows]) => rows.some((id) => rowShown(scope, id))).map(([group, rows]) => (
      <Group key={group} title={words.groups[group]} note={groupNotes[group]}>{rows.map(row)}</Group>
    ));
    if (shown === 'office') return <><LookPreview draft={draft} />{groups}</>;
    if (shown === 'about') return <><AboutHero />{replaying && <IntroReplay onDone={() => setReplaying(false)} />}<AboutPrograms />{groups}<AboutMore onNews={showNews} onIntro={() => setReplaying(true)} onStar={markStarred} /></>;
    if (shown === 'accounts') return <><AccountsPanel />{groups}</>;
    if (shown === 'memory') return <>{groups}<MemoryPanel /></>;
    if (limited) return groups;
    if (shown === 'connections') return <><MessengersGroup />{groups}<AccessGroup /></>;
    return shown === 'git' ? <>{groups}<ForgesGroup /></> : groups;
  };

  const head = (shown: SettingsSection) => (shown === 'accounts' && !limited ? <CreateButton label={t.common.accounts.add} onClick={() => setAdding(true)} /> : shown === 'keys' ? <span ref={setKeysTools} className="cp-sheet__actions" /> : shown === 'logs' ? <LogsTools /> : null);
  const navigate = (next: SettingsSection) => { goTo(next); setStep('section'); };
  const searching = !!matches;
  const rows = words.rows;
  return (
    <div className="cp-settings" data-step={searching ? 'search' : step} role="region" aria-label={t.settings.dialog.title}>
      <aside className="cp-settings__side">
        <div className="cp-settings__phone-bar">
          <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={close}><CloseIcon /></button>
          <h2>{t.settings.dialog.title}</h2>
          <NoticeBand />
        </div>
        <SearchField ref={search} id="settings-search" label={words.search} value={query} shortcut={IS_MAC ? '⌘F' : 'Ctrl+F'} onChange={setQuery} />
        <nav className="cp-settings__nav" aria-label={words.menu}>
          {NAV.map(([group, ids]) => {
            const shown = ids.filter((id) => sections.includes(id));
            if (!shown.length) return null;
            return (
              <div key={group ?? 'top'} className="cp-settings__nav-group">
                {group && <h3 className="cp-settings__nav-title">{words.navGroups[group]}</h3>}
                {shown.map((id) => {
                  const Icon = SECTION_ICONS[id];
                  const count = counts[id];
                  return (
                    <button key={id} type="button" aria-current={!searching && id === section ? 'page' : undefined} onClick={() => navigate(id)}>
                      <Icon /><span>{words.sections[id]}</span>
                      {count ? <span className="cp-settings__count">{count}</span> : null}
                      {id === 'about' && news && <span className="cp-settings__dot" aria-hidden="true" />}
                      <ChevronRightIcon />
                    </button>
                  );
                })}
              </div>
            );
          })}
        </nav>
        <div className="cp-settings__foot">
          <span>{rows.version.title} <b>{__APP_VERSION__}</b></span>
        </div>
      </aside>
      <div className="cp-settings__main cp-sheet__scroll" ref={content}>
        <div className="cp-settings__phone-bar" data-section>
          <button type="button" className="cp-icon-button" aria-label={words.back} title={words.back} onClick={() => { setQuery(''); setStep('menu'); }}><BackIcon /></button>
          <h2>{searching ? words.search : words.sections[section]}</h2>
          <SaveNote status={status} />
          <NoticeBand />
        </div>
        <div className="cp-sheet">
          <SheetHead title={searching ? words.search : words.sections[section]} note={!searching && words.intros[section]}>
            <SaveNote status={status} />
            {!searching && head(section)}
          </SheetHead>
          {!searching && !PLAIN_SECTIONS.has(section) && <SettingsToc scroller={content} section={section} />}
          <div className="cp-prefs__content" data-section={searching ? 'search' : section}>
            {!searching && <>{section !== 'about' && <AppUpdateBanner />}<UpdateBanner /></>}
            {matches ? (
              matches.length ? sections.filter((id) => matches.some((entry) => entry.section === id)).map((id) => {
                const found = matches.filter((entry) => entry.section === id);
                const whole = found.some((entry) => entry.row === id);
                return (
                  <Group key={id} title={words.sections[id]}>
                    {whole ? (
                      <Row id={id} title={words.sections[id]} hint={words.intros[id]}>
                        <button type="button" className="cp-button" onClick={() => navigate(id)}>{words.open}</button>
                      </Row>
                    ) : found.map((entry) => row(entry.row as SettingRow))}
                  </Group>
                );
              }) : <EmptyState icon={<SearchIcon />} title={words.noMatch(query.trim())} text={t.common.empty.settings} />
            ) : body(section)}
          </div>
        </div>
      </div>
      <BannerStudio shownMod={draft.aquarium ? draft.bannerMod || null : null} onShow={(bannerMod) => change({ aquarium: true, bannerMod })} />
      {adding && <AccountDialog onClose={() => setAdding(false)} />}
    </div>
  );
}
