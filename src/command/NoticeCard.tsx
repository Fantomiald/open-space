import { useId, type ReactNode } from 'react';
import { CloseIcon } from './Icons.tsx';

export function NoticeCard({ icon, title, text, close, onClose, children }: {
  icon: ReactNode; title: string; text: string; close: string; onClose: () => void; children: ReactNode;
}) {
  const heading = useId();
  return (
    <aside className="cp-notice-card" aria-labelledby={heading}>
      <header className="cp-notice-card__head">
        <span className="cp-notice-card__icon">{icon}</span>
        <strong id={heading}>{title}</strong>
        <button type="button" className="cp-icon-button" aria-label={close} title={close} onClick={onClose}><CloseIcon /></button>
      </header>
      <p className="cp-notice-card__text">{text}</p>
      <div className="cp-notice-card__actions">{children}</div>
    </aside>
  );
}
