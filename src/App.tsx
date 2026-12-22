import { Activity, useEffect } from 'react';
import { BoardDialog } from './command/BoardDialog.tsx';
import { BranchesDialog } from './command/BranchesDialog.tsx';
import { AutomataPage } from './command/AutomataBoard.tsx';
import { TeamsPage } from './command/TeamsDialog.tsx';
import { RecapPage } from './command/RecapPage.tsx';
import { onTouch, touch } from './lib/touch.ts';
import { ABSENCE_MS, AWAY_MS } from '../shared/absence.ts';
import { ModsDialog } from './command/ModsPanel.tsx';
import { ModWindows } from './command/ModWindows.tsx';
import { Dashboards } from './command/Dashboards.tsx';
import { BrowserPip } from './command/BrowserPip.tsx';
import { ComputerBar } from './command/ComputerBar.tsx';
import { barSession } from './state/computer.ts';
import { SearchPalette } from './command/SearchPalette.tsx';
import { CopyOnSelect } from './command/CopyOnSelect.tsx';
import { Onboarding } from './command/Onboarding.tsx';
import { SettingsDialog } from './command/SettingsDialog.tsx';
import { Header } from './command/Header.tsx';
import { Launcher } from './command/Launcher.tsx';
import { AttentionAnnouncer, Notices } from './command/Notices.tsx';
import { activeProject, projectsOf } from './state/projects.ts';
import { SessionList } from './command/SessionList.tsx';
import { Aquarium } from './command/Aquarium.tsx';
import { usePageStyle } from './command/usePageStyle.ts';
import { useCacheAlerts } from './command/useCacheAlerts.ts';
import { followOutWindows } from './net/out.ts';
import { parseBackHash, parseOut } from './state/out.ts';
import { Stack } from './command/Stack.tsx';
import { shiftSlot } from './state/docking.ts';
import { TrustDialog } from './command/TrustDialog.tsx';
import { WhatsNew } from './command/WhatsNewDialog.tsx';
import { NoticeCards } from './command/NoticeCards.tsx';
import { useAltKey } from './lib/drag.ts';
import { defaultFolder } from './lib/format.ts';
import { readPreference, writePreference } from './lib/preferences.ts';
import { runningDrawings, runningShells } from './state/feed.ts';
import { runSessions } from './state/teams.ts';
import { can, isLimited } from './state/scope.ts';
import { isRunning } from './state/labels.ts';
import { escapeReachesSessions, selectAttentionCount, selectSessionsCovered, useSessions } from './state/sessions.ts';
import { keyForShell, openTerminal } from './state/terminals.ts';
import { tabTitle } from './state/queue.ts';
import { usePhone } from './lib/phone.ts';
import { usePhoneBack } from './command/usePhoneBack.ts';
import { actionOf, comboOf, resolveShortcuts, type ShortcutAction } from '../shared/shortcuts.ts';
import { TAG_PICKER_EVENT } from './command/TagEditor.tsx';

/** What tells that the user is at this computer's page, reported every 30 s at most (presence `input`). */
const TOUCH_REPORT_MS = 30_000;
const RECAP_WAIT_MS = 1500;

const isTyping = (target: EventTarget | null) =>
  target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

const ONBOARDED_BEFORE = readPreference('onboarded-2', false);

export function App() {
  // Alt held shows the grab cursors over the room and the windows (drag.ts)
  useAltKey();
  const view = useSessions((s) => s.view);
  usePhoneBack(usePhone());
  useEffect(() => { document.documentElement.dataset.mode = 'focus'; }, []);
  const noMods = useSessions((s) => isLimited(s.scope) && !s.mods?.length);
  useEffect(() => {
    if (noMods && view === 'dashboards') useSessions.getState().setView('focus');
  }, [view, noMods]);
  const attention = useSessions(selectAttentionCount);
  const selectedId = useSessions((s) => s.selectedId);
  const aquarium = useSessions((s) => s.preferences.aquarium);
  const openIds = useSessions((s) => s.openIds);
  const docked = useSessions((s) => s.columns.length > 0);
  const live = useSessions((s) => s.connection === 'live');
  const known = useSessions((s) => s.claude !== null);
  const onboarded = useSessions((s) => s.onboarded);
  const onDevice = useSessions((s) => s.device !== null);
  const automataPage = useSessions((s) => s.automataOpen && s.view === 'focus');
  const teamsPage = useSessions((s) => s.teamsOpen && s.view === 'focus');
  const recapPage = useSessions((s) => s.recapOpen && s.view === 'focus');
  const page = automataPage || teamsPage || recapPage;
  const covered = useSessions(selectSessionsCovered);
  const computerBar = useSessions((s) => barSession(s.computers));
  usePageStyle();
  useCacheAlerts();

  useEffect(() => { document.title = tabTitle(attention); }, [attention]);

  // what happened in the open session while the tab was hidden is seen once the tab is back
  useEffect(() => {
    const onVisible = () => {
      const state = useSessions.getState();
      if (document.visibilityState === 'visible' && state.selectedId && !state.recapOpen) state.markSeen(state.selectedId);
    };
    const stop = onTouch((gap) => { if (gap >= AWAY_MS) setTimeout(onVisible, gap < ABSENCE_MS ? 0 : RECAP_WAIT_MS); });
    document.addEventListener('visibilitychange', onVisible);
    return () => { stop(); document.removeEventListener('visibilitychange', onVisible); };
  }, []);

  useEffect(() => {
    if (!recapPage) return;
    return () => { const { selectedId, markSeen } = useSessions.getState(); if (selectedId) markSeen(selectedId); };
  }, [recapPage]);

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
    const changed = () => { if (inFront()) touch(); report(!onDevice && inFront()); };
    const touched = () => { if (!onDevice && inFront() && Date.now() - touchedAt >= TOUCH_REPORT_MS) report(true); };
    changed();
    document.addEventListener('visibilitychange', changed);
    window.addEventListener('focus', changed);
    window.addEventListener('blur', changed);
    const stop = onTouch(touched);
    return () => {
      document.removeEventListener('visibilitychange', changed);
      window.removeEventListener('focus', changed);
      window.removeEventListener('blur', changed);
      stop();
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
    seen: (sessionId) => { touch(); useSessions.getState().markSeen(sessionId); },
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
        if ((plain || what === 'newSession' || what === 'quickSession') && (isTyping(target) || dialogOpen())) return false;
        switch (what) {
          case 'terminal': e.preventDefault(); openTerminal(state.selectedId); return true;
          case 'search': e.preventDefault(); state.openPalette(!state.paletteOpen); return true;
          case 'settings': e.preventDefault(); state.openSettings(!state.settingsOpen); return true;
          case 'usage': e.preventDefault(); state.openUsage(!state.usageOpen); return true;
          // with a session open, its thread (the browser's own search does not see folded actions)
          case 'threadSearch':
            if (!state.selectedId || dialogOpen()) return false;
            e.preventDefault();
            state.openSearch(true);
            document.getElementById('feed-search')?.focus();
            return true;
          // quickSession: a session at once, in the project picked in the header (else the default folder) with the
          // default model and mode, opened to write to it; newSession: the launcher's field
          case 'tagSession':
            if (!state.selectedId) return false;
            e.preventDefault();
            window.dispatchEvent(new CustomEvent(TAG_PICKER_EVENT, { detail: state.selectedId }));
            return true;
          case 'windowLeft': case 'windowRight': {
            if (!state.selectedId || state.zoomedId || selectSessionsCovered(state) || dialogOpen()) return false;
            e.preventDefault();
            const to = shiftSlot(state.columns, state.selectedId, what === 'windowLeft' ? -1 : 1);
            if (to) state.dockWindow(state.selectedId, to);
            return true;
          }
          case 'windowZoom':
            if (!state.selectedId || selectSessionsCovered(state) || dialogOpen()) return false;
            e.preventDefault();
            state.zoom(state.zoomedId ? null : state.selectedId);
            return true;
          case 'newSession': case 'quickSession': {
            e.preventDefault();
            const { preferences } = state;
            if (state.view === 'dashboards') state.setView('focus');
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
      if (e.key === 'Escape' && !e.isComposing && !document.querySelector('dialog[open]') && escapeReachesSessions(state)) {
        // the launcher open beside the sessions (focus mode) closes first
        if (state.launcherOpen) { e.preventDefault(); state.closeLauncher(); return; }
        const session = state.selectedId ? state.sessions[state.selectedId] : undefined;
        // the side question (/btw), then a side view (changes, browser...), close before the session is interrupted
        if (session && state.asides[session.id]) { e.preventDefault(); state.send({ t: 'asideClose', sessionId: session.id }); return; }
        // in the files, Escape belongs to the editor (its search) and the tree's fields
        if (session && state.panelView !== 'thread' && !(e.target instanceof Element && e.target.closest('.cp-files'))) { e.preventDefault(); state.showPanel('thread'); return; }
        const drawings = runningDrawings(session);
        if (session && drawings.length) {
          e.preventDefault();
          for (const workerId of drawings) state.send({ t: 'stopWorker', sessionId: session.id, workerId });
          return;
        }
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
      if (e.key === 'Escape' && !e.isComposing && state.modPage && !state.settingsOpen && !isTyping(target) && !dialogOpen()) { e.preventDefault(); state.openModPage(null); return; }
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
    if (session || mod) s.setView('focus');
  }), []);

  useEffect(() => {
    const onResize = () => useSessions.getState().fitOpen();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => { if (known && onboarded) writePreference('onboarded-2', true); }, [known, onboarded]);

  if (!known && !ONBOARDED_BEFORE) return <div className="cp-app" />;
  // the first start: nothing else until the user said who they are and where sessions may work
  if (known && !onboarded) return <div className="cp-app"><Notices /><Onboarding /></div>;

  return (
    <div className="cp-app" data-view={view} data-mode="focus" data-aquarium={aquarium || undefined} data-computer={computerBar ? true : undefined}>
      <Header />
      <Notices />
      {computerBar && <ComputerBar sessionId={computerBar} />}
      {/* the dashboards show no session: one still selected must not take their place on a narrow screen */}
      <main className="cp-main" data-detail={view !== 'dashboards' && !page && selectedId !== null} data-view={view} data-page={page ? 'automata' : undefined}>
        <div className="cp-main__content">
          {recapPage ? <RecapPage /> : teamsPage ? <TeamsPage /> : automataPage ? <AutomataPage /> : view === 'dashboards' ? <Dashboards /> : null}
          <Activity mode={covered ? 'hidden' : 'visible'}><SessionList /></Activity>
        </div>
        {/* docked mods keep their place in the grid, the launcher beside them; the dashboards are the mods alone */}
        {openIds.length || docked ? <Activity mode={covered ? 'hidden' : 'visible'}><Stack /></Activity> : covered ? null : <Launcher />}
      </main>
      {aquarium && <Aquarium />}
      {view !== 'dashboards' && <ModWindows />}
      <BrowserPip />
      <SearchPalette />
      <CopyOnSelect />
      <SettingsDialog />
      <BoardDialog />
      <BranchesDialog />
      <ModsDialog />
      <TrustDialog />
      {known && <WhatsNew />}
      {known && <NoticeCards />}
      <AttentionAnnouncer />
    </div>
  );
}
