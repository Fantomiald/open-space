import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import type { Unsent } from '../net/held.ts';
import { brief } from '../state/elements.ts';
import { useUnsent, withdrawUnsent } from '../state/unsent.ts';
import { CloseIcon, PencilIcon } from './Icons.tsx';

export function UnsentStrip({ sessionId, onEdit }: { sessionId: string; onEdit: (text: string) => void }) {
  const unsent = useUnsent((s) => s.messages);
  const messages = unsent.filter((message) => message.sessionId === sessionId);
  const words = t.composer.composer;
  return (
    <>
      <Group title={words.unconfirmed} messages={messages.filter(({ state }) => state === 'unconfirmed')} />
      <Group title={words.unsent} messages={messages.filter(({ state }) => state === 'waiting')} onEdit={onEdit} />
    </>
  );
}

function Group({ title, messages, onEdit }: { title: string; messages: readonly Unsent[]; onEdit?: (text: string) => void }) {
  if (!messages.length) return null;
  const words = t.composer.composer;
  return (
    <section className="cp-queue" aria-label={title}>
      <div className="cp-queue__head"><span role="status">{title}</span></div>
      <ol className="cp-queue__list">
        {messages.map(({ mid, text }) => (
          <li key={mid} className="cp-queue__item">
            <span className="cp-queue__text">{brief(text)}</span>
            {onEdit && (
              <>
                <Tooltip text={words.edit}>
                  <button type="button" className="cp-icon-button" aria-label={words.editLabel} onClick={() => { if (withdrawUnsent(mid)) onEdit(text); }}><PencilIcon /></button>
                </Tooltip>
                <Tooltip text={words.remove}>
                  <button type="button" className="cp-icon-button" aria-label={words.removeLabel} onClick={() => withdrawUnsent(mid)}><CloseIcon /></button>
                </Tooltip>
              </>
            )}
          </li>
        ))}
      </ol>
    </section>
  );
}
