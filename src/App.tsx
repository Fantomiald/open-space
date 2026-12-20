import { Activity, useEffect } from 'react';
import { BoardDialog } from './command/BoardDialog.tsx';
import { BranchesDialog } from './command/BranchesDialog.tsx';
import { AutomataDialog } from './command/AutomataDialog.tsx';
import { AutomataPage } from './command/AutomataBoard.tsx';
import { TeamsDialog, TeamsPage } from './command/TeamsDialog.tsx';
import { ModsDialog } from './command/ModsPanel.tsx';
import { ModWindows } from './command/ModWindows.tsx';
import { Dashboards } from './command/Dashboards.tsx';
import { BrowserPip } from './command/BrowserPip.tsx';
import { SearchPalette } from './command/SearchPalette.tsx';
import { CopyOnSelect } from './command/CopyOnSelect.tsx';
import { CrewDialog } from './command/CrewDialog.tsx';
import { Onboarding } from './command/Onboarding.tsx';
import { SettingsDialog } from './command/SettingsDialog.tsx';
import { Header } from './command/Header.tsx';
import { Launcher } from './command/Launcher.tsx';
import { AttentionAnnouncer, Notices } from './command/Notices.tsx';
import { activeProject, projectsOf } from './state/projects.ts';
import { RoomView } from './room/RoomView.tsx';
import { ServerRoomEmpty } from './command/ServerRoomEmpty.tsx';
import { SessionList } from './command/SessionList.tsx';
import { Sky, refreshFrost } from './room/Sky.tsx';
import { chibiBust, chibiIcon } from './room/chibi.ts';
import { useFestival } from './room/useFestival.ts';
import { usePageStyle } from './command/usePageStyle.ts';
import { useCacheAlerts } from './command/useCacheAlerts.ts';
import { followOutWindows } from './net/out.ts';
import { parseBackHash, parseOut } from './state/out.ts';
import { setRoomTheme } from './room/themes/index.ts';
import { Stack } from './command/Stack.tsx';
import { BareHint } from './command/BareHint.tsx';
import { StatusPanel } from './command/StatusPanel.tsx';
import { TrustDialog } from './command/TrustDialog.tsx';
import { WhatsNew } from './command/WhatsNewDialog.tsx';
import { useAltKey } from './lib/drag.ts';
import { defaultFolder } from './lib/format.ts';
import { runningShells } from './state/feed.ts';
import { runSessions } from './state/teams.ts';
import { can, isLimited } from './state/scope.ts';
import { isRunning } from './state/labels.ts';
import { selectAttentionCount, useSessions } from './state/sessions.ts';
import { keyForShell, openTerminal } from './state/terminals.ts';
import { tabTitle } from './state/queue.ts';
import { usePhone } from './lib/phone.ts';
import { usePhoneBack } from './command/usePhoneBack.ts';
import { actionOf, comboOf, resolveShortcuts, type ShortcutAction } from '../shared/shortcuts.ts';

/** What tells that the user is at this computer's page, reported every 30 s at most (presence `input`). */
const TOUCHES = ['pointerdown', 'keydown', 'wheel'] as const;
const TOUCH_REPORT_MS = 30_000;

const isTyping = (target: EventTarget | null) =>
  target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

export function App() {
  // Alt held shows the grab cursors over the room and the windows (drag.ts)
  useAltKey();
  const view = useSessions((s) => s.view);
  const mode = useSessions((s) => s.mode);
  const phone = usePhone();
  usePhoneBack(phone);
  useEffect(() => { document.documentElement.dataset.mode = mode; }, [mode]);
  // on a phone, the sessions' list in place of the rooms: the pixel office has no room there
  // nor the dashboards on a linked phone without a mod (Header.tsx hides their button)
  const noMods = useSessions((s) => isLimited(s.scope) && !s.mods?.length);
  useEffect(() => {
    if ((phone && view !== 'focus' && view !== 'dashboards') || (noMods && view === 'dashboards')) useSessions.getState().setView('focus');
  }, [phone, view, noMods]);
  // the server room is always there to go to; it fills up once there is a trigger or the external runs' folder
  const room = view === 'repos' ? 'lounge' : view === 'automates' ? 'automata' : 'office';
  const day = useFestival();
  // the room and the sky read the theme as they paint: set before they mount again for it (their keys)
  const theme = useSessions((s) => s.preferences.theme);
  setRoomTheme(theme);
  const attention = useSessions(selectAttentionCount);
  const selectedId = useSessions((s) => s.selectedId);
  const openIds = useSessions((s) => s.openIds);
  const docked = useSessions((s) => s.columns.length > 0);
  const live = useSessions((s) => s.connection === 'live');
  const known = useSessions((s) => s.claude !== null);
  const onboarded = useSessions((s) => s.onboarded);
  const automataPage = useSessions((s) => s.automataOpen && s.mode === 'focus' && s.view === 'focus');
  const teamsPage = useSessions((s) => s.teamsOpen && s.mode === 'focus' && s.view === 'focus');
  const bare = useSessions((s) => s.uiHidden && s.view !== 'focus' && s.view !== 'dashboards');
  usePageStyle();
  useCacheAlerts();

  useEffect(() => { document.title = tabTitle(attention); }, [attention]);
  // the frost of the panes showed the room for up to a second after it went away (focus mode): drawn again at once
  useEffect(() => { const frame = requestAnimationFrame(refreshFrost); return () => cancelAnimationFrame(frame); }, [view]);

  // the user's own bust: the tab's icon, and the macOS app's (kept by the server, see scripts/macos-app.py)
  const selfLook = useSessions((s) => s.crew.find((member) => member.self)?.look);
  const onDevice = useSessions((s) => s.device !== null);
  useEffect(() => {
    if (!selfLook) return;
    const icon = document.querySelector<HTMLLinkElement>('link[rel="icon"]');
    if (icon) { icon.type = 'image/png'; icon.href = chibiIcon(selfLook).toDataURL('image/png'); }
    // the Mac app's icon is the computer's business, not a linked phone's
    if (live && !onDevice) useSessions.getState().send({ t: 'avatar', png: chibiBust(selfLook).toDataURL('image/png').split(',')[1] });
  }, [selfLook, live, onDevice]);

  // what happened in the open session while the tab was hidden is seen once the tab is back
  useEffect(() => {
    const onVisible = () => {
      const state = useSessions.getState();
      if (document.visibilityState === 'visible' && state.selectedId) state.markSeen(state.selectedId);
    };
    document.addEventListener('visibilitychange', onVisible);
    return () => document.removeEventListener('visibilitychange', onVisible);
  }, []);

  // whether this tab is in front: the server sends no macOS notification while one is (the page rings instead). On this
  // computer, also when its user touches it (on coming back, then every 30 s at most): no notification goes to the
  // phones while they are at it (server/push.ts). A phone's page counts by being in front alone.
  useEffect(() => {
    if (!live) return;
    const inFront = () => document.visibilityState === 'visible' && document.hasFocus();
    let touchedAt = 0;
    const report = (input: boolean) => {
      if (input) touchedAt = Date.now();
      useSessions.getState().send({ t: 'presence', active: inFront(), ...(input ? { input: true as const } : {}) });
    };
    const changed = () => report(!onDevice && inFront());
    const touched = () => { if (!onDevice && inFront() && Date.now() - touchedAt >= TOUCH_REPORT_MS) report(true); };
    changed();
    document.addEventListener('visibilitychange', changed);
    window.addEventListener('focus', changed);
    window.addEventListener('blur', changed);
    for (const type of TOUCHES) window.addEventListener(type, touched, { passive: true, capture: true });
    return () => {
      document.removeEventListener('visibilitychange', changed);
      window.removeEventListener('focus', changed);
      window.removeEventListener('blur', changed);
      for (const type of TOUCHES) window.removeEventListener(type, touched, { capture: true });
    };
  }, [live, onDevice]);

  // a link to a session (a click on a macOS notification opens the page on #session=<id>) opens it; #mod=<id> and
  // #browser=<id>:<lane> too, when a window out is put back (src/state/out.ts)
  useEffect(() => {
    if (!known) return;
    const openLinked = () => {
      const target = parseBackHash(location.hash);
      if (!target) return;
      history.replaceState(null, '', location.pathname + location.search);
      useSessions.getState().putBack(target);
    };
    openLinked();
    window.addEventListener('hashchange', openLinked);
    return () => window.removeEventListener('hashchange', openLinked);
  }, [known]);

  // the windows taken out of this page, which say so as they open and close
  useEffect(() => followOutWindows({
    out: (key) => useSessions.getState().noteOut(key, true),
    gone: (key) => useSessions.getState().noteOut(key, false),
    back: (key) => { const target = parseOut(key); if (target) useSessions.getState().putBack(target); },
    seen: (sessionId) => useSessions.getState().markSeen(sessionId),
  }), []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // in a terminal, every key is the shell's, but the one that hides it
      if (keyForShell(e)) return;
      const state = useSessions.getState();
      const target = e.target instanceof HTMLElement ? e.target : null;
      const dialogOpen = () => !!document.querySelector('dialog[open]');
      // the shortcuts as the user set them (Settings > Shortcuts, shared/shortcuts.ts)
      const combo = comboOf(e);
      const action = combo ? actionOf(combo, resolveShortcuts(state.preferences.shortcuts)) : undefined;
      // one without Cmd or Ctrl types in a field or acts in a dialog: it only works outside them, after Escape
      const plain = !!combo && !combo.startsWith('Mod+');
      // what a shortcut does; false when it does nothing here, and the key goes on
      const run = (what: ShortcutAction): boolean => {
        // everything but the room steps aside to see and click it, and comes back. In the message field Tab does
        // nothing, so a Tab pressed while writing neither hides the sessions nor leaves the field; other fields, a
        // dialog or the command suggestions keep it. Focus mode and the dashboards have no room to see.
        if (what === 'hide') {
          if (state.view === 'focus' || state.view === 'dashboards' || e.defaultPrevented || dialogOpen()) return false;
          if (e.key === 'Tab' && target?.matches('.cp-composer textarea')) { e.preventDefault(); return true; }
          if (isTyping(target)) return false;
          e.preventDefault();
          if (state.uiHidden) {
            state.hideUi(false);
            if (state.selectedId && state.openIds.length) document.getElementById(`composer-field-${state.selectedId}`)?.focus({ preventScroll: true });
          } else {
            target?.blur();
            state.hideUi(true);
          }
          return true;
        }
        if ((plain || what === 'newSession' || what === 'quickSession') && (isTyping(target) || dialogOpen())) return false;
        switch (what) {
          case 'terminal': e.preventDefault(); openTerminal(state.selectedId); return true;
          case 'search': e.preventDefault(); state.openPalette(!state.paletteOpen); return true;
          case 'settings': e.preventDefault(); state.openSettings(!state.settingsOpen); return true;
          case 'focus': e.preventDefault(); state.setMode(state.mode === 'focus' ? 'pixel' : 'focus'); return true;
          // with a session open, its thread (the browser's own search does not see folded actions)
          case 'threadSearch':
            if (!state.selectedId || dialogOpen()) return false;
            e.preventDefault();
            state.openSearch(true);
            document.getElementById('feed-search')?.focus();
            return true;
          // quickSession: a session at once, in the project picked in the header (else the default folder) with the
          // default model and mode, opened to write to it; newSession: the launcher's field
          case 'newSession': case 'quickSession': {
            e.preventDefault();
            const { preferences } = state;
            // the dashboards hold no session: back to the office to write it
            if (state.view === 'dashboards') state.setView(state.mode === 'focus' ? 'focus' : state.room);
            if (what === 'quickSession') state.createSession({ cwd: defaultFolder(state.roots, activeProject(projectsOf(Object.values(state.sessions), state.seen, state.teams.runs), state.project) || preferences.defaultFolder), model: preferences.model, ...(preferences.effort ? { effort: preferences.effort } : {}), permissionMode: preferences.permissionMode });
            else state.openNewSession({});
            return true;
          }
        }
      };
      if (action && !plain && run(action)) return;
      // Escape, as in Claude Code: interrupts the open session while it works and stops its "!" commands (even from the
      // message field); otherwise, outside a field, it hides the panel. A dialog, or the command suggestions of a field,
      // take it first.
      if (e.key === 'Escape' && !e.isComposing && !document.querySelector('dialog[open]')) {
        // the launcher open beside the sessions (focus mode) closes first
        if (state.launcherOpen) { e.preventDefault(); state.closeLauncher(); return; }
        const session = state.selectedId ? state.sessions[state.selectedId] : undefined;
        // the side question (/btw), then a side view (changes, browser...), close before the session is interrupted
        if (session && state.asides[session.id]) { e.preventDefault(); state.send({ t: 'asideClose', sessionId: session.id }); return; }
        // in the files, Escape belongs to the editor (its search) and the tree's fields
        if (session && state.panelView !== 'thread' && !(e.target instanceof Element && e.target.closest('.cp-files'))) { e.preventDefault(); state.showPanel('thread'); return; }
        const group = session?.team && (state.teamView[session.team.runId] ?? 'salon') === 'salon' ? state.teams.runs.find((run) => run.id === session.team!.runId) : undefined;
        if (group && !group.ended && !group.halted && runSessions(group, state.sessions).some((each) => isRunning(each) && each.state !== 'starting')) {
          e.preventDefault();
          state.haltTeamRun(group.id);
          return;
        }
        const shells = session ? runningShells(state.logs[session.id] ?? []) : [];
        const working = session && isRunning(session) && session.state !== 'starting';
        if (session && (working || shells.length)) {
          e.preventDefault();
          if (can(state.scope, 'stopShell')) for (const shellId of shells) state.send({ t: 'stopShell', sessionId: session.id, shellId });
          if (working) state.send({ t: 'interrupt', sessionId: session.id });
          return;
        }
        if (state.zoomedId) { e.preventDefault(); state.zoom(null); return; }
        if (session && !isTyping(target)) { state.closeOpen(session.id); return; }
      }
      if (action && plain && run(action)) return;
      // Alt+1…9 (by the key's place, whatever the layout): a new request in the header's first, second… project.
      // Not while typing: on a Mac, Alt+digit types characters ({ on a French keyboard).
      const digit = /^Digit([1-9])$/.exec(e.code);
      if (digit && e.altKey && !e.metaKey && !e.ctrlKey && !e.shiftKey && !isTyping(target) && !dialogOpen()) {
        const project = projectsOf(Object.values(state.sessions), state.seen, state.teams.runs)[Number(digit[1]) - 1];
        if (project) { e.preventDefault(); state.openNewSession({ folder: project.folder }); }
        return;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // a session or a mod's window opened from the dashboards (the search, the mods' dialog, a notification) is shown in the office
  useEffect(() => useSessions.subscribe((s, before) => {
    if (s.view !== 'dashboards') return;
    const session = s.selectedId && s.selectedId !== before.selectedId;
    const mod = s.openMods.some((id) => !before.openMods.includes(id));
    if (session || mod) s.setView(s.mode === 'focus' ? 'focus' : s.room);
  }), []);

  useEffect(() => {
    const onResize = () => useSessions.getState().fitOpen();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // the first start: nothing else until the user said who they are and where sessions may work
  if (known && !onboarded) return <div className="cp-app"><Notices /><Onboarding /></div>;

  return (
    <div className="cp-app" data-view={view} data-mode={mode} data-bare={bare}>
      {mode === 'pixel' && <Sky key={theme} festival={day.festival} />}
      <Header />
      <Notices />
      {/* the dashboards show no session: one still selected must not take their place on a narrow screen */}
      <main className="cp-main" data-detail={view !== 'dashboards' && !automataPage && !teamsPage && selectedId !== null} data-view={view} data-page={automataPage || teamsPage ? 'automata' : undefined}>
        <div className="cp-main__content">
          {teamsPage ? <TeamsPage /> : automataPage ? <AutomataPage /> : view === 'dashboards' ? <Dashboards /> : view === 'focus' ? null : <RoomView key={`${room}:${theme}:${day.festival}:${day.guests.join()}`} room={room} day={day} />}
          {/* in focus mode the list stays mounted, hidden, behind the mods and the pages: drawing it again for every session froze the page for a moment on the way back */}
          {mode === 'focus' && <Activity mode={view === 'focus' && !teamsPage && !automataPage ? 'visible' : 'hidden'}><SessionList /></Activity>}
          {room === 'automata' && view !== 'focus' && <ServerRoomEmpty />}
        </div>
        {/* docked mods keep their place in the grid, the launcher beside them; the dashboards are the mods alone */}
        {/* the open windows stay mounted, hidden, behind the mods and the pages: their conversations are not built again on the way back */}
        {openIds.length || docked
          ? <Activity mode={view === 'dashboards' || automataPage || teamsPage ? 'hidden' : 'visible'}><Stack /></Activity>
          : view === 'dashboards' || automataPage || teamsPage ? null : <Launcher />}
      </main>
      {view !== 'focus' && view !== 'dashboards' && <StatusPanel />}
      {view !== 'dashboards' && <ModWindows />}
      <BrowserPip />
      {bare && <BareHint />}
      <SearchPalette />
      <CopyOnSelect />
      <CrewDialog />
      <SettingsDialog />
      <BoardDialog />
      <BranchesDialog />
      <AutomataDialog />
      <TeamsDialog />
      <ModsDialog />
      <TrustDialog />
      {known && <WhatsNew />}
      <AttentionAnnouncer />
    </div>
  );
}
