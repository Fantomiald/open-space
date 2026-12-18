import { useLayoutEffect, useRef, useState } from 'react';
import { CUSTOM_STYLE_KEYS, MAX_SAVED_STYLES, MAX_STYLE_NAME, styleName, type CustomStyle, type SavedStyle } from '../../shared/custom-style.ts';
import { WINDOW_STYLES, type Preferences, type WindowStyle } from '../../shared/protocol.ts';
import { applyCustomStyle, builtInColors, showStyle } from '../design/custom-style.ts';
import { t } from '../i18n/index.ts';
import { DuplicateIcon, PlusIcon, RemoveIcon, ResetIcon } from './Icons.tsx';

const BUILT_IN = WINDOW_STYLES.filter((style) => style !== 'custom');

type Overrides = NonNullable<Preferences['styleOverrides']>;
type Changes = Partial<Pick<Preferences, 'windowStyle' | 'customStyles' | 'customStyleId' | 'styleOverrides'>>;

interface Props {
  windowStyle: WindowStyle;
  customStyles: SavedStyle[];
  customStyleId: string | undefined;
  styleOverrides: Overrides;
  onChange: (changes: Changes) => void;
}

function Preview({ builtIn, colors }: { builtIn?: WindowStyle; colors?: CustomStyle }) {
  const box = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => { if (box.current) applyCustomStyle(colors ?? null, box.current); }, [colors]);
  return (
    <span ref={box} className="cp-style-preview" data-window-style={builtIn}>
      <span className="cp-style-preview__side" />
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
  };

  const remove = (style: SavedStyle) => {
    showStyle('classic', styleOverrides.classic ?? null);
    onChange({ customStyles: customStyles.filter((each) => each.id !== style.id), customStyleId: undefined, windowStyle: 'classic' });
  };

  const recolor = (key: keyof CustomStyle, value: string) => {
    const next = { ...colors, [key]: value };
    applyCustomStyle(next);
    if (saved) replace({ ...saved, colors: next });
    else if (builtIn) onChange({ styleOverrides: { ...styleOverrides, [builtIn]: next } });
  };

  const reset = (style: WindowStyle) => {
    const { [style]: _dropped, ...rest } = styleOverrides;
    showStyle(style, null);
    onChange({ styleOverrides: rest });
  };

  const full = customStyles.length >= MAX_SAVED_STYLES;
  const label = saved?.name ?? words.options[builtIn ?? 'classic'];

  return (
    <div className="cp-styles">
      <div className="cp-styles__grid" role="radiogroup" aria-label={words.title}>
        {BUILT_IN.map((style) => (
          <button key={style} type="button" role="radio" aria-checked={windowStyle === style} className="cp-style-option" title={styleOverrides[style] ? `${words.options[style]} · ${words.edited}` : undefined} onClick={() => { showStyle(style, styleOverrides[style] ?? null); onChange({ windowStyle: style }); }}>
            <Preview builtIn={style} colors={styleOverrides[style]} />
            <span className="cp-style-option__name">
              {words.options[style]}
              {styleOverrides[style] && <span className="cp-style-option__edited" title={words.edited} />}
            </span>
          </button>
        ))}
        {customStyles.map((style) => (
          <button key={style.id} type="button" role="radio" aria-checked={saved?.id === style.id} className="cp-style-option" onClick={() => { showStyle('custom', style.colors); onChange({ windowStyle: 'custom', customStyleId: style.id }); }}>
            <Preview colors={style.colors} />
            <span className="cp-style-option__name">{style.name}</span>
          </button>
        ))}
        <button type="button" className="cp-style-option" data-new="true" disabled={full} title={full ? words.full : words.newHint} onClick={() => create(colors, words.newName)}>
          <span className="cp-style-preview" data-empty="true"><PlusIcon /></span>
          <span className="cp-style-option__name">{words.new}</span>
        </button>
      </div>
      <div className="cp-style-editor">
        <div className="cp-style-editor__head">
          {saved ? (
            <input
              type="text" aria-label={words.name} value={name} maxLength={MAX_STYLE_NAME}
              onChange={(e) => { setName(e.target.value); const next = styleName(e.target.value); if (next) replace({ ...saved, name: next }); }}
              onBlur={() => setName(saved.name)}
            />
          ) : (
            <span className="cp-style-editor__name">
              {label}
              {override && <span className="cp-style-editor__badge">{words.edited}</span>}
            </span>
          )}
          {builtIn && override && (
            <button type="button" className="cp-button" data-size="small" onClick={() => reset(builtIn)}><ResetIcon />{words.reset}</button>
          )}
          <button type="button" className="cp-icon-button" aria-label={words.duplicate} title={words.duplicate} disabled={full} onClick={() => create(colors, words.copyOf(label))}><DuplicateIcon /></button>
          {saved && <button type="button" className="cp-icon-button" aria-label={words.remove} title={words.remove} onClick={() => remove(saved)}><RemoveIcon /></button>}
        </div>
        <div className="cp-style-editor__colors">
          {CUSTOM_STYLE_KEYS.map((key) => (
            <label key={key} className="cp-style-swatch">
              <input type="color" value={colors[key]} onChange={(e) => recolor(key, e.target.value)} />
              <span className="cp-style-swatch__text">
                <span>{words.colors[key]}</span>
                <code>{colors[key]}</code>
              </span>
            </label>
          ))}
        </div>
      </div>
    </div>
  );
}
