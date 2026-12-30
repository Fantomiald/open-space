import { type CSSProperties, useEffect, useState } from 'react';
import type { Preferences } from '../../shared/protocol.ts';
import { FIRST_OPACITY, isBuiltInWallpaper, MAX_WALLPAPERS, WALLPAPERS, WALLPAPER_VERSIONS, wallpaperPath } from '../../shared/wallpapers.ts';
import { t } from '../i18n/index.ts';
import { isLight, themeOf } from '../design/themes.ts';
import { lookOf, sendWallpaper, useWallpaper } from '../state/wallpaper.ts';
import { PlusIcon } from './Icons.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { SureButton } from './Sure.tsx';

interface Props { draft: Preferences; change: (changes: Partial<Preferences>) => void; flash?: boolean }

export function useWallpaperPreview(draft: Preferences) {
  const { id, version, opacity } = lookOf(draft);
  useEffect(() => useWallpaper.setState({ tried: { id, version, opacity } }), [id, version, opacity]);
}

const isDarkStyle = ({ windowStyle, customStyles, customStyleId, styleOverrides }: Preferences) =>
  !isLight(themeOf(windowStyle, (windowStyle === 'custom' ? customStyles?.find((style) => style.id === customStyleId)?.colors : styleOverrides?.[windowStyle]) ?? null));

export function WallpaperRow({ draft, change, flash }: Props) {
  const words = t.settings.prefs.rows.wallpaper;
  const [over, setOver] = useState(false), [failed, setFailed] = useState(false), [sending, setSending] = useState(false);
  const { id: chosen, version, opacity } = lookOf(draft), own = draft.wallpapers ?? [], dark = isDarkStyle(draft);
  const choose = (id: string) => ({ wallpaper: id, ...(id && opacity === 100 ? { panelOpacity: FIRST_OPACITY } : {}) });
  const add = async (file: File | undefined) => {
    setOver(false);
    if (!file || sending) return;
    setSending(true);
    const added = await sendWallpaper(file);
    setSending(false);
    setFailed(!added);
    if (added) change({ wallpapers: [...own.filter((each) => each.id !== added.id), added], ...choose(added.id) });
  };
  const remove = (id: string) => change({ wallpapers: own.filter((each) => each.id !== id), ...(chosen === id ? { wallpaper: '' } : {}) });
  const offered = [...WALLPAPERS.map((id) => ({ id: id as string, name: words.names[id] })), ...own];
  return (
    <Row id="wallpaper" flash={flash} wide icon={null} title={words.title} hint={words.hint} below={failed && <p className="cp-trigger__error" role="alert">{words.unreadable}</p>}>
      <div className="cp-walls" role="radiogroup" aria-label={words.title} data-over={over || undefined} onDragOver={(e) => { e.preventDefault(); setOver(true); }} onDragLeave={() => setOver(false)} onDrop={(e) => { e.preventDefault(); void add(e.dataTransfer.files[0]); }}>
        <button type="button" role="radio" aria-checked={!chosen} className="cp-style-option" onClick={() => change(choose(''))}>
          <span className="cp-style-preview cp-wall" data-none="true" />
          <span className="cp-style-option__name">{words.none}</span>
        </button>
        {offered.map(({ id, name }) => (
          <div key={id} className="cp-wall-option" data-own={isBuiltInWallpaper(id) ? undefined : true}>
            <button type="button" role="radio" aria-checked={chosen === id} className="cp-style-option" onClick={() => change(choose(id))}>
              <span className="cp-style-preview cp-wall" style={{ backgroundImage: `url("${wallpaperPath(id, version, dark, true)}")` }} />
              <span className="cp-style-option__name"><span>{name || words.yours}</span></span>
            </button>
            {!isBuiltInWallpaper(id) && <SureButton bare small className="cp-tile__action" label={words.remove(name || words.yours)} ask={{ title: t.common.sure.remove(name || words.yours), said: t.common.sure.picture, yes: t.common.sure.removeYes, act: () => remove(id) }} />}
          </div>
        ))}
        {own.length < MAX_WALLPAPERS && (
          <label className="cp-style-option cp-wall-add" title={words.addHint} aria-busy={sending || undefined}>
            <span className="cp-style-preview" data-empty="true"><PlusIcon /></span>
            <span className="cp-style-option__name">{sending ? words.sending : words.add}</span>
            <input type="file" accept="image/png,image/jpeg,image/webp" aria-label={words.addHint} disabled={sending} onChange={(e) => { void add(e.target.files?.[0]); e.target.value = ''; }} />
          </label>
        )}
      </div>
    </Row>
  );
}

export function WallpaperVersionRow({ draft, change, flash }: Props) {
  const words = t.settings.prefs.rows.wallpaperVersion, { id, version } = lookOf(draft);
  if (!isBuiltInWallpaper(id)) return null;
  return (
    <Row id="wallpaperVersion" flash={flash} icon={null} title={words.title} hint={words.hint}>
      <Choice labelledBy="setting-wallpaperVersion-title" value={version} options={WALLPAPER_VERSIONS.map((each) => [each, words.options[each]] as const)} onChange={(wallpaperVersion) => change({ wallpaperVersion })} />
    </Row>
  );
}

export function PanelOpacityRow({ draft, change, flash }: Props) {
  const words = t.settings.prefs.rows.panelOpacity, { id, opacity } = lookOf(draft);
  return (
    <Row id="panelOpacity" flash={flash} icon={null} title={words.title} hint={id ? words.hintOver : words.hint}>
      <span className="cp-opacity" style={{ '--at': opacity / 100 } as CSSProperties}>
        <input type="range" min={0} max={100} step={1} value={opacity} aria-labelledby="setting-panelOpacity-title" aria-valuetext={words.percent(opacity)} onChange={(e) => change({ panelOpacity: Number(e.target.value) })} />
        <output>{words.percent(opacity)}</output>
      </span>
    </Row>
  );
}
