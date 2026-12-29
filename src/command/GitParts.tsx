import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import type { GitFile, GitOutcome } from '../../shared/git.ts';
import { t } from '../i18n/index.ts';
import { splitPath } from '../lib/format.ts';
import { MODIFIER } from '../lib/platform.ts';
import { useSessions } from '../state/sessions.ts';
import { LineCounts } from './LineCounts.tsx';
import { CheckIcon, ChevronDownIcon, ChevronRightIcon, ChevronUpIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

export function toastFailure(outcome: GitOutcome) {
  if (!outcome.ok) useSessions.getState().toast('error', outcome.why);
  return outcome.ok;
}

export function Tick({ checked, label, onChange, disabled }: { checked: boolean; label: string; onChange: (checked: boolean) => void; disabled?: boolean }) {
  return <button type="button" role="checkbox" className="cp-git-tick" aria-checked={checked} aria-label={label} disabled={disabled} onClick={() => onChange(!checked)}><CheckIcon /></button>;
}

export function Section({ title, note, end, children }: { title: string; note?: ReactNode; end?: ReactNode; children: ReactNode }) {
  return (
    <section className="cp-git__section" aria-label={title}>
      <header className="cp-git__section-head"><h3>{title}</h3>{note && <span className="cp-git__quiet">{note}</span>}{end && <span className="cp-git__end">{end}</span>}</header>
      {children}
    </section>
  );
}

export function StateRow({ icon, title, note, tone, children, open: opened = false, end }: { icon: ReactNode; title: string; note?: ReactNode; tone?: 'good' | 'warn' | 'bad' | 'work'; children?: ReactNode; open?: boolean; end?: ReactNode }) {
  const [chosen, setChosen] = useState<boolean | null>(null);
  const open = chosen ?? opened, words = <><span className="cp-git-row__icon" data-tone={tone}>{icon}</span><span className="cp-git-row__name">{title}</span>{note && <span className="cp-git__quiet">{note}</span>}</>;
  return (
    <section className="cp-git-row" aria-label={title}>
      <header>{children ? <button type="button" aria-expanded={open} onClick={() => setChosen(!open)}>{words}</button> : <div>{words}</div>}{end}</header>
      {open && children}
    </section>
  );
}

export function Fold({ title, note, open: opened = false, children }: { title: string; note?: ReactNode; open?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(opened);
  const id = useId();
  return (
    <section className="cp-git__section" data-fold>
      <button type="button" className="cp-git__fold" aria-expanded={open} aria-controls={id} onClick={() => setOpen(!open)}><ChevronRightIcon /><b>{title}</b>{note && <span className="cp-git__quiet">{note}</span>}</button>
      {open && <div id={id}>{children}</div>}
    </section>
  );
}

export function FilePath({ path }: { path: string }) {
  const { folder, name } = splitPath(path);
  return <span className="cp-git__path" title={path}><span>{folder}</span><b>{name}</b></span>;
}

export function FileCounts({ file }: { file: Pick<GitFile, 'added' | 'removed' | 'status' | 'binary'> }) {
  if (file.status === 'conflict' || file.binary || file.added + file.removed === 0) return <span className="cp-git__quiet" data-tone={file.status === 'conflict' ? 'bad' : undefined}>{t.git.work.status[file.status]}</span>;
  return <LineCounts added={file.added} removed={file.removed} />;
}

export interface Choice { key: string; label: string; text?: string; icon?: ReactNode; checked?: boolean; /** turned on or off by itself, not one of several */ toggle?: boolean; disabled?: boolean; danger?: boolean; run: () => void }

export function ChoiceMenu({ label, choices, trigger, className, up = false, quiet = false }: { quiet?: boolean; label: string; choices: readonly Choice[]; trigger: ReactNode; className: string; up?: boolean }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  return (
    <span ref={box} className="cp-git-menu">
      <button type="button" className={className} data-variant={quiet ? 'quiet' : undefined} aria-haspopup="menu" aria-expanded={open} aria-label={label} title={label} onClick={() => setOpen(!open)}>{trigger}{!trigger && (up ? <ChevronUpIcon /> : <ChevronDownIcon />)}</button>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-git-menu__list" popover="manual" role="menu" aria-label={label}>
          {choices.map((choice) => (
            <button key={choice.key} type="button" {...(choice.checked === undefined ? { role: 'menuitem' } : { role: choice.toggle ? 'menuitemcheckbox' : 'menuitemradio', 'aria-checked': choice.checked })} disabled={choice.disabled} data-variant={choice.danger ? 'danger' : undefined} onClick={() => { close(); choice.run(); }}>
              {choice.icon}<span className="cp-git-menu__text"><span>{choice.label}</span>{choice.text && <small>{choice.text}</small>}</span>{choice.checked && <CheckIcon />}
            </button>
          ))}
        </div>
      )}
    </span>
  );
}

export function MainAction({ label, onClick, disabled, busy, choices, note, end }: { label: string; onClick: () => void; disabled?: boolean; busy?: boolean; choices?: readonly Choice[]; note?: ReactNode; end?: ReactNode }) {
  return (
    <>
      {(note || end) && <p className="cp-git__note"><span>{note}</span>{end}</p>}
      <div className="cp-git__go" data-split={choices?.length ? true : undefined}>
        <button type="button" className="cp-button" data-variant="primary" data-git-main disabled={disabled || busy} aria-busy={busy || undefined} onClick={onClick}>{busy && <span className="cp-git-spin" aria-hidden="true" />}{label}{!busy && <kbd className="cp-kbd">{MODIFIER}↵</kbd>}</button>
        {!!choices?.length && <ChoiceMenu className="cp-button cp-git__more" label={t.git.more} choices={choices} trigger={null} up />}
      </div>
    </>
  );
}

export function MainPair({ left, onLeft, ...main }: { left: string; onLeft: () => void } & Parameters<typeof MainAction>[0]) {
  return <div className="cp-git-pair"><button type="button" className="cp-button" data-variant="quiet" disabled={main.busy} onClick={onLeft}>{left}</button><div><MainAction {...main} /></div></div>;
}

export function ConfirmButton({ label, confirm, onConfirm, className = 'cp-button', children, disabled }: { label: string; confirm: string; onConfirm: () => void; className?: string; children?: ReactNode; disabled?: boolean }) {
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    if (!asked) return;
    const later = setTimeout(() => setAsked(false), 4000);
    return () => clearTimeout(later);
  }, [asked]);
  return (
    <button type="button" className={asked ? 'cp-button cp-git__sure' : className} data-size="small" data-variant={asked ? 'danger' : 'quiet'} disabled={disabled} aria-label={asked ? undefined : label} title={asked ? undefined : label} onBlur={() => setAsked(false)} onClick={() => { if (asked) { setAsked(false); onConfirm(); } else setAsked(true); }}>
      {asked ? confirm : children ?? label}
    </button>
  );
}

export function Notice({ tone, title, children, log, end }: { tone: 'bad' | 'warn'; title: string; children?: ReactNode; log?: string; end?: ReactNode }) {
  return (
    <div className="cp-git__notice" data-tone={tone} role="status">
      <b>{title}</b>
      {children && <p>{children}</p>}
      {log && <pre>{log}</pre>}
      {end && <div className="cp-git__notice-end">{end}</div>}
    </div>
  );
}

export const Face = ({ login }: { login: string }) => <span className="cp-git-face" aria-hidden="true">{login.slice(0, 1).toUpperCase()}</span>;
