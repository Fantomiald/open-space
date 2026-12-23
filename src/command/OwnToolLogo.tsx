import { useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { logoPicture } from '../lib/logo-picture.ts';
import { useSessions } from '../state/sessions.ts';
import { useCanSet } from './useCan.ts';

export function OwnToolLogo({ name }: { name: string }) {
  const chosen = useSessions((s) => !!s.preferences.toolLogos && Object.hasOwn(s.preferences.toolLogos, name));
  const changes = useCanSet('toolLogos');
  const input = useRef<HTMLInputElement>(null);
  const [unreadable, setUnreadable] = useState(false);
  const words = t.addons.panel.logo;
  if (!changes) return null;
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
    <div className="cp-own-logo">
      <button type="button" onClick={() => input.current?.click()}>{words.change}</button>
      {chosen && <button type="button" onClick={() => keep(null)}>{words.reset}</button>}
      {unreadable && <span role="alert">{words.unreadable}</span>}
      <input ref={input} type="file" accept="image/*" hidden onChange={(event) => { void pick(event.target.files?.[0]); event.target.value = ''; }} />
    </div>
  );
}
