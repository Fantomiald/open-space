import type { ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { ChevronLeftIcon, CloseIcon } from './Icons.tsx';

/** The page's header, like a settings section's: its picture, its title and what it is, then its actions. */
export function PageHead({ picture, title, intro, children, close, back }: { picture: ReactNode; title: string; intro: string; children?: ReactNode; close?: () => void; back?: () => void }) {
  return (
    <header className="cp-prefs__head cp-team__head">
      {back && <button type="button" className="cp-icon-button cp-pipes__back" aria-label={t.settings.close} title={t.settings.close} onClick={back}><ChevronLeftIcon /></button>}
      <span className="cp-prefs__head-icon cp-team__face">{picture}</span>
      <div><h3>{title}</h3>{intro && <p>{intro}</p>}</div>
      <div className="cp-team__actions">
        {children}
        {close && <button type="button" className="cp-icon-button cp-prefs__close cp-own-close" aria-label={t.settings.close} title={t.settings.close} onClick={close}><CloseIcon /></button>}
      </div>
    </header>
  );
}
