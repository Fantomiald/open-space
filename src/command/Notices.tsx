import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { displayName, attentionQueue } from '../state/queue.ts';
import { onPhoneAddress } from '../net/connection.ts';
import { useSessions } from '../state/sessions.ts';
import { notHidden } from '../state/teams.ts';

export function Notices() {
  const toasts = useSessions((s) => s.toasts);
  const dismiss = useSessions((s) => s.dismissToast);
  return (
    <div className="cp-notices">
      <div className="cp-notices__stack">
        <ConnectionNotice />
        <div className="cp-notices__toasts" role="status" aria-live="polite">
          {toasts.map((toast) => <button key={toast.id} type="button" className="cp-notice" data-tone={toast.kind === 'info' ? 'neutral' : toast.kind} onClick={() => dismiss(toast.id)}>{toast.text}</button>)}
        </div>
      </div>
    </div>
  );
}

function ConnectionNotice() {
  const connection = useSessions((s) => s.connection);
  const claude = useSessions((s) => s.claude);
  if (connection === 'live') {
    return claude && !claude.found ? <Notice tone="error" text={t.common.notices.claudeMissing}/> : null;
  }
  // opened through Tailscale (the phone): the authorisation link is in the computer's settings, not in a terminal, and
  // a server out of reach may as well be a computer asleep or a Tailscale signed out as an Open Space stopped
  const phone = onPhoneAddress();
  const notice = phone && connection === 'unpaired' ? 'unpairedPhone' : phone && connection === 'stopped' ? 'unreachablePhone' : connection;
  return <Notice tone={connection === 'connecting' ? 'work' : 'error'} text={t.common.notices[notice]}/>;
}

function Notice({ tone, text }: { tone: 'work' | 'error'; text: string }) {
  return <p className="cp-notice" data-tone={tone} role="status">{text}</p>;
}

/** Screen-reader announcement when a session starts waiting for the user. */
export function AttentionAnnouncer() {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const [message, setMessage] = useState('');
  const known = useRef<Set<string> | null>(null);
  useEffect(() => {
    const queue = attentionQueue(Object.values(sessions).filter(notHidden), seen);
    const ids = new Set(queue.map((item) => item.session.id));
    if (known.current) {
      const added = queue.filter((item) => !known.current!.has(item.session.id));
      if (added.length) setMessage(added.map((item) => t.common.notices.waitingForYou(displayName(item.session))).join('. '));
    }
    known.current = ids;
  }, [sessions, seen]);
  return <div className="cp-sr-only" aria-live="polite">{message}</div>;
}
