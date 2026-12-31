import { useLayoutEffect, useRef, useState } from 'react';
import { CUSTOM_STYLE_KEYS, MAX_SAVED_STYLES, MAX_STYLE_NAME, styleName, type CustomStyle, type MoreStyleKey, type SavedStyle } from '../../shared/custom-style.ts';
import { WINDOW_STYLES, type Preferences, type WindowStyle } from '../../shared/protocol.ts';
import { applyCustomStyle, builtInColors, showStyle } from '../design/custom-style.ts';
import { isLight, shownColors, themeOf } from '../design/themes.ts';
import { t } from '../i18n/index.ts';
import { MAX_THEME_BYTES, readTheme } from '../state/theme-file.ts';
import { CreateButton, GroupAction } from './Group.tsx';
import { ChevronDownIcon, DuplicateIcon, ResetIcon } from './Icons.tsx';
import { SureButton } from './Sure.tsx';

const BUILT_IN = WINDOW_STYLES.filter((style) => style !== 'custom');

const MORE_GROUPS: { group: 'surfaces' | 'text' | 'states'; keys: MoreStyleKey[] }[] = [
  { group: 'surfaces', keys: ['floor', 'nav', 'work', 'head', 'field', 'canvas', 'node'] },
  { group: 'text', keys: ['secondary', 'accentText', 'focus'] },
  { group: 'states', keys: ['permission', 'reply', 'working', 'error', 'idle', 'peer', 'compact'] },
];

function Swatch({ label, value, onChange }: { label: string; value: string; onChange: (value: string) => void }) {
  return (
    <label className="cp-style-swatch">
      <input type="color" value={value} onChange={(e) => onChange(e.target.value)} />
      <span className="cp-style-swatch__label">{label}</span>
      <code className="cp-style-swatch__hex">{value}</code>
    </label>
  );
}

/** A colour is the user's own: it cannot be in a sheet. */
function ColorDot({ color }: { color: string }) {
  const dot = useRef<HTMLElement>(null);
  useLayoutEffect(() => { dot.current?.style.setProperty('--dot', color); }, [color]);
  return <i ref={dot} />;
}

type Overrides = NonNullable<Preferences['styleOverrides']>;
type Changes = Partial<Pick<Preferences, 'windowStyle' | 'customStyles' | 'customStyleId' | 'styleOverrides'>>;

interface Props {
  windowStyle: WindowStyle;
  customStyles: SavedStyle[];
  customStyleId: string | undefined;
  styleOverrides: Overrides;
  onChange: (changes: Changes) => void;
}

export function StylePreview({ builtIn, colors }: { builtIn?: WindowStyle; colors?: CustomStyle }) {
  const box = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => { if (box.current) applyCustomStyle(themeOf(builtIn ?? 'custom', colors ?? null), box.current); }, [builtIn, colors]);
  return (
    <span ref={box} className="cp-style-preview">
      <span className="cp-style-preview__side"><i /><i /><i /></span>
      <span className="cp-style-preview__body">
        <span className="cp-style-preview__line" />
        <span className="cp-style-preview__line" data-muted="true" />
        <span className="cp-style-preview__pill" />
      </span>
    </span>
  );
}

export function StylePicker({ windowStyle, customStyles, customStyleId, styleOverrides, onChange }: Props) {
  const words = t.settings.prefs.rows.windowStyle;
  const saved = windowStyle === 'custom' ? customStyles.find((style) => style.id === customStyleId) : undefined;
  const builtIn = windowStyle === 'custom' ? undefined : windowStyle;
  const override = builtIn ? styleOverrides[builtIn] : undefined;
  const colors = saved?.colors ?? override ?? builtInColors(builtIn ?? 'classic');
  const [name, setName] = useState(saved?.name ?? '');
  const [named, setNamed] = useState(saved?.id);
  const [more, setMore] = useState(false);
  const [unread, setUnread] = useState(false);
  const [recolors, setRecolors] = useState(false);
  const [asked, setAsked] = useState<boolean | null>(null);
  if (named !== saved?.id) {
    setNamed(saved?.id);
    setName(saved?.name ?? '');
  }

  const replace = (next: SavedStyle) => onChange({ customStyles: customStyles.map((style) => (style.id === next.id ? next : style)) });

  const create = (from: CustomStyle, base: string) => {
    const id = `style-${Date.now().toString(36)}`;
    const taken = new Set(customStyles.map((style) => style.name));
    let label = styleName(base);
    for (let number = 2; taken.has(label); number += 1) label = styleName(`${base} ${number}`);
    showStyle('custom', from);
    onChange({ customStyles: [...customStyles, { id, name: label, colors: from }], customStyleId: id, windowStyle: 'custom' });
    setAsked(null);
  };

  const bring = async (file: File) => {
    const theme = file.size > MAX_THEME_BYTES ? null : readTheme(await file.text(), file.name);
    setUnread(!theme);
    if (theme) create(theme.colors, theme.name);
  };

  const remove = (style: SavedStyle) => {
    showStyle('classic', styleOverrides.classic ?? null);
    onChange({ customStyles: customStyles.filter((each) => each.id !== style.id), customStyleId: undefined, windowStyle: 'classic' });
  };

  const save = (next: CustomStyle) => {
    showStyle(windowStyle, next);
    if (saved) replace({ ...saved, colors: next });
    else if (builtIn) onChange({ styleOverrides: { ...styleOverrides, [builtIn]: next } });
  };
  const recolor = (key: Exclude<keyof CustomStyle, 'more'>, value: string) => save({ ...colors, [key]: value });
  const recolorMore = (key: MoreStyleKey, value: string) => save({ ...colors, more: { ...colors.more, [key]: value } });
  const shown = more ? shownColors(themeOf(windowStyle, colors)) : null;

  const reset = (style: WindowStyle) => {
    const { [style]: _dropped, ...rest } = styleOverrides;
    showStyle(style, null);
    onChange({ styleOverrides: rest });
  };

  const full = customStyles.length >= MAX_SAVED_STYLES;
  const isLightStyle = (style: WindowStyle, own?: CustomStyle | null) => isLight(themeOf(style, own ?? null));
  const light = asked ?? isLightStyle(windowStyle, saved?.colors ?? override);
  const label = saved?.name ?? words.options[builtIn ?? 'classic'];

  return (
    <div className="cp-styles">
      <GroupAction>
        <span className="cp-segmented cp-settings__choice" role="radiogroup" aria-label={words.title}>
          {([false, true] as const).map((each) => <button key={String(each)} type="button" role="radio" aria-checked={light === each} onClick={() => setAsked(each)}>{each ? words.shades.light : words.shades.dark}</button>)}
        </span>
        <label className="cp-button cp-styles__import" data-variant="quiet" data-disabled={full || undefined} title={full ? words.full : words.importHint}>
          {words.import}
          <input type="file" className="cp-sr-only" accept=".json,.jsonc" disabled={full} aria-label={words.importHint} onChange={(e) => { const file = e.target.files?.[0]; e.target.value = ''; if (file) void bring(file); }} />
        </label>
        <CreateButton label={words.new} title={full ? words.full : words.newHint} disabled={full} onClick={() => { create(colors, words.newName); setRecolors(true); }} />
      </GroupAction>
      <div className="cp-styles__grid" role="radiogroup" aria-label={words.title}>
        {BUILT_IN.filter((style) => isLightStyle(style, styleOverrides[style]) === light).map((style) => (
          <button key={style} type="button" role="radio" aria-checked={windowStyle === style} className="cp-style-option" title={styleOverrides[style] ? `${words.options[style]} · ${words.edited}` : undefined} onClick={() => { showStyle(style, styleOverrides[style] ?? null); onChange({ windowStyle: style }); }}>
            <StylePreview builtIn={style} colors={styleOverrides[style]} />
            <span className="cp-style-option__name">
              {words.options[style]}
              {styleOverrides[style] && <span className="cp-style-option__edited" title={words.edited} />}
            </span>
          </button>
        ))}
        {customStyles.filter((style) => isLightStyle('custom', style.colors) === light).map((style) => (
          <button key={style.id} type="button" role="radio" aria-checked={saved?.id === style.id} className="cp-style-option" onClick={() => { showStyle('custom', style.colors); onChange({ windowStyle: 'custom', customStyleId: style.id }); }}>
            <StylePreview colors={style.colors} />
            <span className="cp-style-option__name">{style.name}</span>
          </button>
        ))}
      </div>
      {unread && <p className="cp-trigger__error" role="alert">{words.unreadable}</p>}
      <div className="cp-style-editor">
        <div className="cp-style-editor__head">
          {saved && recolors ? (
            <input
              type="text" aria-label={words.name} value={name} maxLength={MAX_STYLE_NAME}
              onChange={(e) => { setName(e.target.value); const next = styleName(e.target.value); if (next) replace({ ...saved, name: next }); }}
              onBlur={() => setName(saved.name)}
            />
          ) : (
            <span className="cp-style-editor__name">
              {words.colorsOf(label)}
              {override && <span className="cp-style-editor__badge">{words.edited}</span>}
            </span>
          )}
          {!recolors && <span className="cp-style-editor__dots" aria-hidden="true">{CUSTOM_STYLE_KEYS.map((key) => <ColorDot key={key} color={colors[key]} />)}</span>}
          {recolors && builtIn && override && (
            <button type="button" className="cp-button" data-size="small" onClick={() => reset(builtIn)}><ResetIcon />{words.reset}</button>
          )}
          {recolors && <button type="button" className="cp-icon-button" aria-label={words.duplicate} title={words.duplicate} disabled={full} onClick={() => create(colors, words.copyOf(label))}><DuplicateIcon /></button>}
          {recolors && saved && <SureButton bare label={words.remove} ask={{ title: t.common.sure.delete(saved.name), said: t.common.sure.style, yes: t.common.sure.deleteYes, act: () => remove(saved) }} />}
          <button type="button" className="cp-button" data-size="small" aria-expanded={recolors} onClick={() => setRecolors(!recolors)}>{recolors ? words.done : words.change}</button>
        </div>
        {recolors && <div className="cp-style-editor__colors">
          {CUSTOM_STYLE_KEYS.map((key) => <Swatch key={key} label={words.colors[key]} value={colors[key]} onChange={(value) => recolor(key, value)} />)}
        </div>}
        {recolors && shown && (
          <div className="cp-style-editor__more-grid">
            {MORE_GROUPS.map(({ group, keys }) => (
              <div key={group} className="cp-style-editor__group">
                <p className="cp-style-editor__group-title">{words.groups[group]}</p>
                {keys.map((key) => <Swatch key={key} label={words.moreColors[key]} value={colors.more?.[key] ?? shown[key]} onChange={(value) => recolorMore(key, value)} />)}
              </div>
            ))}
          </div>
        )}
        {recolors && <button type="button" className="cp-button cp-style-editor__more" data-variant="quiet" data-size="small" aria-expanded={more} onClick={() => setMore(!more)}>
          <ChevronDownIcon />{more ? words.less : words.more}
        </button>}
      </div>
    </div>
  );
}
