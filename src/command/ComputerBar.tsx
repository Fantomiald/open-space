import { t } from '../i18n/index.ts';
import { goToComputer } from '../state/computer.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { AppIcon } from './AppIcon.tsx';
import { ComputerPhase } from './ComputerPhase.tsx';
import { SquareStopIcon } from './Icons.tsx';

/**
 * At the top of the window while a session has the mouse, is paused or asks, unless the page shows its Mac apps already
 * (App.tsx): Stop is always a click away, and only once.
 */
export function ComputerBar({ sessionId }: { sessionId: string }) {
  const state = useSessions((s) => s.computers[sessionId]);
  const session = useSessions((s) => s.sessions[sessionId]);
  const onDevice = useSessions((s) => s.device !== null);
  const send = useSessions((s) => s.send);
  if (!state || !session) return null;
  const words = t.computer;
  const name = displayName(session);
  const app = state.card?.app ?? state.app;
  return (
    <section className="cp-computer-bar" aria-label={words.tab}>
      <button type="button" className="cp-computer-bar__session" title={words.openTab(name)} onClick={() => goToComputer(sessionId, useSessions.getState)}>
        <AppIcon sessionId={sessionId} app={app} size="small" />
        <strong>{app?.name ?? words.tab}</strong>
        <ComputerPhase state={state} />
        <span className="cp-computer-bar__name">{name}</span>
      </button>
      {state.phase === 'paused' && !onDevice && (
        <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => send({ t: 'computer', sessionId, action: 'resume' })}>{words.resume}</button>
      )}
      <button type="button" className="cp-button cp-computer__stop" data-size="small" data-variant="danger" onClick={() => send({ t: 'computerStop', sessionId })}><SquareStopIcon />{words.stop}</button>
    </section>
  );
}
