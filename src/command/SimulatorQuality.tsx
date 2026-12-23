import { useCallback, useRef, useState } from 'react';
import { PICTURE_QUALITIES } from '../../shared/simulator.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { playsLive } from '../lib/live-video.ts';
import { usePictureQuality } from '../state/picture-quality.ts';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon, GaugeIcon } from './Icons.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

/** On a linked phone only: how good the picture is, against how much it weighs. */
export function QualityButton() {
  const words = t.session.simulator.quality;
  const linked = useSessions((s) => !!s.device);
  const { quality, late, choose } = usePictureQuality();
  const behind = quality === 'auto' && late;
  const label = `${words.title}: ${words.names[quality]}${behind ? `, ${words.late.toLowerCase()}` : ''}`;
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => {
    if (menu.current?.contains(document.activeElement)) button.current?.focus();
    setOpen(false);
  }, []);
  useDismiss(open, box, close);
  useMenuBelow(open, button, menu);
  if (!linked || !playsLive) return null;
  return (
    <div ref={box} className="cp-sim__more">
      <Tooltip text={label}><button ref={button} type="button" className="cp-icon-button" data-size="small" aria-haspopup="menu" aria-expanded={open} aria-label={label} onClick={() => setOpen(!open)}><GaugeIcon /></button></Tooltip>
      {open && (
        <div ref={menu} className="cp-detail__menu" popover="manual" role="menu" aria-label={words.title}>
          {PICTURE_QUALITIES.map((each) => (
            <button key={each} type="button" role="menuitemradio" aria-checked={each === quality} onClick={() => { choose(each); close(); }}>
              {each === quality ? <CheckIcon /> : <span className="cp-sim__unchecked" />}
              <span className="cp-detail__menu-text">{words.names[each]}<span className="cp-detail__menu-note">{each === 'auto' && behind ? words.late : words.hints[each]}</span></span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
