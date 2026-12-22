import { t } from '../i18n/index.ts';
import { phaseWord } from '../state/computer.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { MacAppsIcon, SquareStopIcon } from './Icons.tsx';

/** At the top of the window, whatever session is open, while one has the mouse, is paused or asks: Stop is always a click away. */
export function ComputerBar({ sessionId }: { sessionId: string }) {
  const state = useSessions((s) => s.computers[sessionId]);
  const session = useSessions((s) => s.sessions[sessionId]);
  const onDevice = useSessions((s) => s.device !== null);
  const send = useSessions((s) => s.send);
  if (!state || !session) return null;
  const words = t.computer;
  const name = displayName(session);
  const app = state.card?.app.name ?? state.app?.name ?? words.noApp;
  const open = () => {
    const sessions = useSessions.getState();
    sessions.setView('focus');
    sessions.show(sessionId);
    // a session in a window of its own is shown there, not here
    if (useSessions.getState().selectedId === sessionId) sessions.showPanel('computer');
  };
  return (
    <section className="cp-computer-bar" aria-label={words.tab}>
      <button type="button" className="cp-computer-bar__session" title={words.openTab(name)} onClick={open}>
        <MacAppsIcon />
        <strong>{name}</strong>
        <span>{app}</span>
        <span className="cp-computer-bar__state" role="status">{words.phases[phaseWord(state)]}</span>
      </button>
      {state.phase === 'paused' && !onDevice && (
        <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => send({ t: 'computer', sessionId, action: 'resume' })}>{words.resume}</button>
      )}
      <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => send({ t: 'computerStop', sessionId })}><SquareStopIcon />{words.stop}</button>
    </section>
  );
}
