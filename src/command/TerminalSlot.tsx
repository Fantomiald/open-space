import { lazy, Suspense } from 'react';
import { machineOf } from '../state/machines.ts';
import { useTerminals } from '../state/terminals.ts';

const TerminalDrawer = lazy(() => import('./TerminalPanel.tsx').then((module) => ({ default: module.TerminalDrawer })));

/** The session's integrated terminal, while its panel is open (src/state/terminals.ts) and its computer has one. */
export function TerminalSlot({ sessionId }: { sessionId: string }) {
  // a machine has its own terminal, whatever this computer's server can do
  const shown = useTerminals((s) => s.shown[sessionId] === true && (s.available || machineOf(sessionId) !== null));
  return shown ? <Suspense fallback={null}><TerminalDrawer sessionId={sessionId} /></Suspense> : null;
}
