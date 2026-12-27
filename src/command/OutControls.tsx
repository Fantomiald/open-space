import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { putBack } from '../net/out.ts';
import type { OutTarget } from '../state/out.ts';
import { CloseIcon, PutBackIcon } from './Icons.tsx';

/** The buttons of a window taken out of Open Space: back into Open Space, closed. `outlined` for a session's head, small for the title bar of a mod or a browser. */
export function OutControls({ target, variant }: { target: OutTarget; variant: 'outlined' | 'small' }) {
  const words = t.common.out;
  const look = variant === 'outlined' ? { 'data-variant': 'outlined' } : { 'data-size': 'small' };
  return (
    <>
      <Tooltip text={words.putBack}>
        <button type="button" className="cp-icon-button" {...look} aria-label={words.putBack} onClick={() => putBack(target)}><PutBackIcon /></button>
      </Tooltip>
      <Tooltip text={words.close}>
        <button type="button" className="cp-icon-button" {...look} aria-label={words.close} onClick={() => window.close()}><CloseIcon /></button>
      </Tooltip>
    </>
  );
}
