import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { RemoveIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

const asWritten = (rule: string) => rule.replace(/\\([\\()])/g, '$1');

export function AllowedDialog({ session, onClose }: { session: SessionInfo; onClose: () => void }) {
  const send = useSessions((s) => s.send);
  const words = t.composer.permission;
  const rules = session.alwaysAllowed ?? [];
  return (
    <Modal title={words.allowed} onClose={onClose}>
      <div className="cp-secrets">
        {rules.length ? (
          <ul className="cp-secrets__held" aria-label={words.allowed}>
            {rules.map((rule) => (
              <li key={rule}>
                <code>{asWritten(rule)}</code>
                <button type="button" className="cp-icon-button" data-size="small" aria-label={words.askAgain(asWritten(rule))} title={words.askAgain(asWritten(rule))} onClick={() => send({ t: 'forgetAllowed', sessionId: session.id, rule })}><RemoveIcon /></button>
              </li>
            ))}
          </ul>
        ) : <p className="cp-secrets__note">{words.allowedNone}</p>}
        <p className="cp-secrets__note">{words.allowedNote}</p>
      </div>
    </Modal>
  );
}
