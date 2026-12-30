import type { ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import type { Viewed } from './Viewer.tsx';
import { PointIcon } from './Icons.tsx';

/** An element of a web page shown to the agent: its picture, when there is one, and its name. */
export function ElementCard({ label, src, onView, children }: { label: string; src?: string; onView: (viewed: Viewed) => void; children?: ReactNode }) {
  const words = t.session.feed;
  return (
    <li className="cp-quotes__item" data-element="true">
      {src
        ? <button type="button" className="cp-quotes__picture" title={words.imageTitle} onClick={() => onView({ src, alt: words.imageAlt, kind: 'image' })}><img src={src} alt={words.imageAlt} /></button>
        : <span className="cp-quotes__picture"><PointIcon /></span>}
      <span className="cp-quotes__body">
        <span className="cp-quotes__from">{t.session.message.element}</span>
        <span className="cp-quotes__text">{label}</span>
      </span>
      {children}
    </li>
  );
}
