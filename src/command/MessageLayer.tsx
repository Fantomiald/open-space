import { createContext, type MouseEvent, type ReactNode, type RefObject, use, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ModelChoice, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { isRunning } from '../state/labels.ts';
import { displayName } from '../state/queue.ts';
import { LAUNCHER_DRAFT, readDraft } from '../state/drafts.ts';
import type { FeedItem } from '../state/feed.ts';
import { answerOf, goesBack, pointOf } from '../state/message-points.ts';
import { useQuotes } from '../state/quotes.ts';
import { fileUrl } from '../state/machines.ts';
import { type OwnMessage, useSessions } from '../state/sessions.ts';
import { modelName, retryModels } from '../state/retry-models.ts';
import type { ThreadMessage } from '../state/thread-message.ts';
import { ContextMenu } from './ContextMenu.tsx';
import { CheckIcon, ChevronLeftIcon, ChevronRightIcon, CopyIcon, ForkIcon, ForwardIcon, MoreIcon, PlusIcon, RefreshIcon, UndoIcon } from './Icons.tsx';
import { RewindDialog } from './RewindDialog.tsx';
import { SelectionBubble } from './SelectionBubble.tsx';
import { SessionPin } from './SessionFace.tsx';
import { Submenu } from './Submenu.tsx';
import { useCan } from './useCan.ts';

export interface ThreadMessages {
  field: string;
  source: string;
  messageOf: (id: number) => ThreadMessage | null;
  session?: SessionInfo;
  items?: readonly FeedItem[];
  named?: boolean;
}

type Open =
  | { kind: 'message'; message: ThreadMessage }
  | { kind: 'retry' }
  | { kind: 'send'; text: string };
interface Place { at: { x: number; y: number }; keyboard: boolean; anchor: HTMLElement; button?: HTMLElement }

interface Layer { thread: RefObject<ThreadMessages>; open: (what: Open, place: Place) => void }
const LayerContext = createContext<Layer | null>(null);

const DESTINATIONS = 8;
const DOUBLE_PRESS_MS = 500;

const ownMessage = ({ text, images, files }: FeedItem & { kind: 'user' }, sessionId: string): OwnMessage => ({
  text,
  attached: [
    ...images.map((name) => ({ name, url: fileUrl(sessionId, `/attachments/${name}`) })),
    ...files.map(({ id, name }) => ({ name, url: fileUrl(sessionId, `/uploads/${id.split('/').map(encodeURIComponent).join('/')}`) })),
  ],
});

const below = (event: MouseEvent<HTMLElement>): Place => {
  const box = event.currentTarget.getBoundingClientRect();
  return { at: { x: box.left, y: box.bottom + 4 }, keyboard: event.detail === 0, anchor: event.currentTarget.closest('li') ?? event.currentTarget, button: event.currentTarget };
};

const fieldOf = (id: string) => `composer-field-${id}`;
const focusField = (id: string) => requestAnimationFrame(() => document.getElementById(fieldOf(id))?.focus());

function sendTo(target: string, text: string, from: string) {
  useQuotes.getState().quote(target, { text, from });
  const state = useSessions.getState();
  if (target === LAUNCHER_DRAFT) { state.openNewSession({}); return; }
  state.show(target);
  focusField(target);
}

function Destinations({ text, thread, close }: { text: string; thread: ThreadMessages; close: () => void }) {
  const sessions = useSessions((s) => s.sessions);
  const creates = useCan('create');
  const others = Object.values(sessions)
    .filter((session) => session.id !== thread.field && !session.team && !session.trigger && session.state !== 'closed')
    .sort((a, b) => b.stateSince - a.stateSince).slice(0, DESTINATIONS);
  const pick = (target: string) => () => { close(); sendTo(target, text, thread.source); };
  return (
    <>
      {others.map((session) => <button key={session.id} type="button" role="menuitem" onClick={pick(session.id)}><span className="cp-message-menu__pin"><SessionPin session={session} /></span><span className="cp-message-menu__name">{displayName(session)}</span></button>)}
      {others.length > 0 && creates && <hr className="cp-list__menu-line" />}
      {creates && <button type="button" role="menuitem" onClick={pick(LAUNCHER_DRAFT)}><PlusIcon />{t.session.message.newSession}</button>}
    </>
  );
}

function RetryItems({ session, close }: { session: SessionInfo; close: () => void }) {
  const claudeModels = useSessions((s) => s.models);
  const agentModels = useSessions((s) => (session.provider ? s.workerDetails[session.provider]?.models : undefined));
  const models = session.provider ? (agentModels ?? []).map((model): ModelChoice => ({ value: model.id, label: model.name, efforts: [] })) : claudeModels;
  const send = useSessions((s) => s.send);
  const words = t.session.message;
  const current = (session.provider ? session.providerModels?.[session.provider] : session.model) || 'default';
  const retry = (model?: string) => () => { close(); send({ t: 'retry', sessionId: session.id, ...(model === undefined ? {} : { model }) }); };
  const now = models.find((model) => model.value === current);
  const others = retryModels(models, current);
  return (
    <>
      <button type="button" role="menuitem" onClick={retry()}><RefreshIcon />{words.retry}{now && <span className="cp-message-menu__hint">{modelName(now)}</span>}</button>
      {others.length > 0 && <hr className="cp-list__menu-line" />}
      {others.map((model) => <button key={model.value} type="button" role="menuitem" title={model.description} className="cp-message-menu__model" onClick={retry(model.value)}>{words.retryWith(modelName(model))}</button>)}
    </>
  );
}

/** What leaves the thread is shown leaving while the item that does it is under the pointer. */
function fade(root: HTMLElement | null, message: ThreadMessage | null) {
  for (const each of root?.querySelectorAll('[data-leaving]') ?? []) each.removeAttribute('data-leaving');
  if (!root || !message) return;
  let next = root.querySelector(`[data-message="${message.id}"]`)?.nextElementSibling;
  let leaving = message.mine;
  while (next) {
    if (next.matches('[data-kind="user"]')) leaving = true;
    if (leaving) next.setAttribute('data-leaving', '');
    next = next.nextElementSibling;
  }
}

export function MessageLayer({ thread, scroller, children }: { thread: ThreadMessages; scroller: RefObject<HTMLElement | null>; children: ReactNode }) {
  const [menu, setMenu] = useState<(Place & { what: Open; id: number }) | null>(null);
  const [rewinding, setRewinding] = useState<{ before: number; message: OwnMessage | null } | null>(null);
  const forks = useCan('fork'), rewinds = useCan('previewRewind');
  const { session, items } = thread;
  const close = useCallback(() => { fade(scroller.current, null); setMenu(null); }, [scroller]);
  const open = useCallback((what: Open, place: Place) => setMenu((last) => ({ ...place, what, id: (last?.id ?? 0) + 1 })), []);
  const pressed = menu?.button;
  useEffect(() => {
    if (!pressed) return;
    pressed.dataset.menu = 'open';
    return () => { delete pressed.dataset.menu; };
  }, [pressed]);
  const latest = useRef(thread);
  latest.current = thread;
  const layer = useMemo(() => ({ thread: latest, open }), [open]);

  useEffect(() => {
    const root = scroller.current;
    if (!root) return;
    const onMenu = (event: globalThis.MouseEvent) => {
      const target = event.target as Element;
      if (event.defaultPrevented || !window.getSelection()?.isCollapsed || target.closest('a, img, video, iframe, input, textarea')) return;
      const marked = target.closest<HTMLElement>('[data-message]');
      const message = marked && latest.current.messageOf(Number(marked.dataset.message));
      if (!marked || !message?.text) return;
      event.preventDefault();
      open({ kind: 'message', message }, { at: { x: event.clientX, y: event.clientY }, keyboard: event.button !== 2 && !event.ctrlKey, anchor: marked });
    };
    root.addEventListener('contextmenu', onMenu);
    return () => root.removeEventListener('contextmenu', onMenu);
  }, [scroller, open]);

  const back = goesBack(session);
  const lastEscape = useRef(0);
  const idle = !!session && !isRunning(session);
  const selected = useSessions((s) => !!session && s.selectedId === session.id);
  useEffect(() => {
    if (!selected || !session || !items || !back || !idle || !rewinds) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') { lastEscape.current = 0; return; }
      const inField = event.target instanceof Element && event.target.id === fieldOf(session.id);
      if (!inField || event.repeat || document.querySelector('dialog[open], .cp-context-menu')) return;
      if (event.defaultPrevented || event.timeStamp - lastEscape.current > DOUBLE_PRESS_MS) { lastEscape.current = event.timeStamp; return; }
      lastEscape.current = 0;
      const mine = items.findLast((item) => item.kind === 'user' && !item.steered);
      if (mine?.kind !== 'user' || readDraft(session.id).trim()) return;
      event.preventDefault();
      setRewinding({ before: mine.id, message: ownMessage(mine, session.id) });
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [selected, session, items, back, idle, rewinds]);

  const words = t.session.message;
  const shown = menu?.what.kind === 'message' ? menu.what.message : null;
  const point = shown && items && back ? pointOf(items, shown.id) : null;
  const asked = shown?.mine ? items?.find((item): item is FeedItem & { kind: 'user' } => item.id === shown.id && item.kind === 'user') ?? null : null;
  const run = (work: () => void) => () => { close(); work(); };
  return (
    <LayerContext value={layer}>
      {children}
      <SelectionBubble scroller={scroller} thread={thread} onSend={(text, place) => open({ kind: 'send', text }, place)} />
      {menu && (
        <ContextMenu key={menu.id} menu={menu} label={words.more} onClose={close}>
          {menu.what.kind === 'send' && <Destinations text={menu.what.text} thread={thread} close={close} />}
          {menu.what.kind === 'retry' && session && <RetryItems session={session} close={close} />}
          {shown && (
            <>
              <button type="button" role="menuitem" onClick={run(() => { void navigator.clipboard.writeText(shown.text); })}><CopyIcon />{words.copy}</button>
              <Submenu icon={<ForwardIcon />} label={words.sendTo}><Destinations text={shown.text} thread={thread} close={close} /></Submenu>
              {point && session && (forks || (rewinds && point.rewind !== null)) && <hr className="cp-list__menu-line" />}
              {point && session && forks && (
                <button type="button" role="menuitem" onClick={run(() => useSessions.getState().fork(session.id, point.fork, asked && ownMessage(asked, session.id)))}><ForkIcon />{words.fork}</button>
              )}
              {point && point.rewind !== null && rewinds && (
                <button
                  type="button" role="menuitem" disabled={!idle}
                  onPointerEnter={() => fade(scroller.current, shown)} onPointerLeave={() => fade(scroller.current, null)}
                  onFocus={() => fade(scroller.current, shown)} onBlur={() => fade(scroller.current, null)}
                  onClick={run(() => setRewinding({ before: point.rewind!, message: asked && ownMessage(asked, session!.id) }))}
                ><UndoIcon />{shown.mine ? words.rewind.before : words.rewind.after}</button>
              )}
            </>
          )}
        </ContextMenu>
      )}
      {rewinding && session && <RewindDialog sessionId={session.id} {...rewinding} onClose={() => setRewinding(null)} />}
    </LayerContext>
  );
}

function CopyButton({ textOf }: { textOf: () => string | undefined }) {
  const [copied, setCopied] = useState(false);
  const words = t.session.message;
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => setCopied(false), 1500);
    return () => window.clearTimeout(timer);
  }, [copied]);
  const label = copied ? words.copied : words.copy;
  const copy = () => { const text = textOf(); if (text) void navigator.clipboard.writeText(text).then(() => setCopied(true)); };
  return <button type="button" aria-label={label} title={label} onClick={copy}>{copied ? <CheckIcon /> : <CopyIcon />}</button>;
}

function MoreButton({ find, open }: { find: () => ThreadMessage | null | undefined; open: Layer['open'] }) {
  const words = t.session.message;
  const show = (event: MouseEvent<HTMLElement>) => { const message = find(); if (message) open({ kind: 'message', message }, below(event)); };
  return <button type="button" aria-label={words.more} title={words.more} aria-haspopup="menu" onClick={show}><MoreIcon /></button>;
}

export function MessageButtons({ id, copies = false }: { id: number; copies?: boolean }) {
  const layer = use(LayerContext);
  if (!layer) return null;
  const find = () => layer.thread.current.messageOf(id);
  return (
    <span className="cp-message-actions">
      {copies && <CopyButton textOf={() => find()?.text} />}
      <MoreButton find={find} open={layer.open} />
    </span>
  );
}

export function TurnButtons({ turnId, sessionId, last }: { turnId: number; sessionId: string; last: boolean }) {
  const layer = use(LayerContext);
  const allowed = useCan('retry');
  const send = useSessions((s) => s.send);
  const retries = useSessions((s) => last && goesBack(s.sessions[sessionId]) && !isRunning(s.sessions[sessionId])) && allowed;
  const versions = useSessions((s) => (last ? s.sessions[sessionId]?.versions : undefined));
  const model = useSessions((s) => (versions ? s.models.find((each) => each.value === (versions.list[versions.shown]?.model || 'default')) : undefined));
  const words = t.session.message;
  if (!layer) return null;
  const find = () => {
    const { items, messageOf } = layer.thread.current;
    const answer = items && answerOf(items, turnId);
    return answer ? messageOf(answer.id) : null;
  };
  const show = (version: number) => send({ t: 'showVersion', sessionId, version });
  return (
    <span className="cp-message-actions" data-kept={(retries && versions) ? true : undefined}>
      {retries && versions && (
        <span className="cp-message-actions__versions" role="group" aria-label={words.versions}>
          {model && <span className="cp-message-actions__model">{modelName(model)}</span>}
          <button type="button" aria-label={words.previous} title={words.previous} disabled={versions.shown === 0} onClick={() => show(versions.shown - 1)}><ChevronLeftIcon /></button>
          <span>{words.version(versions.shown + 1, versions.list.length)}</span>
          <button type="button" aria-label={words.next} title={words.next} disabled={versions.shown === versions.list.length - 1} onClick={() => show(versions.shown + 1)}><ChevronRightIcon /></button>
        </span>
      )}
      <CopyButton textOf={() => find()?.text} />
      {retries && <button type="button" aria-label={words.retry} title={words.retry} aria-haspopup="menu" onClick={(event) => layer.open({ kind: 'retry' }, below(event))}><RefreshIcon /></button>}
      <MoreButton find={find} open={layer.open} />
    </span>
  );
}
