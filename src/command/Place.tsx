import { type ReactNode, useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { isPhone } from '../lib/phone.ts';
import { ToolMark } from './ToolLogo.tsx';
import { CloseIcon, SparklesIcon } from './Icons.tsx';
import { SheetHead } from './Group.tsx';
import { TourButton } from './PageTour.tsx';
import { useEscape } from './useEscape.ts';

/**
 * What the pages share (the automations, the pipelines, the dashboards, the mods, the tools): a column with the name of
 * the page, and the panel that slides over it from the right to make one of its things or to open it. The app has the
 * same ones (native/app/src/screens/shared/place.rs).
 */
export function Place({ title, note, action, panel, onClosePanel, children }: { title: string; note: string; action?: ReactNode; panel?: ReactNode; onClosePanel: () => void; children: ReactNode }) {
  return (
    <section className="cp-shell" aria-label={title} data-panel={!!panel || undefined}>
      <div className="cp-sheet__scroll" inert={!!panel}>
        <div className="cp-shell__column">
          <SheetHead title={title} beside={<TourButton />} note={note}>{action}</SheetHead>
          {children}
        </div>
      </div>
      {panel && <SlidePanel label={title} onClose={onClosePanel}>{panel}</SlidePanel>}
    </section>
  );
}

/** Square on its left, it slides over the page: pressed beside it, or by Escape, it closes. */
export function SlidePanel({ label, narrow, onClose, children }: { label: string; narrow?: boolean; onClose: () => void; children: ReactNode }) {
  const side = useRef<HTMLElement>(null);
  const [before] = useState(() => document.activeElement);
  useEscape(onClose);
  useEffect(() => {
    const action = isPhone() ? null : side.current?.querySelector<HTMLElement>('[data-autofocus]');
    (action ?? side.current)?.focus({ preventScroll: true });
    return () => { if (before instanceof HTMLElement && before.isConnected) before.focus({ preventScroll: true }); };
  }, [before]);
  return (
    <>
      <div className="cp-slide__veil" aria-hidden="true" onClick={onClose} />
      <aside ref={side} className="cp-slide" tabIndex={-1} aria-label={label} data-narrow={narrow || undefined}>{children}</aside>
    </>
  );
}

/** The top of a panel: what closes it at the left, what is done at the right. */
export function PanelHead({ onClose, children }: { onClose: () => void; children?: ReactNode }) {
  return (
    <header className="cp-slide__head">
      <button type="button" className="cp-icon-button" aria-label={t.settings.close} title={t.settings.close} onClick={onClose}><CloseIcon /></button>
      <span className="cp-slide__ends">{children}</span>
    </header>
  );
}

/** What a panel is about: its mark, its name, a line under it. */
export function PanelTitle({ mark, name, note }: { mark?: ReactNode; name: string; note?: ReactNode }) {
  return <div className="cp-slide__title">{mark}<div><h3>{name}</h3>{note && <p>{note}</p>}</div></div>;
}

/** A part of a panel: what it is about, then what is set there. */
export function PanelPart({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return <section className="cp-slide__part"><header><h4>{title}</h4>{action}</header>{children}</section>;
}

export interface Example { logo?: string; words: string }

/** Under the field of a page, a few things to ask for: pressed, their words are in the field. */
export function Examples({ all, onPick }: { all: readonly Example[]; onPick: (words: string) => void }) {
  return (
    <div className="cp-examples">
      {all.map(({ logo, words }) => <button key={words} type="button" onClick={() => onPick(words)}>{logo ? <ToolMark id={logo} small /> : <SparklesIcon />}<span>{words}</span></button>)}
    </div>
  );
}
