import { Activity, useEffect } from 'react';
import { BoardDialog } from './command/BoardDialog.tsx';
import { BranchesDialog } from './command/BranchesDialog.tsx';
import { AutomataPage } from './command/AutomataBoard.tsx';
import { TeamsPage } from './command/TeamsDialog.tsx';
import { RecapPage } from './command/RecapPage.tsx';
import { onTouch, touch } from './lib/touch.ts';
import { ABSENCE_MS, AWAY_MS } from '../shared/absence.ts';
import { ModConnectDialog } from './command/ModConnect.tsx';
import { AddonsPage } from './command/AddonsPage.tsx';
import { ModWindows } from './command/ModWindows.tsx';
import { Dashboards } from './command/Dashboards.tsx';
import { BrowserPip } from './command/BrowserPip.tsx';
import { ComputerBar } from './command/ComputerBar.tsx';
import { barSession, seesComputer } from './state/computer.ts';
import { ProjectSearch } from './command/ProjectSearch.tsx';
import { SearchPalette } from './command/SearchPalette.tsx';
import { CopyOnSelect } from './command/CopyOnSelect.tsx';
import { Onboarding } from './command/Onboarding.tsx';
import { SettingsDialog } from './command/SettingsDialog.tsx';
import { Header } from './command/Header.tsx';
import { PageTour } from './command/PageTour.tsx';
import { Launcher } from './command/Launcher.tsx';
import { AttentionAnnouncer, NoticeBand, Notices } from './command/Notices.tsx';
import { SureDialog } from './command/Sure.tsx';
import { hasUnsavedFiles, useFiles } from './state/files.ts';
import { activeProject, projectsOf } from './state/projects.ts';
import { SessionList } from './command/SessionList.tsx';
import { Banner } from './command/Banner.tsx';
import { bannerModOf } from '../shared/mods.ts';
import { usePageStyle } from './command/usePageStyle.ts';
import { usePresence } from './command/usePresence.ts';
import { useCacheAlerts } from './command/useCacheAlerts.ts';
import { followOutWindows } from './net/out.ts';
import { parseBackHash, parseOut } from './state/out.ts';
import { Stack } from './command/Stack.tsx';
import { ClosedTabs, useTabbed } from './command/OpenTabs.tsx';
import { TabStrip, useTabsOnTop } from './command/TabStrip.tsx';
import { shiftSlot } from './state/docking.ts';
import { can, canSet } from './state/scope.ts';
import { TrustDialog } from './command/TrustDialog.tsx';
import { WhatsNew } from './command/WhatsNewDialog.tsx';
import { NoticeCards } from './command/NoticeCards.tsx';
import { useAltKey } from './lib/drag.ts';
import { defaultFolder } from './lib/format.ts';
import { readPreference, writePreference } from './lib/preferences.ts';
import { isTyping } from './lib/typing.ts';
import { toggleDictation } from './command/useDictation.ts';
import { stopOnEscape } from './command/stopOnEscape.ts';
import { focusSession } from './command/focusSession.ts';
import { dashboardsClosed } from './state/dashboards-shown.ts';
import { escapeReachesSessions, selectAttentionCount, selectSessionsCovered, tabbed, useSessions } from './state/sessions.ts';
import { keyForShell, openTerminal } from './state/terminals.ts';
import { tabTitle } from './state/queue.ts';
import { t } from './i18n/index.ts';
import { usePhone } from './lib/phone.ts';
import { usePhoneBack } from './command/usePhoneBack.ts';
import { actionOf, comboOf, resolveShortcuts, type ShortcutAction } from '../shared/shortcuts.ts';
import { TAG_PICKER_EVENT } from './command/TagEditor.tsx';
import { goToAsk, RENAME_EVENT, REST_EVENT, sessionBeside } from './command/shortcut-moves.ts';
import { isPinned, NO_SECTIONS, pinSession } from '../shared/list-sections.ts';

/** What tells that the user is at this computer's page, reported every 30 s at most (presence `input`). */
const RECAP_WAIT_MS = 1500;
const QUIET_CHECK_MS = 60 * 60 * 1000;

const ONBOARDED_BEFORE = readPreference('onboarded-2', false);

export function App() {
  // Alt held shows the grab cursors over the room and the windows (drag.ts)
  useAltKey();
  const view = useSessions((s) => s.view);
  usePhoneBack(usePhone());
  useEffect(() => { document.documentElement.dataset.mode = 'focus'; }, []);
  const noDashboards = useSessions(dashboardsClosed);
  useEffect(() => {
    if (noDashboards && view === 'dashboards') useSessions.getState().setView('focus');
  }, [view, noDashboards]);
  const attention = useSessions(selectAttentionCount);
  const selectedId = useSessions((s) => s.selectedId);
  const banner = useSessions((s) => (s.preferences.aquarium ? s.preferences.banner : null));
  const bannerMod = useSessions((s) => bannerModOf(s.mods, s.preferences.bannerMod));
  const bannerPlace = useSessions((s) => s.preferences.bannerPlace);
  const openIds = useSessions((s) => s.openIds);
  const docked = useSessions((s) => s.columns.length > 0);
  const known = useSessions((s) => s.claude !== null);
  const onboarded = useSessions((s) => s.onboarded);
  const automataPage = useSessions((s) => s.automataOpen && s.view === 'focus');
  const teamsPage = useSessions((s) => s.teamsOpen && s.view === 'focus');
  const recapPage = useSessions((s) => s.recapOpen && s.view === 'focus');
  const addonsPage = useSessions((s) => (s.view === 'focus' ? s.addons : null));
  const page = automataPage || teamsPage || addonsPage !== null || recapPage;
  const covered = useSessions(selectSessionsCovered);
  const computerBar = useSessions((s) => {
    const sessionId = barSession(s.computers);
    return sessionId && !seesComputer(s, sessionId) ? sessionId : null;
  });
  usePageStyle();
  usePresence();
  useCacheAlerts();

  const inTabs = useTabbed(), onTop = useTabsOnTop();
  const layout = useSessions((s) => s.preferences.sessionLayout);
  useEffect(() => { if (known) useSessions.getState().applyLayout(); }, [known, layout]);
  const quietTabs = useSessions((s) => s.preferences.quietTabs);
  useEffect(() => {
    if (!known || !quietTabs) return;
    const check = () => useSessions.getState().closeQuietTabs();
    check();
    const timer = window.setInterval(check, QUIET_CHECK_MS);
    return () => window.clearInterval(timer);
  }, [known, quietTabs]);

  const wentOnTo = useSessions((s) => s.wentOnTo);
  useEffect(() => { if (wentOnTo) focusSession(wentOnTo.sessionId); }, [wentOnTo]);

  useEffect(() => { document.title = tabTitle(attention); }, [attention]);

  useEffect(() => {
    const ask = (event: BeforeUnloadEvent) => { if (hasUnsavedFiles(useFiles.getState().explorers)) event.preventDefault(); };
    window.addEventListener('beforeunload', ask);
    return () => window.removeEventListener('beforeunload', ask);
  }, []);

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
          case 'openFile': case 'searchFiles': {
            const mode = what === 'openFile' ? 'files' : 'text';
            if (!state.selectedId || (dialogOpen() && !state.projectSearch) || !can(state.scope, 'searchText')) return false;
            e.preventDefault();
            state.openProjectSearch(state.projectSearch === mode ? null : mode);
            return true;
          }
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
          case 'nextWaiting':
            if (dialogOpen()) return false;
            e.preventDefault();
            if (!state.showNextWaiting()) state.toast('info', t.focus.openTabs.noneWaiting);
            else focusSession(useSessions.getState().selectedId);
            return true;
          case 'lastTab':
            if (dialogOpen() || !state.showLastTab()) return false;
            e.preventDefault();
            focusSession(useSessions.getState().selectedId);
            return true;
          case 'dictate':
            if (dialogOpen() || !toggleDictation(state.launcherOpen ? null : state.selectedId)) return false;
            e.preventDefault();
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
          case 'nextSession': case 'previousSession': {
            if (dialogOpen()) return false;
            const id = sessionBeside(what === 'nextSession' ? 1 : -1);
            if (!id) return false;
            e.preventDefault();
            state.select(id);
            focusSession(id);
            return true;
          }
          case 'previousAsk': case 'nextAsk':
            if (!state.selectedId || dialogOpen() || (target instanceof HTMLTextAreaElement && target.value !== '')) return false;
            e.preventDefault();
            goToAsk(what === 'nextAsk');
            return true;
          case 'focusMessage':
            if (!state.selectedId || dialogOpen()) return false;
            e.preventDefault();
            document.getElementById(`composer-field-${state.selectedId}`)?.focus();
            return true;
          case 'renameSession':
            if (!state.selectedId || !can(state.scope, 'rename')) return false;
            e.preventDefault();
            window.dispatchEvent(new CustomEvent(RENAME_EVENT, { detail: state.selectedId }));
            return true;
          case 'pinSession': {
            const session = state.selectedId ? state.sessions[state.selectedId] : undefined;
            if (!session || session.trigger || dialogOpen() || !canSet(state.scope, 'listSections')) return false;
            e.preventDefault();
            const sections = state.preferences.listSections ?? NO_SECTIONS;
            state.setPreferences({ listSections: pinSession(sections, session, !isPinned(sections, session)) });
            return true;
          }
          case 'restSession':
            if (!state.selectedId || dialogOpen() || !can(state.scope, 'rest')) return false;
            e.preventDefault();
            window.dispatchEvent(new CustomEvent(REST_EVENT, { detail: state.selectedId }));
            return true;
          case 'closeSession':
            if (!state.selectedId || dialogOpen()) return false;
            e.preventDefault();
            state.closeOpen(state.selectedId);
            return true;
          case 'changes': case 'files': case 'browser':
            if (!state.selectedId || dialogOpen()) return false;
            e.preventDefault();
            state.showPanel(state.panelView === what ? 'thread' : what);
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
        if (session && stopOnEscape(e, session)) return;
        if (state.zoomedId) { e.preventDefault(); state.zoom(null); return; }
        if (session && !isTyping(target) && !tabbed(state)) { state.closeOpen(session.id); return; }
      }
      if (e.key === 'Escape' && !e.isComposing && state.modPage && !state.settingsOpen && !isTyping(target) && !dialogOpen()) { e.preventDefault(); state.openModPage(null); return; }
      if (action && plain && run(action)) return;
      // Alt+1…9 (by the key's place, whatever the layout): a new request in the header's first, second… project.
      // Not while typing: on a Mac, Alt+digit types characters ({ on a French keyboard).
      const digit = /^Digit([1-9])$/.exec(e.code);
      if (digit && e.altKey && !e.metaKey && !e.ctrlKey && !e.shiftKey && !isTyping(target) && !dialogOpen()) {
        const project = projectsOf(Object.values(state.sessions), state.seen, state.teams.runs)[Number(digit[1]) - 1];
        if (project) { e.preventDefault(); state.openNewSession({ folder: project.path, ...(project.machine ? { machine: project.machine } : {}) }); }
        return;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // a session or a mod's window opened from the dashboards (the search, a notification) is shown in the office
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
    <div className="cp-app" data-view={view} data-mode="focus" data-aquarium={banner ? bannerPlace : undefined} data-tabs={inTabs ? (onTop ? 'top' : 'windows') : undefined} data-computer={computerBar ? true : undefined}>
      <Header />
      <TabStrip />
      <NoticeBand />
      <Notices />
      <SureDialog />
      {computerBar && <ComputerBar sessionId={computerBar} />}
      {/* the dashboards show no session: one still selected must not take their place on a narrow screen */}
      <main className="cp-main" data-detail={view !== 'dashboards' && !page && selectedId !== null} data-view={view} data-page={page ? 'automata' : undefined}>
        <div className="cp-main__content">
          {recapPage ? <RecapPage /> : teamsPage ? <TeamsPage /> : automataPage ? <AutomataPage /> : addonsPage ? <AddonsPage key={addonsPage} page={addonsPage} /> : view === 'dashboards' ? <Dashboards /> : null}
          <Activity mode={covered ? 'hidden' : 'visible'}><SessionList /></Activity>
        </div>
        {/* docked mods keep their place in the grid, the launcher beside them; the dashboards are the mods alone */}
        {openIds.length || docked ? <Activity mode={covered ? 'hidden' : 'visible'}><Stack /></Activity> : covered ? null : <><Launcher /><ClosedTabs /></>}
      </main>
      {banner && <Banner kind={banner} mod={bannerMod} />}
      {view !== 'dashboards' && <ModWindows />}
      <BrowserPip />
      <SearchPalette />
      <ProjectSearch />
      <CopyOnSelect />
      <SettingsDialog />
      <BoardDialog />
      <BranchesDialog />
      <ModConnectDialog />
      <TrustDialog />
      {known && <WhatsNew />}
      {known && <PageTour />}
      {known && <NoticeCards />}
      <AttentionAnnouncer />
    </div>
  );
}
