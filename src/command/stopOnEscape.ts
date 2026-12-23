import type { SessionInfo } from '../../shared/protocol.ts';
import { runningDrawings, runningShells } from '../state/feed.ts';
import { isRunning } from '../state/labels.ts';
import { can } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { runSessions } from '../state/teams.ts';

export function stopOnEscape(event: KeyboardEvent, session: SessionInfo): boolean {
  const state = useSessions.getState();
  const handled = (act: () => void) => { event.preventDefault(); act(); return true; };
  if (state.asides[session.id]) return handled(() => state.send({ t: 'asideClose', sessionId: session.id }));
  // in the files, Escape belongs to the editor (its search) and the tree's fields
  if (state.panelView !== 'thread' && !(event.target instanceof Element && event.target.closest('.cp-files'))) return handled(() => state.showPanel('thread'));
  const drawings = runningDrawings(session);
  if (drawings.length) return handled(() => { for (const workerId of drawings) state.send({ t: 'stopWorker', sessionId: session.id, workerId }); });
  const run = session.team && (state.teamView[session.team.runId] ?? 'salon') === 'salon' ? state.teams.runs.find((each) => each.id === session.team!.runId) : undefined;
  if (run && !run.ended && !run.halted && runSessions(run, state.sessions).some((each) => isRunning(each) && each.state !== 'starting')) return handled(() => state.haltTeamRun(run.id));
  const shells = runningShells(state.logs[session.id] ?? []);
  const working = isRunning(session) && session.state !== 'starting';
  if (!working && !shells.length) return false;
  return handled(() => {
    if (can(state.scope, 'stopShell')) for (const shellId of shells) state.send({ t: 'stopShell', sessionId: session.id, shellId });
    if (working) state.send({ t: 'interrupt', sessionId: session.id });
  });
}
