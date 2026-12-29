import { t } from '../i18n/index.ts';
import { quotesOf, useQuotes } from '../state/quotes.ts';
import { CloseIcon, MessageIcon, PointIcon, QuoteIcon } from './Icons.tsx';

export function Quotes({ field }: { field: string }) {
  const quotes = useQuotes(quotesOf(field));
  const unquote = useQuotes((s) => s.unquote);
  const words = t.session.message;
  if (!quotes.length) return null;
  return (
    <ul className="cp-quotes" aria-label={words.quoted}>
      {quotes.map(({ id, text, from, element }) => (
        <li key={id} className="cp-quotes__item">
          {element ? <PointIcon /> : from ? <MessageIcon /> : <QuoteIcon />}
          <span className="cp-quotes__body">
            <span className="cp-quotes__from">{element ? words.element : from ? words.messageOf(from) : words.quoted}</span>
            <span className="cp-quotes__text">{element ?? text}</span>
          </span>
          <button type="button" className="cp-icon-button" aria-label={words.unquote} title={words.unquote} onClick={() => unquote(field, id)}><CloseIcon /></button>
        </li>
      ))}
    </ul>
  );
}
