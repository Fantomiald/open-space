import type { ComputerAnswer, ComputerCard as Card } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { SessionPin } from './SessionFace.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';

/**
 * The agent asks for an app of the Mac, in the look of a permission prompt. No key answers it: nothing here takes the
 * focus. A linked phone reads it, the answer is the computer's. Mount with `key={card.id}`.
 */
export function ComputerCard({ session, card }: { session: SessionInfo; card: Card }) {
  const send = useSessions((s) => s.send);
  const onDevice = useSessions((s) => s.device !== null);
  const buttons = useAnswerButtons();
  const words = t.computer.card;
  const answer = (given: ComputerAnswer) => buttons.sent(send({ t: 'computerAnswer', sessionId: session.id, cardId: card.id, answer: given }));
  const title = words.title(displayName(session), card.app.name);
  return (
    <div className="cp-permission" role="group" aria-label={title}>
      <div className="cp-permission__what">
        <SessionPin session={session} />
        <strong>{title}</strong>
      </div>
      {card.reason !== 'new' && <p className="cp-permission__reason">{words.reasons[card.reason]}</p>}
      <p className="cp-permission__cause">{card.once ? words.meansOnce : words.means}</p>
      {onDevice
        ? <p className="cp-permission__reason">{words.atComputer}</p>
        : (
          <div className="cp-permission__actions">
            <button type="button" className="cp-button" data-variant="primary" disabled={buttons.disabled} onClick={() => answer('allow')}>{card.once ? words.allowOnce : words.allow}</button>
            <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => answer('refuse')}>{words.refuse}</button>
          </div>
        )}
    </div>
  );
}
