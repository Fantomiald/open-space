import { useEffect } from 'react';
import { announceOut, tellSeen } from '../net/out.ts';
import type { OutTarget } from '../state/out.ts';
import { useSessions } from '../state/sessions.ts';
import { actionOf, comboOf, resolveShortcuts } from '../../shared/shortcuts.ts';
import { toggleDictation } from './useDictation.ts';
import { keyForShell } from '../state/terminals.ts';
import { OutBrowser } from './BrowserPip.tsx';
import { CopyOnSelect } from './CopyOnSelect.tsx';
import { Detail } from './Detail.tsx';
import { ModWindow } from './ModWindows.tsx';
import { Notices } from './Notices.tsx';
import { SureDialog } from './Sure.tsx';
import { stopOnEscape } from './stopOnEscape.ts';
import { usePageStyle } from './usePageStyle.ts';
import { usePresence } from './usePresence.ts';

const NO_SPOT = { left: 0, top: 0 };

/**
 * The page of a window taken out of Snowkite (src/state/out.ts): that session, mod or browser alone, filling the
 * window. It closes once what it shows is gone (a session switched off, a mod deleted).
 */
export function OutApp({ target }: { target: OutTarget }) {
  usePageStyle();
  usePresence();
  const live = useSessions((s) => s.connection === 'live');
  const connected = useSessions((s) => s.connection !== 'connecting');
  // the server has listed the sessions and the mods: one missing is gone
  const known = useSessions((s) => s.claude !== null);
  const session = useSessions((s) => (target.kind === 'mod' ? undefined : s.sessions[target.sessionId]));
  const mod = useSessions((s) => (target.kind === 'mod' ? s.mods?.find((each) => each.id === target.modId) : undefined));
  const modsKnown = useSessions((s) => s.mods !== null);
  const gone = live && known && (target.kind === 'mod' ? modsKnown && !mod : !session);

  useEffect(() => announceOut(target), [target]);
  useEffect(() => { if (gone) window.close(); }, [gone]);
  // the session this window shows is the one the keyboard and its views go to
  useEffect(() => {
    if (!live || target.kind !== 'session') return;
    useSessions.setState((s) => ({ aloneId: s.aloneId ?? target.sessionId }));
    useSessions.getState().focus(useSessions.getState().aloneId ?? target.sessionId);
  }, [target, live]);
  // what is seen here is seen in Snowkite's page too
  useEffect(() => {
    if (target.kind !== 'session') return;
    return useSessions.subscribe((s, before) => {
      const id = s.aloneId ?? target.sessionId;
      if (s.seen[id] !== before.seen[id]) tellSeen(id);
    });
  }, [target]);
  const aloneId = useSessions((s) => (s.aloneId && s.aloneId in s.sessions ? s.aloneId : null));
  const name = session?.name ?? mod?.name;
  useEffect(() => { document.title = name ? `${name} · Snowkite` : 'Snowkite'; }, [name]);

  // Escape, as in Snowkite: back to the conversation from another view, then interrupts the session at work
  useEffect(() => {
    if (target.kind !== 'session') return;
    const onKey = (e: KeyboardEvent) => {
      const combo = keyForShell(e) || document.querySelector('dialog[open]') ? null : comboOf(e);
      const { preferences, aloneId: alone } = useSessions.getState();
      if (combo && actionOf(combo, resolveShortcuts(preferences.shortcuts)) === 'dictate' && toggleDictation(alone ?? target.sessionId)) { e.preventDefault(); return; }
      if (e.key !== 'Escape' || e.isComposing || e.defaultPrevented || keyForShell(e) || document.querySelector('dialog[open]')) return;
      const state = useSessions.getState();
      const current = state.sessions[state.aloneId ?? target.sessionId];
      if (current) stopOnEscape(e, current);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [target]);

  return (
    <div className="cp-app cp-out" data-mode="focus" data-view="focus" data-kind={target.kind}>
      {connected && <Notices />}
      <SureDialog />
      {target.kind === 'session' && session && <main className="cp-main"><Detail key={aloneId ?? session.id} sessionId={aloneId ?? session.id} detached /></main>}
      {target.kind === 'mod' && mod && <ModWindow mod={mod} depth={0} spot={NO_SPOT} detached />}
      {target.kind === 'browser' && session && <OutBrowser session={session} lane={target.lane} />}
      <CopyOnSelect />
    </div>
  );
}
