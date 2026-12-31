import type { ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { t } from '../i18n/index.ts';
import { askSure, type Sure, useSure } from '../state/sure.ts';
import { RemoveIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';

/** The one window that asks before something goes for good, over whatever is open, a dialog included. */
export function SureDialog() {
  const asked = useSure((s) => s.asked);
  if (!asked) return null;
  const close = () => useSure.setState({ asked: null });
  return createPortal(
    <Modal key={asked.title} title={asked.title} look="question" onClose={close}>
      {asked.said && <p className="cp-muted">{asked.said}</p>}
      <div className="cp-form__actions">
        <button type="button" className="cp-button" onClick={close}>{t.common.sure.cancel}</button>
        <button type="button" className="cp-button" data-variant={asked.harmless ? 'primary' : 'destroy'} data-autofocus onClick={() => { close(); asked.act(); }}>{asked.yes}</button>
      </div>
    </Modal>,
    document.body,
  );
}

interface Props { label: string; ask: Sure; icon?: ReactNode; /** its icon alone */ bare?: boolean; tone?: 'danger' | 'quiet' | 'plain'; small?: boolean; className?: string; disabled?: boolean; /** nothing would be lost: it acts at once */ now?: boolean }

/** A button that asks before it acts: a bin unless it says otherwise. */
export function SureButton({ label, ask, icon = <RemoveIcon />, bare, tone = 'danger', small, className = '', disabled, now }: Props) {
  return (
    <button
      type="button" className={`${bare ? 'cp-icon-button' : 'cp-button'} cp-sure ${className}`.trim()} data-size={small ? 'small' : undefined} data-variant={tone === 'plain' ? undefined : tone}
      disabled={disabled} aria-label={bare ? label : undefined} title={bare ? label : undefined} onClick={() => (now ? ask.act() : askSure(ask))}
    >
      {icon}{!bare && label}
    </button>
  );
}
