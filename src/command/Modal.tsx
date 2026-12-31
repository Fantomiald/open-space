import { useEffect, useRef, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { isPhone } from '../lib/phone.ts';
import { SMALL_SCREEN, useMedia } from '../lib/media.ts';
import { CloseIcon } from './Icons.tsx';

/**
 * A modal dialog on the native <dialog> element: focus trap, Escape and screen-reader semantics come with it; the
 * element marked data-autofocus (its action) has the focus. `look`
 * dresses it as a short question (small, without a cross), the search palette (high on the screen), a panel of its own (the settings, the whiteboard's notes) or a
 * sheet with its own head (the branches): its title is then only read out, the content shows its own.
 */
export function Modal({ title, onClose, children, wide, look }: { title: string; onClose: () => void; children: ReactNode; wide?: boolean; look?: 'palette' | 'panel' | 'sheet' | 'showcase' | 'question' }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const keepsFocus = useRef(look === 'palette');
  const full = useMedia(SMALL_SCREEN);
  useEffect(() => {
    const element = dialog.current;
    if (element && !element.open) element.showModal();
    // showModal focuses the first button, and React's autoFocus came before it, on a dialog still hidden: the
    // dialog's action, marked data-autofocus, gets the focus so Enter does it
    element?.querySelector<HTMLElement>('[data-autofocus]')?.focus({ preventScroll: true });
    const focused = document.activeElement;
    if (!keepsFocus.current && isPhone() && focused instanceof HTMLElement && element?.contains(focused)) focused.blur();
    return () => element?.close();
  }, []);
  return (
    <dialog
      ref={dialog} className="cp-modal" data-wide={wide} data-look={look} data-full={full || undefined} aria-label={title}
      onClose={onClose}
      onClick={(e) => { if (e.target === dialog.current) onClose(); }}
    >
      <div className="cp-modal__body">
        <h2 className="cp-modal__title">{title}</h2>
        {children}
      </div>
      {(full || !look) && look !== 'question' && <button type="button" className="cp-icon-button cp-modal__close" aria-label={t.settings.close} title={t.settings.close} onClick={onClose}><CloseIcon /></button>}
    </dialog>
  );
}
