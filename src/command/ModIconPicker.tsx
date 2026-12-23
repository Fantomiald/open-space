import { type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from 'react';
import { MOD_ICONS as ICON_NAMES, type ModIcon } from '../../shared/mods.ts';
import { isLogoPicture, knownLogo, TOOL_LOGOS } from '../../shared/tool-logos.ts';
import { t } from '../i18n/index.ts';
import { logoPicture } from '../lib/logo-picture.ts';
import { useSessions } from '../state/sessions.ts';
import { MOD_ICONS } from './Icons.tsx';
import { ModMark } from './ModLogo.tsx';

interface Look { icon: ModIcon; logo: string | null }
interface Choice extends Look { key: string; label: string; mark: ReactNode }

const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
const LOGO_NAMES = Object.keys(TOOL_LOGOS).sort();

export function ModIconPicker({ icon, logo, onPick }: Look & { onPick: (look: Look) => void }) {
  const words = t.mods.settingsView;
  const mods = useSessions((s) => s.mods);
  const toolLogos = useSessions((s) => s.preferences.toolLogos);
  const input = useRef<HTMLInputElement>(null);
  const [search, setSearch] = useState('');
  const [imported, setImported] = useState<string[]>([]);
  const [unreadable, setUnreadable] = useState(false);
  const pictures = useMemo(
    () => [...new Set([...imported, ...(mods ?? []).map((mod) => mod.logo), ...Object.values(toolLogos ?? {})].filter(isLogoPicture))],
    [imported, mods, toolLogos],
  );
  const asked = search.trim().toLowerCase();
  const matches = (name: string) => name.includes(asked) || knownLogo(asked) === name;
  const logoChoice = (each: string, label: string): Choice => ({ key: each, label, icon, logo: each, mark: <ModMark mod={{ catalog: null, icon, logo: each }} /> });
  const choices: Choice[] = [
    ...(asked ? [] : pictures.map((each) => logoChoice(each, words.iconPicture))),
    ...ICON_NAMES.filter((each) => each.includes(asked)).map((each) => {
      const Each = MOD_ICONS[each];
      return { key: `icon-${each}`, label: each, icon: each, logo: null, mark: <Each /> };
    }),
    ...LOGO_NAMES.filter(matches).map((each) => logoChoice(each, each)),
  ];
  const isPicked = (choice: Choice) => (logo ? choice.logo === logo : !choice.logo && choice.icon === icon);
  const reachable = Math.max(0, choices.findIndex(isPicked));
  const move = (event: KeyboardEvent<HTMLButtonElement>, at: number) => {
    const step = STEPS[event.key];
    if (!step) return;
    event.preventDefault();
    const next = (at + step + choices.length) % choices.length;
    onPick({ icon: choices[next].icon, logo: choices[next].logo });
    (event.currentTarget.parentElement?.children[next] as HTMLElement | undefined)?.focus();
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
          onChange={(event) => setSearch(event.target.value)} onKeyDown={(event) => { if (event.key === 'Enter') event.preventDefault(); }}
        />
        <button type="button" className="cp-button" onClick={() => input.current?.click()}>{words.iconImport}</button>
        <input ref={input} type="file" accept="image/*" hidden onChange={(event) => { void take(event.target.files?.[0]); event.target.value = ''; }} />
      </div>
      {unreadable && <p className="cp-mod-form__error" role="alert">{t.addons.panel.logo.unreadable}</p>}
      <div className="cp-mod-form__icons" role="radiogroup" aria-label={words.icon}>
        {choices.map((choice, at) => (
          <button
            key={choice.key} type="button" role="radio" className="cp-mod-form__icon" aria-checked={isPicked(choice)} aria-label={choice.label} title={choice.label}
            tabIndex={at === reachable ? 0 : -1} onKeyDown={(event) => move(event, at)} onClick={() => onPick({ icon: choice.icon, logo: choice.logo })}
          >{choice.mark}</button>
        ))}
        {!choices.length && <p>{words.iconNone}</p>}
      </div>
    </div>
  );
}
