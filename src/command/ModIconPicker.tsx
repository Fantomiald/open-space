import { type KeyboardEvent, type ReactNode, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { ModIcon } from '../../shared/mods.ts';
import { isLogoPicture } from '../../shared/tool-logos.ts';
import { language, t } from '../i18n/index.ts';
import { logoPicture } from '../lib/logo-picture.ts';
import { cellReached, iconLabel, iconsNamed, logoLabel, logosNamed } from '../lib/mod-icon-search.ts';
import { useSessions } from '../state/sessions.ts';
import { MOD_ICONS } from './Icons.tsx';
import { ModMark } from './ModLogo.tsx';

interface Look { icon: ModIcon; logo: string | null }
interface Choice extends Look { key: string; label: string; mark: ReactNode }

export function ModIconPicker({ icon, logo, onPick }: Look & { onPick: (look: Look) => void }) {
  const words = t.mods.settingsView;
  const mods = useSessions((s) => s.mods);
  const toolLogos = useSessions((s) => s.preferences.toolLogos);
  const input = useRef<HTMLInputElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const id = useId();
  const [search, setSearch] = useState('');
  const [imported, setImported] = useState<string[]>([]);
  const [unreadable, setUnreadable] = useState(false);
  const pictures = useMemo(
    () => [...new Set([...imported, ...(mods ?? []).map((mod) => mod.logo), ...Object.values(toolLogos ?? {})].filter(isLogoPicture))],
    [imported, mods, toolLogos],
  );
  const asked = search.trim();
  const logoChoice = (each: string, label: string): Choice => ({ key: each, label, icon, logo: each, mark: <ModMark mod={{ catalog: null, icon, logo: each }} /> });
  const icons = iconsNamed(asked).map((each): Choice => {
    const Each = MOD_ICONS[each];
    return { key: `icon-${each}`, label: iconLabel(each, language), icon: each, logo: null, mark: <Each /> };
  });
  const logos = [...(asked ? [] : pictures.map((each) => logoChoice(each, words.iconPicture))), ...logosNamed(asked).map((each) => logoChoice(each, logoLabel(each)))];
  const groups = [{ title: words.icons, choices: icons }, { title: words.logos, choices: logos }].filter((group) => group.choices.length);
  const choices = groups.flatMap((group) => group.choices);
  const isPicked = (choice: Choice) => (logo ? choice.logo === logo : !choice.logo && choice.icon === icon);
  const reachable = choices.find(isPicked) ?? choices[0];
  useLayoutEffect(() => {
    const box = grid.current;
    if (!box) return;
    const picked = asked ? null : box.querySelector<HTMLElement>('[aria-checked="true"]');
    box.scrollTop = picked ? picked.offsetTop - (box.clientHeight - picked.offsetHeight) / 2 : 0;
  }, [asked, imported]);
  const move = (event: KeyboardEvent<HTMLButtonElement>, choice: Choice) => {
    const cells = [...(grid.current?.querySelectorAll<HTMLElement>('[role="radio"]') ?? [])];
    const next = cellReached(event.key, choices.indexOf(choice), cells.map((cell) => ({ left: cell.offsetLeft, top: cell.offsetTop })));
    if (next === null) return;
    event.preventDefault();
    onPick({ icon: choices[next].icon, logo: choices[next].logo });
    cells[next].focus();
  };
  const searchKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === 'Enter') event.preventDefault();
    if (event.key !== 'Escape' || !search || event.nativeEvent.isComposing) return;
    event.preventDefault();
    event.stopPropagation();
    setSearch('');
  };
  const take = async (file: File | undefined) => {
    if (!file) return;
    const picture = await logoPicture(file);
    setUnreadable(!picture);
    if (!picture) return;
    setSearch('');
    setImported((before) => [picture, ...before]);
    onPick({ icon, logo: picture });
  };
  return (
    <div className="cp-mod-form__field">
      <span>{words.icon}</span>
      <div className="cp-mod-form__find">
        <input
          type="search" value={search} placeholder={words.iconSearch} aria-label={words.iconSearch} autoComplete="off" spellCheck={false}
          onChange={(event) => setSearch(event.target.value)} onKeyDown={searchKey}
        />
        <button type="button" className="cp-button" onClick={() => input.current?.click()}>{words.iconImport}</button>
        <input ref={input} type="file" accept="image/*" hidden onChange={(event) => { void take(event.target.files?.[0]); event.target.value = ''; }} />
      </div>
      {unreadable && <p className="cp-mod-form__error" role="alert">{t.addons.panel.logo.unreadable}</p>}
      <div ref={grid} className="cp-mod-form__icons">
        <div role="radiogroup" aria-label={words.icon}>
          {groups.map((group) => (
            <div key={group.title} role="group" aria-labelledby={`${id}-${group.title}`}>
              <h4 id={`${id}-${group.title}`} className="cp-prefs__group-title">{group.title}</h4>
              <div className="cp-mod-form__grid">
                {group.choices.map((choice) => (
                  <button
                    key={choice.key} type="button" role="radio" className="cp-mod-form__icon" aria-checked={isPicked(choice)} aria-label={choice.label} title={choice.label}
                    tabIndex={choice === reachable ? 0 : -1} onKeyDown={(event) => move(event, choice)} onClick={() => onPick({ icon: choice.icon, logo: choice.logo })}
                  >{choice.mark}</button>
                ))}
              </div>
            </div>
          ))}
        </div>
        <p role="status">{!choices.length && words.iconNone}</p>
      </div>
    </div>
  );
}
