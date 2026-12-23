import { type KeyboardEvent, type RefObject, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { folderName, homeRelative } from '../lib/format.ts';
import { matchFolders } from '../state/folders.ts';
import { CheckIcon, ChevronDownIcon, FolderIcon, FolderOpenIcon, SearchIcon } from './Icons.tsx';
import { followInTopLayer } from './top-layer.ts';
import { useDismiss } from './useDismiss.ts';

export function useMenuUnder(open: boolean, button: RefObject<HTMLElement | null>, menu: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const element = menu.current, anchor = button.current;
    if (!open || !element || !anchor) return;
    return followInTopLayer(element, () => {
      const gap = 6, screen = document.documentElement;
      const box = anchor.getBoundingClientRect();
      const below = screen.clientHeight - box.bottom - 2 * gap, above = box.top - 2 * gap;
      element.style.removeProperty('--menu-max');
      const under = element.scrollHeight <= below || below >= above;
      element.style.setProperty('--menu-max', `${Math.max(0, Math.floor(under ? below : above))}px`);
      element.style.setProperty('--menu-top', under ? `${Math.round(box.bottom + gap)}px` : 'auto');
      element.style.setProperty('--menu-bottom', under ? 'auto' : `${Math.round(screen.clientHeight - box.top + gap)}px`);
      element.style.setProperty('--menu-left', `${Math.round(Math.max(gap, Math.min(box.left, screen.clientWidth - element.offsetWidth - gap)))}px`);
    });
  }, [open, button, menu]);
}

interface Option { key: string; path: string | null; label: string; hint: string; icon: 'folder' | 'default' | 'browse' }

export function FolderMenu({ directories, recent, value, startFolder, quickKeys, onChange, disabled, title, local = true }: {
  directories: readonly string[]; recent: readonly string[]; value: string; startFolder: string; quickKeys: string; onChange: (folder: string) => void; disabled?: boolean; title?: string; /** folders of this computer: its own picker is offered */ local?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [active, setActive] = useState(0);
  const [failed, setFailed] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => { setOpen(false); setQuery(''); setActive(0); setFailed(false); }, []);
  useDismiss(open, box, close);
  useMenuUnder(open, box, menu);
  const words = t.composer.folderMenu;
  const cwd = homeRelative(value.trim() || startFolder);
  const picker = local ? window.openSpaceDesktop?.pickFolder : undefined;
  const wanted = query.trim();

  const groups = useMemo(() => {
    const folder = (path: string): Option => ({ key: path, path, label: folderName(path), hint: homeRelative(path), icon: 'folder' });
    if (wanted) {
      const found = matchFolders(directories, wanted, 30).map(folder);
      const typedPath = /^(~|\/|[a-z]:\\)/i.test(wanted) && !found.some((option) => option.hint === homeRelative(wanted)) ? [folder(wanted)] : [];
      return [{ title: words.folders, options: [...typedPath, ...found] }];
    }
    const recentOptions = recent.filter((path) => homeRelative(path) !== homeRelative(startFolder)).slice(0, 5).map(folder);
    return [
      ...(recentOptions.length ? [{ title: words.recent, options: recentOptions }] : []),
      { title: words.byDefault, options: [{ key: 'default', path: startFolder, label: folderName(startFolder), hint: quickKeys ? words.quickHint(quickKeys) : '', icon: 'default' as const }] },
      ...(picker ? [{ title: '', options: [{ key: 'browse', path: null, label: words.browse, hint: '', icon: 'browse' as const }] }] : []),
    ];
  }, [wanted, directories, recent, startFolder, quickKeys, picker, words]);
  const flat = groups.flatMap((group) => group.options);
  useEffect(() => { setActive(0); }, [wanted]);
  useEffect(() => { if (open) document.getElementById(`folder-menu-${active}`)?.scrollIntoView({ block: 'nearest' }); }, [active, open]);

  const browse = async () => {
    try {
      const folder = await picker?.();
      if (folder) { onChange(homeRelative(folder)); close(); }
    } catch { setFailed(true); }
  };
  const pick = (option: Option | undefined) => {
    if (!option) return;
    if (option.icon === 'browse') { void browse(); return; }
    onChange(option.icon === 'default' ? '' : homeRelative(option.path!));
    close();
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      setActive((current) => (current + step + flat.length) % Math.max(flat.length, 1));
    } else if (event.key === 'Enter') {
      event.preventDefault();
      pick(flat[active]);
    }
  };

  let index = -1;
  return (
    <div className="cp-pick" ref={box}>
      <button
        type="button" className="cp-pick__trigger" aria-expanded={open} aria-haspopup="listbox" disabled={disabled}
        aria-label={`${t.composer.folderPicker.label}: ${cwd}`} title={title ?? cwd} onClick={() => (open ? close() : setOpen(true))}
      >
        <FolderIcon /><span className="cp-pick__label">{folderName(cwd)}</span><ChevronDownIcon />
      </button>
      {open && (
        <div ref={menu} className="cp-pick__menu" popover="manual">
          <label className="cp-pick__search">
            <SearchIcon />
            <input
              type="search" value={query} autoFocus autoComplete="off" spellCheck={false} placeholder={words.search} aria-label={words.search}
              role="combobox" aria-expanded aria-controls="folder-menu" aria-activedescendant={flat.length ? `folder-menu-${active}` : undefined}
              onChange={(e) => setQuery(e.target.value)} onKeyDown={onKeyDown}
            />
          </label>
          <div className="cp-pick__list" id="folder-menu" role="listbox" aria-label={t.composer.folderPicker.list}>
            {groups.map((group) => (
              <div key={group.title || 'more'} className="cp-pick__group" role="group" aria-label={group.title || undefined}>
                {group.title ? <p className="cp-pick__heading">{group.title}</p> : <hr className="cp-pick__separator" />}
                {group.options.map((option) => {
                  index += 1;
                  const mine = index;
                  const chosen = option.icon === 'default' ? !value.trim() : option.path !== null && homeRelative(option.path) === cwd && !!value.trim();
                  return (
                    <div
                      key={option.key} id={`folder-menu-${mine}`} role="option" aria-selected={chosen} data-active={mine === active || undefined} className="cp-pick__option"
                      onPointerDown={(e) => e.preventDefault()} onClick={() => pick(option)} onPointerEnter={() => setActive(mine)}
                    >
                      {option.icon === 'browse' ? <FolderOpenIcon /> : <FolderIcon />}
                      <span className="cp-pick__name">{option.label}</span>
                      <span className="cp-pick__hint" data-mono={option.icon === 'folder' || undefined}>{option.hint}</span>
                      {chosen && <CheckIcon />}
                    </div>
                  );
                })}
              </div>
            ))}
            {!flat.length && <p className="cp-pick__empty">{words.none}</p>}
          </div>
          {failed && <p className="cp-pick__empty" role="alert">{words.browseFailed}</p>}
        </div>
      )}
    </div>
  );
}
