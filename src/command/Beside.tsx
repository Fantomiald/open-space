import type { ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { CloseIcon } from './Icons.tsx';

/** What is at the right of a page: the thing chosen in it, its name on the line of the page's own. */
export function BesideHead({ mark, title, close = t.addons.close, onClose, children }: { mark?: ReactNode; title: string; close?: string; onClose?: () => void; children?: ReactNode }) {
  return (
    <header className="cp-beside__head">
      {mark}
      <h3 title={title}>{title}</h3>
      {children}
      {onClose && <button type="button" className="cp-icon-button" aria-label={close} title={close} onClick={onClose}><CloseIcon /></button>}
    </header>
  );
}

/** A part of it, a line under it. */
export function BesideGroup({ title, action, children }: { title?: string; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="cp-beside__group" aria-label={title}>
      {title && <h4 className="cp-beside__title">{title}{action}</h4>}
      {children}
    </section>
  );
}
