import { useState } from 'react';
import { t } from '../i18n/index.ts';
import { quotesOf, useQuotes } from '../state/quotes.ts';
import { ElementCard } from './ElementCard.tsx';
import { CloseIcon, MessageIcon, QuoteIcon } from './Icons.tsx';
import type { Attachments } from './useAttachments.ts';
import { Viewer, type Viewed } from './Viewer.tsx';

export function Quotes({ field, attachments }: { field: string; attachments: Attachments }) {
  const quotes = useQuotes(quotesOf(field));
  const unquote = useQuotes((s) => s.unquote);
  const [viewing, setViewing] = useState<Viewed | null>(null);
  const words = t.session.message;
  if (!quotes.length) return null;
  return (
    <>
      <ul className="cp-quotes" aria-label={words.quoted}>
        {quotes.map(({ id, text, from, element, picture }) => {
          const off = <button type="button" className="cp-icon-button" aria-label={words.unquote} title={words.unquote} onClick={() => unquote(field, id)}><CloseIcon /></button>;
          if (element) return <ElementCard key={id} label={element} src={attachments.items.find((item) => item.id === picture)?.preview} onView={setViewing}>{off}</ElementCard>;
          return (
            <li key={id} className="cp-quotes__item">
              {from ? <MessageIcon /> : <QuoteIcon />}
              <span className="cp-quotes__body">
                <span className="cp-quotes__from">{from ? words.messageOf(from) : words.quoted}</span>
                <span className="cp-quotes__text">{text}</span>
              </span>
              {off}
            </li>
          );
        })}
      </ul>
      {viewing && <Viewer viewed={viewing} onClose={() => setViewing(null)} />}
    </>
  );
}
