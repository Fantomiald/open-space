// Settings > General on a linked phone: its own notifications (src/lib/push.ts). The switch shows the real state, the
// browser's subscription and the server's together, and only where they can work: blocked by the browser or not
// supported here (an iPhone's Safari tab, before the app is installed), the row says why instead.
import { useEffect, useState } from 'react';
import type { ClientMessage } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { pushState, turnPushOff, turnPushOn, type PushState } from '../lib/push.ts';
import { useSessions } from '../state/sessions.ts';
import { BellIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';

/** How long the server has to confirm a change before the row says it did not work. */
const CONFIRM_MS = 8000;

const send = (message: ClientMessage) => useSessions.getState().send(message);

export function PushPhoneRow({ id, flash }: { id: string; flash: boolean }) {
  const push = useSessions((s) => s.push);
  const on = push?.on ?? false;
  const [state, setState] = useState<PushState | null>(null);
  // the change asked, until the server's word comes back
  const [pending, setPending] = useState<'on' | 'off' | null>(null);
  const [failed, setFailed] = useState(false);
  const words = t.settings.prefs.rows.pushPhone;

  useEffect(() => {
    let live = true;
    void pushState(on).then((next) => { if (live) { setState(next); setPending(null); } });
    return () => { live = false; };
  }, [on]);
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => { setPending(null); setFailed(true); }, CONFIRM_MS);
    return () => clearTimeout(timer);
  }, [pending]);

  const toggle = async (wanted: boolean) => {
    if (!push || pending) return;
    setFailed(false);
    setPending(wanted ? 'on' : 'off');
    try {
      if (wanted) {
        const result = await turnPushOn(push.key, send);
        // a subscription the server held already was replaced: still on, nothing more will come
        if (result !== 'on' || on) { setPending(null); setState(result); }
      } else {
        await turnPushOff(send);
        if (!on) { setPending(null); setState('off'); }
      }
    } catch {
      setPending(null);
      setFailed(true);
    }
  };

  const shown = state ?? 'off';
  const usable = shown === 'on' || shown === 'off';
  const status = failed ? words.states.failed : words.states[shown];
  return (
    <Row id={id} flash={flash} icon={<BellIcon muted={shown !== 'on'} />} title={words.title} hint={words.hint} extra={state && <span className="cp-prefs__row-hint" role="status">{status}</span>}>
      {state && usable ? <Switch checked={pending ? pending === 'on' : shown === 'on'} onChange={(wanted) => { void toggle(wanted); }} label={words.title} /> : null}
    </Row>
  );
}
