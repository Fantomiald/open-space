import { useEffect, useRef } from 'react';
import { bannerModOf, type ModInfo } from '../../shared/mods.ts';
import { BANNERS, type Banner } from '../../shared/app-preferences.ts';
import { t } from '../i18n/index.ts';
import { formatElapsed } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { type Making, makingOf } from '../state/mod-making.ts';
import { STUDIO_ASK, useSessions } from '../state/sessions.ts';
import { Fibre } from './Fibre.tsx';
import { PencilIcon, PlusIcon } from './Icons.tsx';
import { PictureField } from './PictureField.tsx';
import { useCan } from './useCan.ts';
import { useModPage } from './useModPage.tsx';
import { createAquarium } from './aquarium.ts';
import { daylight } from './daylight.ts';
import { createScene, fit, show } from './scenes/paint.ts';

const SHOWN_WIDTH = 320;
const WARM_UP = 48;
const NOON = { hour: 11, month: 4 };

function Thumbnail({ banner }: { banner: Banner }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const shown = canvas.current!;
    if (banner === 'aquarium') {
      const tank = createAquarium(shown, 19, 7);
      tank.setLight(daylight(13));
      tank.setWidth(SHOWN_WIDTH);
      tank.frame(0, 0);
      return;
    }
    const scene = createScene(banner);
    scene.setMoment(NOON);
    fit(shown, scene, SHOWN_WIDTH);
    for (let at = 0; at < WARM_UP; at++) scene.frame(1 / 24);
    show(shown, scene);
  }, [banner]);
  return <span className="cp-banner-thumb"><canvas ref={canvas} /></span>;
}

function ModThumbnail({ mod }: { mod: ModInfo }) {
  const { page } = useModPage(mod, false, true);
  return <span className="cp-banner-thumb" data-live inert>{page}</span>;
}

const studio = (at: string) => useSessions.getState().openBannerStudio(at);

function MakingTile({ mod, making }: { mod: ModInfo; making: Making }) {
  const now = useNow(1000);
  const words = t.settings.bannerStudio;
  const working = making.state === 'working';
  return (
    <button type="button" className="cp-banner-option" data-making title={mod.making?.request} onClick={() => studio(mod.id)}>
      <span className="cp-banner-thumb"><PictureField seed={5} drawing={working} />{working && <Fibre />}</span>
      <span className="cp-banner-option__name">{working ? <>{words.making} <time>{formatElapsed(Math.max(0, now - (mod.making?.at ?? now)))}</time></> : making.state === 'asking' ? words.waiting : t.addons.mods.unfinished}</span>
    </button>
  );
}

export function BannerPicker({ chosen, mod, onChange }: { chosen: Banner; mod?: string; onChange: (change: { banner?: Banner; bannerMod?: string }) => void }) {
  const { groups, rows } = t.settings.prefs;
  const mods = useSessions((s) => s.mods);
  const sessions = useSessions((s) => s.sessions);
  const creates = useCan('createMod'), changes = useCan('changeMod');
  const words = t.settings.bannerStudio;
  const shown = bannerModOf(mods, mod);
  const making = (mods ?? []).flatMap((each) => { const found = each.banner ? makingOf(each, Object.values(sessions), Date.now()) : null; return found ? [{ mod: each, making: found }] : []; });
  return (
    <div className="cp-banner-picker" role="radiogroup" aria-label={groups.banner}>
      {BANNERS.map((banner) => (
        <button key={banner} type="button" role="radio" aria-checked={!shown && banner === chosen} className="cp-banner-option" onClick={() => onChange({ banner, ...(mod ? { bannerMod: '' } : {}) })}>
          <Thumbnail banner={banner} />
          <span className="cp-banner-option__name">{rows.aquarium.options[banner]}</span>
        </button>
      ))}
      {mods?.filter((each) => each === shown || (each.banner && !each.draft)).map((each) => (
        <div key={`mod-${each.id}`} className="cp-own-banner" data-own={changes || undefined}>
          <button type="button" role="radio" aria-checked={each === shown} className="cp-banner-option" onClick={() => onChange({ bannerMod: each.id })}>
            <ModThumbnail mod={each} />
            <span className="cp-banner-option__name">{each.name}</span>
          </button>
          {changes && <button type="button" className="cp-icon-button cp-tile__action" data-size="small" aria-label={words.edit(each.name)} title={words.editShort} onClick={() => studio(each.id)}><PencilIcon /></button>}
        </div>
      ))}
      {making.map((each) => <MakingTile key={`making-${each.mod.id}`} {...each} />)}
      {creates && (
        <button type="button" className="cp-banner-option" data-new onClick={() => studio(STUDIO_ASK)}>
          <span className="cp-banner-thumb"><PlusIcon /></span>
          <span className="cp-banner-option__name">{words.create}</span>
        </button>
      )}
    </div>
  );
}
