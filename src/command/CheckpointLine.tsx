import { useEffect, useState } from 'react';
import { t } from '../i18n/index.ts';
import { formatClock } from '../lib/format.ts';
import { checkpointOffer, type FeedItem } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { useCan } from './useCan.ts';

const WORKING = new Set(['starting', 'work', 'perm']);
/** how long the buttons stay greyed after a restore was asked, when no answer comes (a refusal comes as a toast) */
const PENDING_MS = 5000;

/**
 * The separator at the end of a turn of a session in a git repository: "Tour N · hh:mm · K fichiers", and "Revenir
 * ici" to bring its files back to that turn, asked for in the line itself since it replaces what changed after. A
 * return to a turn shows the same way, with a button to undo it.
 */
export function CheckpointLine({ item, sessionId }: { item: FeedItem & { kind: 'checkpoint' }; sessionId: string }) {
  const oldest = useSessions((s) => s.sessions[sessionId]?.checkpointFrom);
  const working = useSessions((s) => {
    const session = s.sessions[sessionId];
    return !!session && (WORKING.has(session.state) || !!session.queued?.length);
  });
  const may = useCan('restoreCheckpoint');
  const [confirming, setConfirming] = useState(false);
  const [pending, setPending] = useState(false);
  const lastSeq = useSessions((s) => s.sessions[sessionId]?.lastSeq);
  useEffect(() => { setPending(false); setConfirming(false); }, [lastSeq]);
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => setPending(false), PENDING_MS);
    return () => clearTimeout(timer);
  }, [pending]);
  const words = t.session.feed.checkpoint;
  const offer = checkpointOffer(item, oldest, working, may);
  const time = formatClock(item.at);
  const label = item.undo === undefined ? words.turn(item.turn, time, item.files) : words.undo(item.undo, time, item.files);
  const restore = () => { setPending(true); useSessions.getState().send({ t: 'restoreCheckpoint', sessionId, checkpoint: item.n }); };
  return (
    <li className="cp-feed__item" data-kind="checkpoint" data-undo={item.undo === undefined ? undefined : 'true'}>
      <p className="cp-checkpoint">
        <span className="cp-checkpoint__label">{label}</span>
        {offer && !confirming && (
          <button
            type="button"
            className="cp-button cp-checkpoint__button"
            data-size="small"
            disabled={offer === 'busy' || pending}
            title={offer === 'busy' ? words.working : offer === 'undo' ? words.cancelUndoTitle : words.restoreTitle}
            onClick={() => setConfirming(true)}
          >
            {offer === 'undo' ? words.cancelUndo : words.restore}
          </button>
        )}
      </p>
      {offer && confirming && (
        <div className="cp-checkpoint__confirm" role="alert">
          <p><b>{offer === 'undo' ? words.questionUndo : words.question(item.turn)}</b> {words.warning}</p>
          <div className="cp-checkpoint__actions">
            <button type="button" className="cp-button" data-size="small" onClick={() => setConfirming(false)}>{words.cancel}</button>
            <button type="button" className="cp-button" data-size="small" data-variant="danger" disabled={offer === 'busy' || pending} autoFocus onClick={restore}>{words.confirm}</button>
          </div>
        </div>
      )}
    </li>
  );
}
