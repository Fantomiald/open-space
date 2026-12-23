import { lazy, Suspense } from 'react';
import { useTerminals } from '../state/terminals.ts';

const TerminalDrawer = lazy(() => import('./TerminalPanel.tsx').then((module) => ({ default: module.TerminalDrawer })));

/** The session's integrated terminal, while its panel is open (src/state/terminals.ts) and the server has one. */
export function TerminalSlot({ sessionId }: { sessionId: string }) {
  const shown = useTerminals((s) => s.shown[sessionId] === true && s.available);
  return shown ? <Suspense fallback={null}><TerminalDrawer sessionId={sessionId} /></Suspense> : null;
}
