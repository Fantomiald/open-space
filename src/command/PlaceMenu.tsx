import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import type { FolderRepo, StartPoints } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { capitalized } from '../lib/format.ts';
import { type StartFrom, startId } from '../state/starts.ts';
import { useMenuUnder } from './FolderMenu.tsx';
import { BranchIcon, CheckIcon, ChevronDownIcon, ChevronRightIcon, CopyIcon, FolderIcon, PencilIcon, PullRequestIcon } from './Icons.tsx';
import { StartList } from './StartList.tsx';
import { useDismiss } from './useDismiss.ts';

type Shown = 'places' | 'starts' | null;

const LEAST_ROOM = 240;

function startWords(from: StartFrom | null, base: string): { lead: string; name: string; whole: string; icon: ReactNode } {
  const { leads } = t.branches.launcher;
  if (from?.kind === 'worktree') return { lead: leads.copy, name: from.branch, whole: from.branch, icon: <FolderIcon /> };
  if (from?.kind === 'pull') return { lead: leads.pull, name: `#${from.number}`, whole: `#${from.number} ${from.title}`, icon: <PullRequestIcon /> };
  return { lead: leads.branch, name: base, whole: base, icon: <BranchIcon /> };
}

export function PlaceMenu({ repo, points, isolated, from, base, busy, onIsolate, onStarts, onStart }: {
  repo: FolderRepo; points: StartPoints | undefined; isolated: boolean; from: StartFrom | null; base: string; busy: string;
  onIsolate: (isolated: boolean) => void; onStarts: () => void; onStart: (from: StartFrom) => void;
}) {
  const [shown, setShown] = useState<Shown>(null);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const cameBack = useRef(false);
  const words = t.branches.launcher;
  const close = useCallback(() => setShown(null), []);
  const leave = useCallback(() => { setShown(null); trigger.current?.focus(); }, []);
  const back = useCallback(() => { cameBack.current = true; setShown('places'); }, []);
  useDismiss(shown !== null, box, close, shown === 'starts' ? back : leave);
  useMenuUnder(shown !== null, box, menu, shown === 'starts' ? LEAST_ROOM : undefined);
  useEffect(() => {
    if (shown !== 'places') return;
    menu.current?.querySelector<HTMLElement>(cameBack.current ? '[aria-haspopup]' : '[aria-checked="true"]')?.focus();
    cameBack.current = false;
  }, [shown]);

  const start = startWords(from, base);
  const left = repo.dirty > 0 && from?.kind !== 'worktree' ? words.dirty(repo.dirty) : '';
  let startHint = words.otherStart;
  if (from?.kind === 'worktree') startHint = words.already;
  else if (from?.kind === 'pull') startHint = from.title;
  const said = isolated ? `${capitalized(start.lead)} ${start.whole}. ${words.copyHint}.` : `${words.hereHint} ${repo.branch}.`;

  const openStarts = () => { setShown('starts'); onStarts(); };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Tab') { close(); return; }
    const rows = [...event.currentTarget.querySelectorAll<HTMLElement>('button')];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: rows.length - 1 }[event.key];
    if (next !== undefined) { event.preventDefault(); rows[(next + rows.length) % rows.length]?.focus(); }
    else if (event.key === 'ArrowRight' && rows[at]?.ariaHasPopup) { event.preventDefault(); openStarts(); }
  };

  const place = (copy: boolean, icon: ReactNode, title: string, hint: string) => (
    <button type="button" role="menuitemradio" aria-checked={isolated === copy} className="cp-place__row" onClick={() => onIsolate(copy)}>
      <PlaceRow icon={icon} title={title} hint={hint} />
      {isolated === copy && <CheckIcon />}
    </button>
  );

  return (
    <div className="cp-pick cp-place" ref={box}>
      <Tooltip text={busy ? `${busy} ${said}` : said}>
        <button
          ref={trigger} type="button" className="cp-pick__trigger" aria-haspopup="menu" aria-expanded={shown !== null}
          aria-label={isolated ? `${words.copied} ${start.lead} ${start.name}` : words.here} onClick={() => setShown(shown ? null : 'places')}
        >
          {isolated ? <CopyIcon /> : <PencilIcon />}
          <span className="cp-place__label">{isolated ? words.copied : words.here}</span>
          {isolated && <span className="cp-place__from">{start.lead} {start.name}</span>}
          <ChevronDownIcon />
        </button>
      </Tooltip>
      {shown && (
        <div ref={menu} className="cp-pick__menu" popover="manual" data-view={shown}>
          {shown === 'starts' ? (
            <StartList repo={repo} points={points} chosen={startId(from, base)} onBack={back} onChoose={(chosen) => { leave(); onStart(chosen); }} />
          ) : (
            <div role="menu" aria-label={words.place} onKeyDown={onKeyDown}>
              {place(false, <PencilIcon />, words.here, `${words.hereHint} ${repo.branch}`)}
              {place(true, <CopyIcon />, words.copy, words.copyHint)}
              {isolated && (
                <>
                  <hr className="cp-place__line" />
                  <button type="button" role="menuitem" aria-haspopup="listbox" className="cp-place__row" title={start.whole} onClick={openStarts}>
                    <PlaceRow icon={start.icon} title={`${capitalized(start.lead)} ${start.name}`} hint={left || startHint} warns={!!left} />
                    <ChevronRightIcon />
                  </button>
                </>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

const PlaceRow = ({ icon, title, hint, warns }: { icon: ReactNode; title: string; hint: string; warns?: boolean }) => (
  <>
    <span className="cp-place__icon" aria-hidden="true">{icon}</span>
    <span className="cp-place__text"><strong>{title}</strong><small data-warns={warns || undefined}>{hint}</small></span>
  </>
);
