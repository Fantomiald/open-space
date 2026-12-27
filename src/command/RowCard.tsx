import { useCallback, useEffect, useLayoutEffect, useRef, useState, type FocusEvent, type PointerEvent } from 'react';
import { createPortal } from 'react-dom';
import { switchDelay } from '../state/ask-card.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { MAX_TEAM_TASK } from '../../shared/teams.ts';
import { t } from '../i18n/index.ts';
import { runDraft } from '../state/drafts.ts';
import { lastSaid } from '../state/last-said.ts';
import { attentionKind, displayName } from '../state/queue.ts';
import { SendUpIcon, CheckIcon } from './Icons.tsx';
import { Prose } from './Prose.tsx';
import { ResultCard } from './ResultCard.tsx';
import { peopleOf } from './TeamSalon.tsx';
import { useDraft } from './useDraft.ts';
import { useSessions } from '../state/sessions.ts';
import { PermissionPrompt } from './PermissionPrompt.tsx';
import { QuestionPrompt } from './QuestionPrompt.tsx';

const OPEN_MS = 180;
const PREVIEW_MS = 380;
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
  const over = (id: string | undefined, asks = false) => (id || card ? {
    onPointerEnter: (event: PointerEvent<HTMLElement>) => {
      if (event.pointerType === 'touch' || held.current) return;
      const row = event.currentTarget.getBoundingClientRect();
      const delay = card ? switchDelay(enteredAt.current, event.clientX) : asks ? OPEN_MS : PREVIEW_MS;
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

export function RowCard({ card, hold, leave, keep, drop, onOpen }: { card: { id: string; row: DOMRect }; onOpen: () => void; hold: () => void; leave: () => void; keep: () => void; drop: () => void }) {
  const session = useSessions((s) => s.sessions[card.id]);
  const prompt = session?.permissions[0];
  const box = useRef<HTMLDivElement>(null);
  const shown = !!session && !prompt?.secrets;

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

  if (!shown) return null;
  return createPortal(
    <div ref={box} popover="manual" className="cp-ask" data-reads={!prompt || undefined} onPointerEnter={hold} onPointerLeave={leave} onPointerDown={keep} onFocus={hold} onContextMenu={(event) => event.stopPropagation()}>
      {prompt && session.team && <p className="cp-ask__who">{displayName(session)}</p>}
      {prompt?.questions && <QuestionPrompt key={prompt.requestId} inCard sessionId={session.id} prompt={prompt} />}
      {prompt && !prompt.questions && <PermissionPrompt key={prompt.requestId} sessionId={session.id} prompt={prompt} />}
      {!prompt && <SessionPreview session={session} onOpen={onOpen} onRead={drop} />}
    </div>,
    document.querySelector('.cp-app') ?? document.body,
  );
}

function SessionPreview({ session, onOpen, onRead }: { session: SessionInfo; onOpen: () => void; onRead: () => void }) {
  const run = useSessions((s) => (session.team ? s.teams.runs.find((each) => each.id === session.team?.runId) : undefined));
  const log = useSessions((s) => s.logs[session.id]);
  const unread = useSessions((s) => attentionKind(session, s.seen) !== null);
  useEffect(() => { if (!run) useSessions.getState().follow(session.id); }, [run, session.id]);
  const post = run?.feed?.findLast((each) => each.text && (each.kind === 'say' || each.kind === 'message'));
  const said = lastSaid(log ?? []);
  const text = post?.text ?? said.text ?? session.lastMessage;
  const who = post && run ? peopleOf(run, undefined).find((person) => person.id === post.from)?.name : undefined;
  return (
    <>
      {who && <p className="cp-ask__who">{who}</p>}
      <div className="cp-ask__read">
        <Prose className="cp-feed__text" text={text} />
        {!run && said.card?.result && <ResultCard files={said.card.files} result={said.card.result} sessionId={session.id} onView={onOpen} />}
      </div>
      {!run?.ended && <QuickReply key={session.id} session={session} runId={run?.id} unread={unread && !run} onDone={onRead} />}
    </>
  );
}

function QuickReply({ session, runId, unread, onDone }: { session: SessionInfo; runId?: string; unread: boolean; onDone: () => void }) {
  const words = t.session.list;
  const { text, setText } = useDraft(runId ? runDraft(runId) : session.id);
  const typed = text.trim();
  const mode = typed ? 'send' : unread ? 'read' : 'idle';
  const submit = () => {
    const { send, sendText, markSeen } = useSessions.getState();
    if (!typed) {
      if (unread) { markSeen(session.id, true); onDone(); }
      return;
    }
    if (runId && typed.length > MAX_TEAM_TASK) return;
    if (!(runId ? send({ t: 'teamSay', runId, text: typed }) : sendText(session.id, typed))) return;
    setText('');
    onDone();
  };
  return (
    <form className="cp-reply" onSubmit={(event) => { event.preventDefault(); submit(); }}>
      <textarea
        rows={1} value={text} placeholder={words.reply} aria-label={words.replyTo(displayName(session))} onChange={(event) => setText(event.target.value)}
        onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) { event.preventDefault(); if (typed) submit(); } }}
      />
      <button type="submit" className="cp-reply__go" data-mode={mode} disabled={mode === 'idle'} aria-label={mode === 'read' ? words.markRead : words.sendReply}>
        <span className="cp-reply__icons"><CheckIcon /><SendUpIcon /></span>
        <span className="cp-reply__seen" aria-hidden="true">{words.seen}</span>
      </button>
    </form>
  );
}
