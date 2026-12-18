import { useMemo, type ReactNode } from 'react';
import { hasNews, unreadMods } from '../../shared/dashboards.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { plural, t } from '../i18n/index.ts';
import { roomSessions, type RoomKind } from '../room/cast.ts';
import { seatedRuns } from '../state/automata.ts';
import { runState } from '../state/teams.ts';
import { selectOutdatedCount, useSessions, type View } from '../state/sessions.ts';
import { AutomatonIcon, ColumnsIcon, DashboardIcon, DeskIcon, PhoneIcon, PixelArtIcon, SearchIcon, SessionsIcon, SettingsIcon, SofaIcon, PipelineIcon } from './Icons.tsx';
import { ModsButton } from './ModsPanel.tsx';
import { QuotaMeter } from './QuotaMeter.tsx';
import { AccountSwitcher } from './Accounts.tsx';
import { attentionQueue } from '../state/queue.ts';
import { useShortcutText } from './useShortcut.ts';
import { usePhone } from '../lib/phone.ts';
import { isDevice, isLimited } from '../state/scope.ts';

/** The rooms; the server room is always there, as the triggers are made from it (ServerRoomEmpty when it is empty, its orb after). */
const VIEWS = [['salle', DeskIcon, 'office'], ['repos', SofaIcon, 'lounge'], ['automates', AutomatonIcon, 'automata']] as const satisfies readonly (readonly [View, () => unknown, RoomKind])[];

export function Header() {
  const view = useSessions((s) => s.view);
  const mode = useSessions((s) => s.mode);
  const setMode = useSessions((s) => s.setMode);
  const automataOpen = useSessions((s) => s.automataOpen);
  const openAutomata = useSessions((s) => s.openAutomata);
  const teamsOpen = useSessions((s) => s.teamsOpen);
  const openTeams = useSessions((s) => s.openTeams);
  const teamsWorking = useSessions((s) => s.teams.runs.filter((run) => runState(run, s.sessions, s.seen) !== 'resting').length);
  const phone = usePhone();
  const setView = useSessions((s) => s.setView);
  const connection = useSessions((s) => s.connection);
  const automata = useSessions((s) => s.automata);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  // a linked phone opens the mods the computer made: without any, neither their button nor the dashboards
  const modsShown = useSessions((s) => !isLimited(s.scope) || !!s.mods?.length);
  // a mod on a dashboard has something new: a dot on the dashboards' button, until they are shown
  const dashboardsNews = useSessions((s) => {
    const unread = unreadMods(s.mods);
    return s.view !== 'dashboards' && unread.size > 0 && (s.preferences.dashboards ?? []).some((dashboard) => hasNews(dashboard, unread));
  });
  // how many sessions each room holds, the way the rooms themselves place them
  const counts = useMemo(() => {
    const list = Object.values(sessions);
    // the server room: the triggers' runs, and every external run at work, with or without a capsule
    return { waiting: attentionQueue(list, seen).length, office: roomSessions(list, seen, 'office').flat().length, lounge: roomSessions(list, seen, 'lounge').flat().length, automata: roomSessions(list, seen, 'automata').flat().length + seatedRuns(automata).length };
  }, [sessions, seen, automata]);

  // the user's own shortcuts (Settings > Shortcuts), as App.tsx listens to them
  const focusKeys = useShortcutText('focus');

  const words = t.common.header;
  const rail = mode === 'focus' && !phone;
  return (
    <header className="cp-header" data-rail={rail || undefined} data-tooltip-side={rail ? 'right' : undefined}>
      <div className="cp-header__where">
        {/* only when something is wrong: a live connection is the normal state */}
        {connection !== 'live' && <span className="cp-header__signal" data-connection={connection} title={words.disconnected} />}
        <h1 className="cp-sr-only">Open Space</h1>
        {!phone && (
          <div className="cp-segmented cp-header__mode" data-icons role="radiogroup" aria-label={words.mode}>
            <Tooltip text={words.pixelArtTitle(focusKeys)}>
              <button type="button" role="radio" aria-checked={mode === 'pixel'} aria-label={words.pixelArt} onClick={() => setMode('pixel')}><PixelArtIcon /></button>
            </Tooltip>
            <Tooltip text={words.focusTitle(focusKeys)}>
              <button type="button" role="radio" aria-checked={mode === 'focus'} aria-label={words.focus} onClick={() => setMode('focus')}><ColumnsIcon /></button>
            </Tooltip>
          </div>
        )}
        <nav className="cp-header__tabs" data-icons={phone || undefined} aria-label={words.rooms}>
          {mode === 'focus' ? (
            <Tab label={words.sessionsTab} pressed={view === 'focus' && !automataOpen && !teamsOpen} count={counts.waiting || counts.office} hot={counts.waiting > 0} onClick={() => setView('focus')}><SessionsIcon /></Tab>
          ) : VIEWS.map(([id, ViewIcon, room]) => (
            <Tab key={id} label={room === 'automata' ? words.automataTab : words[room]} pressed={view === id} count={counts[room]}
              aria={words.roomSessions(words[room], room === 'automata' ? plural(counts[room], words.automaton, words.automatons) : plural(counts[room], words.session, words.sessions))}
              onClick={() => setView(id)}><ViewIcon /></Tab>
          ))}
          {mode !== 'focus' && <Tab label={words.teamsTab} pressed={teamsOpen} count={teamsWorking} onClick={() => openTeams(true)}><PipelineIcon /></Tab>}
          {mode === 'focus' && <Tab label={words.teamsTab} pressed={teamsOpen} count={teamsWorking} onClick={() => openTeams(true)}><PipelineIcon /></Tab>}
          {mode === 'focus' && <Tab label={words.automataTab} pressed={automataOpen} count={counts.automata} onClick={() => openAutomata(true)}><AutomatonIcon /></Tab>}
          {modsShown && (
            <Tab label={words.dashboards} title={dashboardsNews ? words.dashboardsNews : words.dashboardsTitle} pressed={view === 'dashboards'} news={dashboardsNews} onClick={() => setView('dashboards')}><DashboardIcon /></Tab>
          )}
        </nav>
      </div>
      {/* the dashboards' tabs and buttons, put here by Dashboards.tsx: the grid keeps the whole page under the header */}
      <div className="cp-header__tools"><HeaderTools part="all" /></div>
    </header>
  );
}

export function HeaderTools({ part }: { part: 'all' | 'main' | 'extra' }) {
  const quota = useSessions((s) => s.quota);
  const openPalette = useSessions((s) => s.openPalette);
  const openSettings = useSessions((s) => s.openSettings);
  const settingsOpen = useSessions((s) => s.settingsOpen);
  const outdated = useSessions(selectOutdatedCount);
  const appReady = useSessions((s) => s.appUpdate?.state === 'ready');
  const modsShown = useSessions((s) => !isLimited(s.scope) || !!s.mods?.length);
  const paletteKeys = useShortcutText('search');
  const settingsKeys = useShortcutText('settings');
  const words = t.common.header;
  const main = part !== 'extra', extra = part !== 'main';
  return (
    <>
      {main && (
        <Tooltip text={words.searchTitle}>
          <button type="button" className="cp-button cp-header__search" data-variant="quiet" onClick={() => openPalette(true)} aria-label={words.search}>
            <SearchIcon /><span className="cp-header__search-label">{t.focus.searchEverywhere}</span><kbd className="cp-kbd">{paletteKeys}</kbd>
          </button>
        </Tooltip>
      )}
      {extra && quota && <QuotaMeter quota={quota} />}
      {main && <AccountSwitcher />}
      {extra && <PhoneAccessAlert />}
      {extra && modsShown && <ModsButton />}
      {extra && (
        <Tooltip text={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settingsTitle(settingsKeys)}>
          <button
            type="button" className="cp-icon-button cp-header__settings" data-alert={appReady || outdated > 0} aria-pressed={settingsOpen} onClick={() => openSettings(!settingsOpen)}
            aria-label={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settings}
          >
            <SettingsIcon />
          </button>
        </Tooltip>
      )}
    </>
  );
}

function Tab({ label, title, aria, pressed, count = 0, hot, news, onClick, children }: { label: string; title?: string; aria?: string; pressed: boolean; count?: number; hot?: boolean; news?: boolean; onClick: () => void; children: ReactNode }) {
  const phone = usePhone();
  const rail = useSessions((s) => s.mode === 'focus') && !phone;
  const settingsOpen = useSessions((s) => s.settingsOpen);
  const button = (
    <button type="button" className="cp-header__tab" aria-pressed={pressed && !settingsOpen} aria-label={aria ?? label} data-news={news || undefined} onClick={onClick}>
      {children}<span className="cp-header__tab-label">{label}</span>{count > 0 && <span className="cp-header__room-count" data-hot={hot || undefined} aria-hidden="true">{count}</span>}
    </button>
  );
  return rail || (title && !phone) ? <Tooltip text={title ?? label}>{button}</Tooltip> : button;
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

