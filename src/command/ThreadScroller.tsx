import { type ReactNode, type RefObject, useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { reducedMotion } from '../lib/motion.ts';
import { entryAt, type Place, places } from '../state/thread-place.ts';
import { useSessions } from '../state/sessions.ts';
import { FeedSearch } from './FeedSearch.tsx';
import { ChevronDownIcon, StartingIcon } from './Icons.tsx';
import { MessageLayer, type ThreadMessages } from './MessageLayer.tsx';
import { PROSE_ACTIONS } from './proseActions.ts';
import { Viewer, type Viewed } from './Viewer.tsx';

/**
 * A message being written that no longer fits above the bottom of the thread: its top is put back at the top, and the
 * thread stops following, so a long answer reads at the user's pace as it grows (going back down, or sending, follows
 * again). A short one, or the many short ones an agent writes between its actions, keeps the thread at the bottom.
 */
function draftOutgrew(thread: HTMLElement): boolean {
  const drafted = thread.querySelector<HTMLElement>('[data-draft="true"]');
  if (!drafted) return false;
  const above = thread.getBoundingClientRect().top - drafted.getBoundingClientRect().top;
  if (above <= 0) return false;
  thread.scrollTop -= above;
  return true;
}

/** this much of the thread hidden below, and the button to go down shows */
const BELOW_PX = 120;

const GESTURE_MS = 1000;

const isAtBottom = (el: HTMLElement) => el.scrollHeight - el.scrollTop - el.clientHeight < 40;

/** How long a conversation shown again is held where it was left: its window finds its size, its pictures and diagrams theirs. */
const SETTLING_MS = 1000;

/** The message at the top of what shows, and how far from the top it starts. */
function topMessage(thread: HTMLElement): Pick<Place, 'entry' | 'offset'> {
  const messages = thread.querySelectorAll<HTMLElement>('[data-message]');
  const edge = thread.getBoundingClientRect().top;
  const topOf = (index: number) => messages[index].getBoundingClientRect().top;
  const at = entryAt(messages.length, topOf, edge);
  return at < 0 ? { entry: null, offset: 0 } : { entry: messages[at].dataset.message ?? null, offset: topOf(at) - edge };
}

/** Puts a thread back where it was left; at its top when that message is no longer among those shown. */
function goBackTo(thread: HTMLElement, { entry, offset, top }: Place) {
  if (entry === null) { thread.scrollTop = top; return; }
  const message = thread.querySelector(`[data-message="${CSS.escape(entry)}"]`);
  if (message) thread.scrollTop += message.getBoundingClientRect().top - thread.getBoundingClientRect().top - offset;
  else thread.scrollTop = 0;
}

interface Following<Entry> {
  memory?: string;
  searching: boolean;
  entries: readonly Entry[];
  dropped: number;
  isNews: (entry: Entry) => boolean;
  isMine: (entry: Entry) => boolean;
  thread: string | null;
  tail: unknown;
  listShown: boolean;
}

function useThreadScroll<Entry extends { id: number }>({ memory, searching, entries, dropped, isNews, isMine, thread, tail, listShown }: Following<Entry>) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const [left] = useState(() => (memory && thread === null ? places.get(memory) : undefined));
  const stuck = useRef(left?.stuck ?? true);
  /** the place gone back to, held for SETTLING_MS or until the user scrolls */
  const returning = useRef(left && !left.stuck ? left : null);
  const settled = useRef(0);
  const goBack = useCallback((el: HTMLDivElement) => {
    if (!returning.current) return;
    goBackTo(el, returning.current);
    settled.current ||= window.setTimeout(() => { returning.current = null; }, SETTLING_MS);
  }, []);
  useEffect(() => () => { window.clearTimeout(settled.current); settled.current = 0; }, []);
  const total = dropped + entries.length;
  /** the user's last message, once the thread went down for it */
  const sentSeen = useRef<number | null>(left?.sentSeen ?? null);
  // a message of the user's own brings the thread back down, like Claude Code
  const lastEntry = entries.at(-1);
  if (lastEntry && isMine(lastEntry) && lastEntry.id !== sentSeen.current) { sentSeen.current = lastEntry.id; stuck.current = true; returning.current = null; }
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    if (stuck.current) { el.scrollTop = el.scrollHeight; return; }
    if (total && listShown) goBack(el);
  }, [total, thread, tail, listShown, goBack]);
  useEffect(() => { if (searching) returning.current = null; }, [searching]);
  // scrolled up: how many entries the thread had then; what came since shows in a pill that brings the user down
  const [awayFrom, setAwayFrom] = useState<number | null>(left && !left.stuck ? left.awayFrom : null);
  const count = useRef(total);
  count.current = total;
  // effects run again when a hidden conversation is shown again (Activity): only another thread goes back to the bottom
  const shownThread = useRef(thread);
  useEffect(() => {
    if (shownThread.current === thread) return;
    shownThread.current = thread;
    setAwayFrom(null);
    stuck.current = true;
    returning.current = null;
  }, [thread]);
  // the thread has more below what is shown: a button brings the user down, with what came since when there is any
  const [below, setBelow] = useState(false);
  const measureBelow = useCallback((el: HTMLDivElement) => setBelow(el.scrollHeight - el.scrollTop - el.clientHeight > BELOW_PX), []);
  const unread = !below || awayFrom === null || stuck.current ? 0 : entries.slice(Math.max(0, awayFrom - dropped)).filter(isNews).length;
  // only the user's own scrolling counts: the thread's height changing (a message replacing its draft) scrolls it too
  const gesture = useRef(0);
  const onGesture = () => { gesture.current = Date.now(); returning.current = null; };
  // the window resized (another view tiles the sessions differently), or an entry grew (a diff or an output under its
  // action): a thread at the bottom stays there, unless the user just unfolded something in it
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const follow = () => {
      if (listShown && !stuck.current) goBack(el);
      if (stuck.current) {
        el.scrollTop = el.scrollHeight;
        if (draftOutgrew(el)) { stuck.current = false; setAwayFrom(count.current + 1); }
      }
      measureBelow(el);
    };
    let { top, height } = el.getBoundingClientRect();
    let rounded = 0;
    const box = new ResizeObserver(() => {
      const now = el.getBoundingClientRect();
      const pushed = now.top - top;
      if (!stuck.current && Math.abs(pushed + now.height - height) < 1) {
        const wanted = el.scrollTop + pushed + rounded;
        el.scrollTop = wanted;
        rounded = Math.abs(wanted - el.scrollTop) < 1 ? wanted - el.scrollTop : 0;
      }
      ({ top, height } = now);
      follow();
    });
    box.observe(el);
    const content = new ResizeObserver(() => { if (Date.now() - gesture.current > GESTURE_MS) follow(); });
    if (list.current) content.observe(list.current);
    return () => { box.disconnect(); content.disconnect(); };
  }, [listShown, measureBelow, goBack]);
  const keepPlace = (el: HTMLDivElement, from: number | null) => {
    if (!memory || thread !== null || returning.current !== null) return;
    const atBottom = isAtBottom(el);
    places.set(memory, { ...topMessage(el), top: el.scrollTop, stuck: atBottom, sentSeen: sentSeen.current, awayFrom: atBottom ? null : from ?? total });
  };
  const onScroll = (el: HTMLDivElement) => {
    measureBelow(el);
    keepPlace(el, awayFrom);
    if (Date.now() - gesture.current > GESTURE_MS) return;
    stuck.current = isAtBottom(el);
    const from = stuck.current ? null : awayFrom ?? total;
    setAwayFrom(from);
    keepPlace(el, from);
  };
  const toBottom = () => {
    gesture.current = 0;
    returning.current = null;
    stuck.current = true;
    setAwayFrom(null);
    const el = scroller.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: reducedMotion() ? 'auto' : 'smooth' });
  };
  const handlers = { onWheel: onGesture, onTouchMove: onGesture, onKeyDown: onGesture, onPointerDown: onGesture, onScroll: () => { if (scroller.current) onScroll(scroller.current); } };
  return { scroller, list, handlers, toBottom, below, unread };
}

export interface EarlierEntries { loading: boolean; load: () => void }

interface Props<Entry> {
  earlier?: EarlierEntries;
  entries: readonly Entry[];
  dropped?: number;
  isNews: (entry: Entry) => boolean;
  isMine: (entry: Entry) => boolean;
  thread?: string | null;
  /** the session whose place in the thread is kept while it does not show */
  memory?: string;
  tail: unknown;
  searching: boolean;
  label: string;
  className?: string;
  listClassName?: string;
  empty?: ReactNode;
  viewing: Viewed | null;
  onView: (viewed: Viewed | null) => void;
  messages: ThreadMessages;
  children: ReactNode;
}

function EarlierButton({ earlier: { loading, load }, first, scroller }: { earlier: EarlierEntries; first: number | undefined; scroller: RefObject<HTMLDivElement | null> }) {
  const button = useRef<HTMLButtonElement>(null);
  const fromEnd = useRef<number | null>(null);
  const words = t.session.feed;
  const ask = useRef(() => {});
  ask.current = () => {
    const el = scroller.current;
    if (!el || loading) return;
    fromEnd.current = el.scrollHeight - el.scrollTop;
    load();
  };
  useLayoutEffect(() => {
    const el = scroller.current;
    if (!el || fromEnd.current === null || loading) return;
    const top = el.scrollHeight - fromEnd.current;
    if (top <= el.scrollTop && el.scrollTop > 0) return;
    el.scrollTop = top;
    fromEnd.current = null;
  });
  useEffect(() => {
    const [target, root] = [button.current, scroller.current];
    if (!target || !root) return;
    const seen = new IntersectionObserver(([entry]) => { if (entry?.isIntersecting && root.scrollHeight > root.clientHeight) ask.current(); }, { root, rootMargin: '400px 0px 0px' });
    seen.observe(target);
    return () => seen.disconnect();
  }, [scroller, loading, first]);
  return <button ref={button} type="button" className="cp-button cp-feed__earlier" data-variant="quiet" aria-busy={loading || undefined} onClick={() => ask.current()}>{loading && <StartingIcon />}{loading ? words.earlierLoading : words.earlier}</button>;
}

export function ThreadScroller<Entry extends { id: number }>({ earlier, entries, dropped = 0, isNews, isMine, thread = null, memory, tail, searching, label, className, listClassName, empty, viewing, onView, messages, children }: Props<Entry>) {
  const searchSeed = useSessions((s) => s.searchSeed);
  const { scroller, list, handlers, toBottom, below, unread } = useThreadScroll({ memory, searching, entries, dropped, isNews, isMine, thread, tail, listShown: !empty });
  const words = t.session.feed;
  return (
    <div className="cp-thread">
      {searching && <FeedSearch key={searchSeed} thread={scroller} version={entries} />}
      <div className={className ? `cp-feed ${className}` : 'cp-feed'} ref={scroller} {...PROSE_ACTIONS} {...handlers} tabIndex={0} role="region" aria-label={label}>
        {empty || <MessageLayer thread={messages} scroller={scroller}>{earlier && <EarlierButton earlier={earlier} first={entries[0]?.id} scroller={scroller} />}<ul className={listClassName} ref={list}>{children}</ul></MessageLayer>}
      </div>
      {viewing && <Viewer viewed={viewing} onClose={() => onView(null)} />}
      {unread > 0 ? (
        <button type="button" className="cp-thread__unread" onClick={toBottom}>
          {words.unread(unread)}<ChevronDownIcon />
        </button>
      ) : below && (
        <button type="button" className="cp-thread__unread" data-bare="true" aria-label={words.toBottom} title={words.toBottom} onClick={toBottom}>
          <ChevronDownIcon />
        </button>
      )}
    </div>
  );
}
