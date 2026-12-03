import { useEffect, useMemo, useRef } from 'react';
import { hasNews, unreadMods } from '../../shared/dashboards.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { plural, t } from '../i18n/index.ts';
import { roomSessions, type RoomKind } from '../room/cast.ts';
import { seatedRuns } from '../state/automata.ts';
import { selectOutdatedCount, useSessions, type View } from '../state/sessions.ts';
import { useProjects } from '../state/useProjects.ts';
import { AutomatonIcon, DashboardIcon, DeskIcon, FocusIcon, PhoneIcon, SearchIcon, SettingsIcon, SofaIcon } from './Icons.tsx';
import { ModsButton } from './ModsPanel.tsx';
import { QuotaMeter } from './QuotaMeter.tsx';
import { AccountSwitcher } from './Accounts.tsx';
import { Radio } from './Radio.tsx';
import { useShortcutText } from './useShortcut.ts';
import { usePhone } from '../lib/phone.ts';
import { isDevice, isLimited } from '../state/scope.ts';

/** The rooms; the server room is always there, as the triggers are made from it (ServerRoomEmpty when it is empty, its orb after). */
const VIEWS = [['salle', DeskIcon, 'office'], ['repos', SofaIcon, 'lounge'], ['automates', AutomatonIcon, 'automata']] as const satisfies readonly (readonly [View, () => unknown, RoomKind])[];
export const DASHBOARDS_BAR = 'cp-dashboards-bar';

export function Header() {
  const view = useSessions((s) => s.view);
  const phone = usePhone();
  const setView = useSessions((s) => s.setView);
  const quota = useSessions((s) => s.quota);
  const connection = useSessions((s) => s.connection);
  const openPalette = useSessions((s) => s.openPalette);
  const openSettings = useSessions((s) => s.openSettings);
  // off in the settings, the radio leaves its room to the rest
  const radio = useSessions((s) => s.preferences.radio !== false);
  const automata = useSessions((s) => s.automata);
  const outdated = useSessions(selectOutdatedCount);
  const appReady = useSessions((s) => s.appUpdate?.state === 'ready');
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
    return { office: roomSessions(list, seen, 'office').flat().length, lounge: roomSessions(list, seen, 'lounge').flat().length, automata: roomSessions(list, seen, 'automata').flat().length + seatedRuns(automata).length };
  }, [sessions, seen, automata]);

  // the user's own shortcuts (Settings > Shortcuts), as App.tsx listens to them
  const paletteKeys = useShortcutText('search');
  const focusKeys = useShortcutText('focus');
  const settingsKeys = useShortcutText('settings');

  const words = t.common.header;
  return (
    <header className="cp-header">
      <div className="cp-header__where">
        {/* only when something is wrong: a live connection is the normal state */}
        {connection !== 'live' && <span className="cp-header__signal" data-connection={connection} title={words.disconnected} />}
        <h1 className="cp-sr-only">Open Space</h1>
        <nav className="cp-segmented" data-icons aria-label={words.rooms}>
          {!phone && VIEWS.map(([id, ViewIcon, room]) => (
            <Tooltip key={id} text={words[room]}>
              <button type="button" aria-pressed={view === id} aria-label={words.roomSessions(words[room], room === 'automata' ? plural(counts[room], words.automaton, words.automatons) : plural(counts[room], words.session, words.sessions))} onClick={() => setView(id)}>
                <ViewIcon />{counts[room] > 0 && <span className="cp-header__room-count" aria-hidden="true">{counts[room]}</span>}
              </button>
            </Tooltip>
          ))}
          {modsShown && (
            <Tooltip text={dashboardsNews ? words.dashboardsNews : words.dashboardsTitle}>
              <button type="button" aria-pressed={view === 'dashboards'} aria-label={dashboardsNews ? words.dashboardsNews : words.dashboards} data-news={dashboardsNews || undefined} onClick={() => setView('dashboards')}>
                <DashboardIcon />
              </button>
            </Tooltip>
          )}
          {!phone && <span className="cp-header__divider" aria-hidden="true" />}
          <Tooltip text={words.focusTitle(focusKeys)}>
            <button type="button" aria-pressed={view === 'focus'} aria-label={words.focus} onClick={() => setView('focus')}>
              <FocusIcon />
            </button>
          </Tooltip>
        </nav>
      </div>
      <ProjectFilter />
      {radio && !phone && <Radio />}
      {/* the dashboards' tabs and buttons, put here by Dashboards.tsx: the grid keeps the whole page under the header */}
      {view === 'dashboards' && <div className="cp-header__dashboards" id={DASHBOARDS_BAR} />}
      <div className="cp-header__tools">
        <AccountSwitcher />
        {quota && <QuotaMeter quota={quota} />}
        <PhoneAccessAlert />
        {modsShown && <ModsButton />}
        <Tooltip text={words.searchTitle}>
          <button type="button" className="cp-button cp-header__search" data-variant="quiet" onClick={() => openPalette(true)} aria-label={words.search}>
            <SearchIcon /><kbd className="cp-kbd">{paletteKeys}</kbd>
          </button>
        </Tooltip>
        <Tooltip text={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settingsTitle(settingsKeys)}>
          <button
            type="button" className="cp-icon-button cp-header__settings" data-alert={appReady || outdated > 0} onClick={() => openSettings(true)}
            aria-label={appReady ? words.settingsAppUpdate : outdated ? words.settingsUpdate : words.settings}
          >
            <SettingsIcon />
          </button>
        </Tooltip>
      </div>
    </header>
  );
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

/** One pill per folder the sessions work in, once there are two or more: a click keeps that project's sessions in sight, a second one shows them all. */
function ProjectFilter() {
  const { projects, project } = useProjects();
  const setProject = useSessions((s) => s.setProject);
  // the pill scrolls when the projects overflow it: the one picked stays in sight
  const pill = useRef<HTMLDivElement>(null);
  useEffect(() => { pill.current?.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }, [project, projects.length]);
  if (projects.length < 2) return null;
  const words = t.common.header;
  const total = projects.reduce((sum, { count }) => sum + count, 0);
  return (
    <div className="cp-header__projects" ref={pill}>
      <div className="cp-segmented" role="group" aria-label={words.projects}>
        <button type="button" aria-pressed={project === ''} title={words.allProjectsTitle} onClick={() => setProject('')}>
          {words.allProjects}<span className="cp-header__room-count">{total}</span>
        </button>
        {projects.map(({ folder, name, count, waiting }) => (
          <button
            key={folder} type="button" aria-pressed={project === folder} title={words.projectTitle(folder, waiting)}
            onClick={() => setProject(project === folder ? '' : folder)}
          >
            {name}<span className="cp-header__room-count" data-waiting={waiting}>{count}</span>
          </button>
        ))}
      </div>
    </div>
  );
}
