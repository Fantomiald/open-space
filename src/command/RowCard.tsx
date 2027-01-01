import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FocusEvent, type PointerEvent } from 'react';
import { createPortal } from 'react-dom';
import { formatAge } from '../lib/format.ts';
import { switchDelay } from '../state/ask-card.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';
import { SessionPin } from './SessionFace.tsx';

const OPEN_MS = 300;
const CLOSE_MS = 160;
const EDGE = 12;
const GAP = 8;

export function useRowCard() {
  const [card, setCard] = useState<{ id: string; row: DOMRect } | null>(null);
  const timer = useRef<number | undefined>(undefined);
  const held = useRef(false);
  const enteredAt = useRef(0);
  const hold = useCallback(() => window.clearTimeout(timer.current), []);
  const later = useCallback((action: () => void, delay: number) => { hold(); timer.current = window.setTimeout(action, delay); }, [hold]);
  const drop = useCallback(() => { held.current = false; hold(); setCard(null); }, [hold]);
  const leave = useCallback(() => { if (!held.current) later(() => setCard(null), CLOSE_MS); }, [later]);
  const keep = useCallback(() => { held.current = true; }, []);
  useEffect(() => hold, [hold]);
  const over = (id: string | undefined) => (id || card ? {
    onPointerEnter: (event: PointerEvent<HTMLElement>) => {
      if (event.pointerType === 'touch' || held.current) return;
      const row = event.currentTarget.getBoundingClientRect();
      const delay = card ? switchDelay(enteredAt.current, event.clientX) : OPEN_MS;
      enteredAt.current = event.clientX;
      later(() => setCard(id ? { id, row } : null), delay);
    },
    onPointerLeave: leave,
    onFocus: (event: FocusEvent<HTMLElement>) => {
      if (!id || held.current || !event.target.matches(':focus-visible')) return;
      hold();
      setCard({ id, row: event.currentTarget.getBoundingClientRect() });
    },
    onBlur: leave,
  } : {});
  return { card, over, hold, leave, keep, drop };
}

export function RowCard({ card, hold, leave, keep, drop }: { card: { id: string; row: DOMRect }; hold: () => void; leave: () => void; keep: () => void; drop: () => void }) {
  const session = useSessions((s) => s.sessions[card.id]);
  const prompt = session?.permissions[0];
  const box = useRef<HTMLDivElement>(null);
  const shown = !!prompt && !prompt.secrets;

  useLayoutEffect(() => {
    const element = box.current;
    if (!element) return;
    if (!element.matches(':popover-open')) element.showPopover();
    const place = () => {
      element.style.left = `${Math.min(card.row.right + GAP, innerWidth - element.offsetWidth - EDGE)}px`;
      element.style.top = `${Math.max(EDGE, Math.min(card.row.top, innerHeight - element.offsetHeight - EDGE))}px`;
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(element);
    return () => observer.disconnect();
  }, [card, shown]);

  useEffect(() => {
    if (!shown) { drop(); return; }
    const inside = (event: Event) => event.target instanceof Node && !!box.current?.contains(event.target);
    const onKey = (event: KeyboardEvent) => { if (event.key === 'Escape' && !box.current?.querySelector('.cp-dictation__capsule')) { event.stopPropagation(); drop(); } };
    const onOther = (event: Event) => { if (!inside(event)) drop(); };
    const onScroll = (event: Event) => { if (event.target instanceof Element && event.target.matches('.cp-list__body')) leave(); };
    addEventListener('keydown', onKey, true);
    addEventListener('pointerdown', onOther, true);
    addEventListener('scroll', onScroll, true);
    return () => { removeEventListener('keydown', onKey, true); removeEventListener('pointerdown', onOther, true); removeEventListener('scroll', onScroll, true); };
  }, [shown, drop, leave]);

  if (!session || !prompt || !shown) return null;
  return createPortal(
    <div ref={box} popover="manual" className="cp-ask" onPointerEnter={hold} onPointerLeave={leave} onPointerDown={keep} onFocus={hold} onContextMenu={(event) => event.stopPropagation()}>
      <header className="cp-ask__who"><SessionPin session={session} /><span>{displayName(session)}</span><time>{formatAge(Date.now() - session.stateSince)}</time></header>
      {prompt.questions && <QuestionPrompt key={prompt.requestId} inCard sessionId={session.id} prompt={prompt} />}
      {!prompt.questions && <PermissionPrompt key={prompt.requestId} inCard sessionId={session.id} prompt={prompt} more={session.permissions.length - 1} />}
    </div>,
    document.querySelector('.cp-app') ?? document.body,
  );
}
