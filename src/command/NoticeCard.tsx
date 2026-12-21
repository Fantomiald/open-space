import { useId, type ReactNode } from 'react';
import { CloseIcon } from './Icons.tsx';

/**
 * A card at the bottom right that asks for a decision. `close` and `onClose`: its cross; a question that must be answered
 * has none, its buttons are the answers. `note`: a line under the actions, what a button cannot do yet and why.
 */
export function NoticeCard({ icon, title, text, close, onClose, note, children }: {
  icon: ReactNode; title: string; text: string; close?: string; onClose?: () => void; note?: ReactNode; children: ReactNode;
}) {
  const heading = useId();
  return (
    <aside className="cp-notice-card" aria-labelledby={heading}>
      <header className="cp-notice-card__head">
        <span className="cp-notice-card__icon">{icon}</span>
        <strong id={heading}>{title}</strong>
        {close && onClose && <button type="button" className="cp-icon-button" aria-label={close} title={close} onClick={onClose}><CloseIcon /></button>}
      </header>
      <p className="cp-notice-card__text">{text}</p>
      <div className="cp-notice-card__actions">{children}</div>
      {note}
    </aside>
  );
}
