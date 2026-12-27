import { useEffect, useRef } from 'react';
import { BANNERS, type Banner } from '../../shared/app-preferences.ts';
import { t } from '../i18n/index.ts';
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

export function BannerPicker({ chosen, onChange }: { chosen: Banner; onChange: (banner: Banner) => void }) {
  const { groups, rows } = t.settings.prefs;
  return (
    <div className="cp-banner-picker" role="radiogroup" aria-label={groups.banner}>
      {BANNERS.map((banner) => (
        <button key={banner} type="button" role="radio" aria-checked={banner === chosen} className="cp-banner-option" onClick={() => onChange(banner)}>
          <Thumbnail banner={banner} />
          <span className="cp-banner-option__name">{rows.aquarium.options[banner]}</span>
        </button>
      ))}
    </div>
  );
}
