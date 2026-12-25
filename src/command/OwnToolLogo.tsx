import { useRef, useState } from 'react';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { logoPicture } from '../lib/logo-picture.ts';
import { useSessions } from '../state/sessions.ts';
import { CloseIcon, PencilIcon } from './Icons.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { useCanSet } from './useCan.ts';

export function OwnToolLogo({ name, logo, local }: { name: string; logo: string | null; local: boolean }) {
  const changes = useCanSet('toolLogos');
  const input = useRef<HTMLInputElement>(null);
  const [unreadable, setUnreadable] = useState(false);
  const words = t.addons.panel.logo;
  const shown = <ToolLogo logo={logo} local={local} size="large" />;
  if (!changes) return shown;
  const keep = (picture: string | null) => {
    const { preferences, setPreferences } = useSessions.getState();
    const { [name]: _was, ...others } = preferences.toolLogos ?? {};
    setPreferences({ toolLogos: picture ? { ...others, [name]: picture } : others });
  };
  const pick = async (file: File | undefined) => {
    if (!file) return;
    const picture = await logoPicture(file);
    setUnreadable(!picture);
    if (picture) keep(picture);
  };
  return (
    <>
      <span className="cp-own-logo">
        <button type="button" className="cp-own-logo__change" aria-label={words.change} onClick={() => input.current?.click()}>
          {shown}
          <span className="cp-own-logo__veil" aria-hidden="true"><PencilIcon /></span>
        </button>
        {logo && (
          <Tooltip text={words.reset}>
            <button type="button" className="cp-own-logo__remove" aria-label={words.reset} onClick={() => keep(null)}><CloseIcon /></button>
          </Tooltip>
        )}
        <input ref={input} type="file" accept="image/*" hidden onChange={(event) => { void pick(event.target.files?.[0]); event.target.value = ''; }} />
      </span>
      {unreadable && <p className="cp-tool-panel__problem" role="alert">{words.unreadable}</p>}
    </>
  );
}
