import type { ComputerAnswer, ComputerAsked, ComputerCard as Card } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { keysOf, linesOf } from '../state/computer.ts';
import { useSessions } from '../state/sessions.ts';
import { AppIcon } from './AppIcon.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';

function titleOf({ app: { name }, once, asked }: Card): string {
  const words = t.computer.card.ask;
  if (!once) return words.use(name);
  if (asked.kind === 'type') return words.type(name, linesOf(asked.text).length);
  if (asked.kind === 'click') return asked.double ? words.doubleClick(name) : words.click[asked.button](name);
  return words[asked.kind](name);
}

/** The whole text or the key it would send: what the yes is about. */
function Sent({ asked }: { asked: ComputerAsked }) {
  if (asked.kind === 'press') return <p className="cp-ask__keys">{keysOf(asked.keys).map((key) => <kbd key={key}>{key}</kbd>)}</p>;
  if (asked.kind !== 'type') return null;
  return (
    <ol className="cp-ask__lines" tabIndex={0}>
      {linesOf(asked.text).map(({ text, entered }, index) => (
        // the lines of one text never move
        // biome-ignore lint/suspicious/noArrayIndexKey: see above
        <li key={index}><code>{text}</code>{entered && <span title={t.computer.card.entered}>↵</span>}</li>
      ))}
    </ol>
  );
}

/**
 * The agent asks for an app of the Mac: `docked` at the foot of its view, else in the thread as a permission prompt. No key
 * answers it: nothing here takes the focus. A linked phone reads it, the answer is the computer's. Mount with `key={card.id}`.
 */
export function ComputerCard({ session, card, docked }: { session: SessionInfo; card: Card; docked?: true }) {
  const send = useSessions((s) => s.send);
  const onDevice = useSessions((s) => s.device !== null);
  const buttons = useAnswerButtons();
  const words = t.computer.card;
  const answer = (given: ComputerAnswer) => buttons.sent(send({ t: 'computerAnswer', sessionId: session.id, cardId: card.id, answer: given }));
  const title = titleOf(card);
  return (
    <div className={docked ? 'cp-ask' : 'cp-permission cp-ask'} data-docked={docked} role="group" aria-label={title}>
      <div className="cp-ask__head">
        <AppIcon sessionId={session.id} app={card.app} size="medium" />
        <div>
          <strong className="cp-ask__title">{title}</strong>
          <p className="cp-ask__why">{words.reasons[card.reason]}</p>
        </div>
      </div>
      {card.once && <Sent asked={card.asked} />}
      {onDevice
        ? <p className="cp-ask__why">{words.atComputer}</p>
        : (
          <div className="cp-permission__actions">
            <button type="button" className="cp-button" data-variant="primary" disabled={buttons.disabled} onClick={() => answer('allow')}>{card.once ? words.allowOnce : words.allow}</button>
            {card.session && <button type="button" className="cp-button" title={words.allowSessionHint(card.app.name)} disabled={buttons.disabled} onClick={() => answer('session')}>{words.allowSession}</button>}
            {card.always && <button type="button" className="cp-button" title={words.alwaysHint} disabled={buttons.disabled} onClick={() => answer('always')}>{words.always}</button>}
            <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => answer('refuse')}>{words.refuse}</button>
          </div>
        )}
    </div>
  );
}
