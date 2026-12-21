import { useEffect, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { putBack } from '../net/out.ts';
import type { OutTarget } from '../state/out.ts';
import { CloseIcon, PinIcon, PutBackIcon, UnpinIcon } from './Icons.tsx';

/**
 * The buttons of a window taken out of Open Space: kept over the other apps or not (the Mac app's windows only), back
 * into Open Space, closed. `outlined` for a session's head, small for the title bar of a mod or a browser.
 */
export function useKeepOnTop(): { onTop: boolean | null; toggle: () => void } {
  const desktop = window.openSpaceDesktop;
  const [onTop, setOnTop] = useState<boolean | null>(null);
  useEffect(() => { void desktop?.keepOnTop().then(setOnTop); }, [desktop]);
  return { onTop, toggle: () => { void desktop?.keepOnTop(!onTop).then(setOnTop); } };
}

export function OutControls({ target, variant }: { target: OutTarget; variant: 'outlined' | 'small' }) {
  const words = t.common.out;
  const { onTop, toggle } = useKeepOnTop();
  const look = variant === 'outlined' ? { 'data-variant': 'outlined' } : { 'data-size': 'small' };
  return (
    <>
      {onTop !== null && (
        <Tooltip text={onTop ? words.unpin : words.pin}>
          <button
            type="button" className="cp-icon-button" {...look} aria-pressed={onTop} aria-label={words.pin}
            onClick={toggle}
          >{onTop ? <PinIcon /> : <UnpinIcon />}</button>
        </Tooltip>
      )}
      <Tooltip text={words.putBack}>
        <button type="button" className="cp-icon-button" {...look} aria-label={words.putBack} onClick={() => putBack(target)}><PutBackIcon /></button>
      </Tooltip>
      <Tooltip text={words.close}>
        <button type="button" className="cp-icon-button" {...look} aria-label={words.close} onClick={() => window.close()}><CloseIcon /></button>
      </Tooltip>
    </>
  );
}
