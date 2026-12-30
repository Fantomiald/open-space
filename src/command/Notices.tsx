import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { agentClis, agentOn } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { displayName, attentionQueue } from '../state/queue.ts';
import { onPhoneAddress } from '../net/connection.ts';
import { useSessions } from '../state/sessions.ts';
import { useUnsent } from '../state/unsent.ts';
import { notHidden } from '../state/teams.ts';
import { agentDefault } from '../state/agent-accounts.ts';
import { agentName } from '../state/agent-name.ts';

export function Notices() {
  const toasts = useSessions((s) => s.toasts);
  const dismiss = useSessions((s) => s.dismissToast);
  const said = useSaid();
  const stack = useRef<HTMLDivElement>(null);
  const selectedId = useSessions((s) => s.selectedId);
  const settingsOpen = useSessions((s) => s.settingsOpen);
  // biome-ignore lint/correctness/useExhaustiveDependencies: measured again when what stands above the toasts changes
  useLayoutEffect(() => {
    const floats = stack.current?.querySelector(':scope > .cp-notice')?.getClientRects().length;
    const bottom = floats ? undefined : bandBottom();
    stack.current?.style.setProperty('top', bottom === undefined ? '' : `calc(${bottom}px + var(--space-2))`);
  }, [toasts, said?.text, selectedId, settingsOpen]);
  return (
    <div className="cp-notices">
      <div className="cp-notices__stack" ref={stack}>
        {said && <Notice {...said} />}
        <div className="cp-notices__toasts" role="status" aria-live="polite">
          {toasts.map((toast) => <button key={toast.id} type="button" className="cp-notice" data-tone={toast.kind === 'info' ? 'neutral' : toast.kind} onClick={() => dismiss(toast.id)}>{toast.text}</button>)}
        </div>
      </div>
    </div>
  );
}

interface Said { tone: 'work' | 'error'; text: string }

const bandBottom = () => {
  const shown = [...document.querySelectorAll<HTMLElement>('.cp-notice-band[data-open]')].findLast((band) => band.getClientRects().length);
  return shown && Math.max(0, shown.getBoundingClientRect().top + shown.firstElementChild!.scrollHeight);
};

export function NoticeBand() {
  const said = useSaid();
  const [last, setLast] = useState(said);
  if (said && said.text !== last?.text) setLast(said);
  const shown = said ?? last;
  return (
    <div className="cp-notice-band" data-open={!!said || undefined} aria-hidden={!said}>
      <div>{shown && <Notice {...shown} />}</div>
    </div>
  );
}

function useSaid(): Said | null {
  const connection = useSessions((s) => s.connection);
  const waiting = useUnsent((s) => s.messages.filter((message) => message.state === 'waiting').length);
  const claude = useSessions((s) => s.claude);
  const workerStatus = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const onboarded = useSessions((s) => s.onboarded);
  if (connection === 'live') {
    if (!claude || claude.found || !onboarded || agentDefault(preferences, workerStatus)) return null;
    const ready = agentClis(preferences).filter((cli) => workerStatus[cli] === 'ready' && agentOn(cli, preferences)).map((cli) => agentName(cli, preferences));
    return ready.length ? { tone: 'work', text: t.common.notices.claudeMissingAgents(ready.join(', ')) } : { tone: 'error', text: t.common.notices.claudeMissing };
  }
  // opened through Tailscale (the phone): the authorisation link is in the computer's settings, not in a terminal, and
  // a server out of reach may as well be a computer asleep or a Tailscale signed out as a Snowkite stopped
  const phone = onPhoneAddress();
  const notice = phone && connection === 'unpaired' ? 'unpairedPhone' : phone && connection === 'stopped' ? 'unreachablePhone' : connection;
  return { tone: connection === 'connecting' ? 'work' : 'error', text: waiting ? `${t.common.notices[notice]} ${t.common.notices.leavesOnReturn(waiting)}` : t.common.notices[notice] };
}

function Notice({ tone, text }: Said) {
  return <p className="cp-notice" data-tone={tone} role="status">{text}</p>;
}

/** Screen-reader announcement when a session starts waiting for the user, or comes up by itself after an answer. */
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
  const wentOnTo = useSessions((s) => s.wentOnTo);
  useEffect(() => {
    const next = wentOnTo && useSessions.getState().sessions[wentOnTo.sessionId];
    if (next) setMessage(t.common.notices.wentOn(displayName(next)));
  }, [wentOnTo]);
  return <div className="cp-sr-only" aria-live="polite">{message}</div>;
}
