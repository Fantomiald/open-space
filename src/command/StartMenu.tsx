import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { FolderRepo, StartPoints } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { type StartFrom, type StartKind, startGroups } from '../state/starts.ts';
import { useMenuUnder } from './FolderMenu.tsx';
import { BranchIcon, FolderIcon, PullRequestIcon, SearchIcon, TicketIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';

const ICONS: Record<StartKind, ReactNode> = { worktrees: <FolderIcon />, branches: <BranchIcon />, pulls: <PullRequestIcon />, issues: <TicketIcon /> };

export function StartMenu({ repo, points, onOpen, onChoose }: { repo: FolderRepo; points: StartPoints | undefined; onOpen: () => void; onChoose: (from: StartFrom) => void }) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const box = useRef<HTMLSpanElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setQuery(''); setActive(0); }, []);
  useDismiss(open, box, close);
  useMenuUnder(open, box, menu);
  const words = t.branches.launcher;
  const groups = useMemo(() => startGroups(repo, points, query), [repo, points, query]);
  const flat = groups.flatMap((group) => group.rows);
  useEffect(() => { if (open) document.getElementById(`start-menu-${active}`)?.scrollIntoView({ block: 'nearest' }); }, [active, open]);

  const pick = (at: number) => {
    const row = flat[at];
    if (!row) return;
    onChoose(row.from);
    close();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      setActive((current) => (current + (event.key === 'ArrowDown' ? 1 : -1) + flat.length) % Math.max(flat.length, 1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      pick(active);
    }
  };

  let index = -1;
  const said = points ? points.why : words.reading;
  return (
    <span className="cp-pick" ref={box}>
      <button type="button" className="cp-link" title={words.changeTitle} aria-expanded={open} aria-haspopup="listbox" onClick={() => { if (open) { close(); } else { setOpen(true); onOpen(); } }}>{words.change}</button>
      {open && (
        <div ref={menu} className="cp-pick__menu" popover="manual">
          <label className="cp-pick__search">
            <SearchIcon />
            <input
              type="search" value={query} autoFocus autoComplete="off" spellCheck={false} placeholder={words.search} aria-label={words.search}
              role="combobox" aria-expanded aria-controls="start-menu" aria-activedescendant={flat.length ? `start-menu-${active}` : undefined}
              onChange={(e) => { setQuery(e.target.value); setActive(0); }} onKeyDown={onKeyDown}
            />
          </label>
          <div className="cp-pick__list" id="start-menu" role="listbox" aria-label={words.base}>
            {groups.map((group) => (
              <div key={group.kind} className="cp-pick__group" role="group" aria-label={words.groups[group.kind]}>
                <p className="cp-pick__heading">{words.groups[group.kind]}</p>
                {group.rows.map((row) => {
                  index += 1;
                  const mine = index;
                  return (
                    <div
                      key={row.id} id={`start-menu-${mine}`} role="option" aria-selected={mine === active} data-active={mine === active || undefined} className="cp-pick__option" data-titled={group.kind === 'pulls' || group.kind === 'issues' || undefined}
                      onPointerDown={(e) => e.preventDefault()} onClick={() => pick(mine)} onPointerEnter={() => setActive(mine)}
                    >
                      {ICONS[group.kind]}
                      <span className="cp-pick__name">{row.name}</span>
                      <span className="cp-pick__hint" data-mono={group.kind === 'worktrees' || undefined}>{row.remote ? words.remote : group.kind === 'worktrees' ? homeRelative(row.hint) : row.hint}</span>
                    </div>
                  );
                })}
              </div>
            ))}
            {!flat.length && points && <p className="cp-pick__empty">{words.none}</p>}
            {said && <p className="cp-pick__empty" role="status">{said}</p>}
          </div>
        </div>
      )}
    </span>
  );
}
