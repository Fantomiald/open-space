import { useMemo, type ReactNode } from 'react';
import { hasNews, unreadMods } from '../../shared/dashboards.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { stateGroups, userQueue } from '../state/status.ts';
import { seatedRuns } from '../state/automata.ts';
import { notHidden } from '../state/teams.ts';
import { selectOutdatedCount, useSessions } from '../state/sessions.ts';
import { AutomatonIcon, DashboardIcon, PhoneIcon, SearchIcon, SessionsIcon, SettingsIcon, PipelineIcon, McpIcon, ModsIcon, BrandMark } from './Icons.tsx';
import { dashboardsShown } from '../state/dashboards-shown.ts';
import { modsNews } from '../state/mods-news.ts';
import { RailMods } from './RailMods.tsx';
import { RailPageSlot } from './RailPages.tsx';
import { RailShortcuts, useRailMenu } from './RailShortcuts.tsx';
import { QuotaMeter } from './QuotaMeter.tsx';
import { AccountSwitcher, useSeveralAccounts } from './Accounts.tsx';
import { isPaused, isWorking, sessionsSignal, type SessionsSignal } from '../state/queue.ts';
import { useShortcutText } from './useShortcut.ts';
import { Fibre } from './Fibre.tsx';
import { isDevice, isLimited } from '../state/scope.ts';
import { useCan } from './useCan.ts';
import { usePhone } from '../lib/phone.ts';

export function Header() {
  const view = useSessions((s) => s.view);
  const automataOpen = useSessions((s) => s.automataOpen);
  const openAutomata = useSessions((s) => s.openAutomata);
  const teamsOpen = useSessions((s) => s.teamsOpen);
  const openTeams = useSessions((s) => s.openTeams);
  const addons = useSessions((s) => s.addons);
  const openAddons = useSessions((s) => s.openAddons);
  const managesTools = useCan('addTool');
  const modsUnread = useSessions(modsNews);
  const recapOpen = useSessions((s) => s.recapOpen);
  const openRecap = useSessions((s) => s.openRecap);
  const setView = useSessions((s) => s.setView);
  const phone = usePhone();
  const connection = useSessions((s) => s.connection);
  const automata = useSessions((s) => s.automata);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const modsShown = useSessions((s) => !isLimited(s.scope) || !!s.mods?.length);
  const hasDashboards = useSessions(dashboardsShown);
  // a mod on a dashboard has something new: a dot on the dashboards' button, until they are shown
  const dashboardsNews = useSessions((s) => {
    const unread = unreadMods(s.mods);
    return s.view !== 'dashboards' && unread.size > 0 && (s.preferences.dashboards ?? []).some((dashboard) => hasNews(dashboard, unread));
  });
  const runs = useSessions((s) => s.teams.runs);
  const counts = useMemo(() => {
    const list = Object.values(sessions).filter(notHidden);
    const queue = userQueue(list, runs, seen);
    const active = stateGroups(list, seen, 'active').flat();
    return { waiting: queue.length, active: active.length, signal: sessionsSignal(queue, active.some((each) => isWorking(each) && !isPaused(each))), automata: stateGroups(list, seen, 'automata').flat().length + seatedRuns(automata).length };
  }, [sessions, seen, automata, runs]);

  const words = t.common.header;
  const modPage = useSessions((s) => s.modPage);
  const { railTriggers, railMenu } = useRailMenu();
  const sessionsShown = !modPage && view === 'focus' && !automataOpen && !teamsOpen && !addons && !recapOpen;
  return (
    <>
      <header className="cp-header" data-rail data-tooltip-side="right" {...railTriggers}>
        <div className="cp-header__where">
          {/* only when something is wrong: a live connection is the normal state */}
          {connection !== 'live' && <span className="cp-header__signal" data-connection={connection} title={words.disconnected} />}
          <h1 className="cp-sr-only">Atrium</h1>
          <Tooltip text={words.recap}>
            <button type="button" className="cp-header__home" aria-label={words.recap} aria-pressed={recapOpen} onClick={() => openRecap(!recapOpen)}><BrandMark /></button>
          </Tooltip>
          <nav className="cp-header__tabs" aria-label={words.rooms}>
            <Tab label={words.sessionsTab} pressed={sessionsShown} count={counts.waiting || counts.active} hot={sessionsShown && counts.waiting > 0} signal={sessionsShown ? null : counts.signal} onClick={() => { const { selectedId, closeOpen } = useSessions.getState(); if (phone && view === 'focus' && selectedId) closeOpen(selectedId); setView('focus'); }}><SessionsIcon /></Tab>
            <RailPageSlot page="pipelines" label={words.teamsTab} isOpen={teamsOpen}>
              <Tab label={words.teamsTab} pressed={teamsOpen} onClick={() => openTeams(true)}><PipelineIcon /></Tab>
            </RailPageSlot>
            <RailPageSlot page="automata" label={words.automataTab} isOpen={automataOpen}>
              <Tab label={words.automataTab} pressed={automataOpen} count={counts.automata} signal={!automataOpen && counts.automata > 0 ? 'working' : null} onClick={() => openAutomata(true)}><AutomatonIcon /></Tab>
            </RailPageSlot>
            {managesTools && (
              <RailPageSlot page="tools" label={words.tools} isOpen={addons === 'tools'}>
                <Tab label={words.tools} pressed={addons === 'tools'} onClick={() => openAddons('tools')}><McpIcon /></Tab>
              </RailPageSlot>
            )}
            {modsShown && (
              <RailPageSlot page="mods" label={words.mods} isOpen={addons === 'mods'}>
                <Tab label={words.mods} title={modsUnread ? t.mods.news : undefined} pressed={addons === 'mods'} news={modsUnread} onClick={() => openAddons('mods')}><ModsIcon /></Tab>
              </RailPageSlot>
            )}
            {hasDashboards && (
              <RailPageSlot page="dashboards" label={words.dashboards} isOpen={view === 'dashboards'}>
                <Tab label={words.dashboards} title={dashboardsNews ? words.dashboardsNews : undefined} pressed={view === 'dashboards'} news={dashboardsNews} onClick={() => setView('dashboards')}><DashboardIcon /></Tab>
              </RailPageSlot>
            )}
          </nav>
          <RailMods />
          <RailShortcuts />
        </div>
        {/* the dashboards' tabs and buttons, put here by Dashboards.tsx: the grid keeps the whole page under the header */}
        <div className="cp-header__tools"><HeaderTools /></div>
      </header>
      {railMenu}
    </>
  );
}

function HeaderTools() {
  const quota = useSessions((s) => s.quota);
  const severalAccounts = useSeveralAccounts();
  const openPalette = useSessions((s) => s.openPalette);
  const openSettings = useSessions((s) => s.openSettings);
  const settingsOpen = useSessions((s) => s.settingsOpen);
  const outdated = useSessions(selectOutdatedCount);
  const appReady = useSessions((s) => s.appUpdate?.state === 'ready');
  const paletteKeys = useShortcutText('search');
  const settingsKeys = useShortcutText('settings');
  const words = t.common.header;
  return (
    <>
      <Tooltip text={words.searchTitle(paletteKeys)}>
        <button type="button" className="cp-button cp-header__search" data-variant="quiet" onClick={() => openPalette(true)} aria-label={words.search}>
          <SearchIcon /><span className="cp-header__search-label">{t.focus.searchEverywhere}</span><kbd className="cp-kbd">{paletteKeys}</kbd>
        </button>
      </Tooltip>
      {!severalAccounts && <QuotaMeter quota={quota} />}
      <AccountSwitcher />
      <PhoneAccessAlert />
      <Tooltip text={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settingsTitle(settingsKeys)}>
        <button
          type="button" className="cp-icon-button cp-header__settings" data-alert={appReady || outdated > 0} aria-pressed={settingsOpen} onClick={() => openSettings(!settingsOpen)}
          aria-label={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settings}
        >
          <SettingsIcon />
        </button>
      </Tooltip>
    </>
  );
}

function Tab({ label, title, aria, pressed, count = 0, hot, signal, news, onClick, children }: { label: string; title?: string; aria?: string; pressed: boolean; count?: number; hot?: boolean; signal?: SessionsSignal | null; news?: boolean; onClick: () => void; children: ReactNode }) {
  const settingsOpen = useSessions((s) => s.settingsOpen);
  const button = (
    <button type="button" className="cp-header__tab" aria-pressed={pressed && !settingsOpen} aria-label={aria ?? label} data-news={news || undefined} onClick={onClick}>
      {children}<span className="cp-header__tab-label">{label}</span>{count > 0 && <span className="cp-header__room-count" data-hot={hot || undefined} data-signal={signal ?? undefined} aria-hidden="true">{signal === 'ask' ? '!' : count}{signal === 'working' && <Fibre />}</span>}
    </button>
  );
  return <Tooltip text={title ?? label}>{button}</Tooltip>;
}

/**
 * On this computer only, while the phone's access is switched on but does not work (Tailscale stopped, signed out, a
 * `tailscale serve` refused): a phone with a warning dot, why in its tooltip, Settings > Devices on a click. Nothing
 * while it is starting, nor on a linked phone (it has a scope).
 */
function PhoneAccessAlert() {
  const down = useSessions((s) => {
    const access = s.devices.access.tailscale;
    return !isDevice(s.scope) && s.preferences.phoneAccess && access.state === 'waiting' && access.reason !== 'starting' ? access.reason : null;
  });
  const openSettings = useSessions((s) => s.openSettings);
  if (!down) return null;
  const text = t.common.header.phoneDown(t.settings.devices.reasons[down]);
  return (
    <Tooltip text={text}>
      <button type="button" className="cp-icon-button cp-header__phone" data-alert="true" aria-label={text} onClick={() => openSettings(true, 'devices')}>
        <PhoneIcon />
      </button>
    </Tooltip>
  );
}

