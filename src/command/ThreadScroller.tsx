import { type ReactNode, useCallback, useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { reducedMotion } from '../lib/motion.ts';
import { useSessions } from '../state/sessions.ts';
import { FeedSearch } from './FeedSearch.tsx';
import { ChevronDownIcon } from './Icons.tsx';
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

interface Following<Entry> {
  entries: readonly Entry[];
  dropped: number;
  isNews: (entry: Entry) => boolean;
  isMine: (entry: Entry) => boolean;
  thread: string | null;
  tail: unknown;
  listShown: boolean;
}

function useThreadScroll<Entry extends { id: number }>({ entries, dropped, isNews, isMine, thread, tail, listShown }: Following<Entry>) {
  const scroller = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const stuck = useRef(true);
  const total = dropped + entries.length;
  /** the user's last message, once the thread went down for it */
  const sentSeen = useRef<number | null>(null);
  // a message of the user's own brings the thread back down, like Claude Code
  const lastEntry = entries.at(-1);
  if (lastEntry && isMine(lastEntry) && lastEntry.id !== sentSeen.current) { sentSeen.current = lastEntry.id; stuck.current = true; }
  useEffect(() => {
    const el = scroller.current;
    if (el && stuck.current) el.scrollTop = el.scrollHeight;
  }, [total, thread, tail]);
  // scrolled up: how many entries the thread had then; what came since shows in a pill that brings the user down
  const [awayFrom, setAwayFrom] = useState<number | null>(null);
  const count = useRef(total);
  count.current = total;
  // effects run again when a hidden conversation is shown again (Activity): only another thread goes back to the bottom
  const shownThread = useRef(thread);
  useEffect(() => {
    if (shownThread.current === thread) return;
    shownThread.current = thread;
    setAwayFrom(null);
    stuck.current = true;
  }, [thread]);
  // the thread has more below what is shown: a button brings the user down, with what came since when there is any
  const [below, setBelow] = useState(false);
  const measureBelow = useCallback((el: HTMLDivElement) => setBelow(el.scrollHeight - el.scrollTop - el.clientHeight > BELOW_PX), []);
  const unread = !below || awayFrom === null || stuck.current ? 0 : entries.slice(Math.max(0, awayFrom - dropped)).filter(isNews).length;
  // only the user's own scrolling counts: the thread's height changing (a message replacing its draft) scrolls it too
  const gesture = useRef(0);
  const onGesture = () => { gesture.current = Date.now(); };
  // the window resized (another view tiles the sessions differently), or an entry grew (a diff or an output under its
  // action): a thread at the bottom stays there, unless the user just unfolded something in it
  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const follow = () => {
      if (stuck.current) {
        el.scrollTop = el.scrollHeight;
        if (draftOutgrew(el)) { stuck.current = false; setAwayFrom(count.current + 1); }
      }
      measureBelow(el);
    };
    const box = new ResizeObserver(follow);
    box.observe(el);
    const content = new ResizeObserver(() => { if (Date.now() - gesture.current > GESTURE_MS) follow(); });
    if (list.current) content.observe(list.current);
    return () => { box.disconnect(); content.disconnect(); };
  }, [listShown, measureBelow]);
  const onScroll = (el: HTMLDivElement) => {
    measureBelow(el);
    if (Date.now() - gesture.current > GESTURE_MS) return;
    stuck.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
    if (stuck.current) setAwayFrom(null);
    else if (awayFrom === null) setAwayFrom(total);
  };
  const toBottom = () => {
    gesture.current = 0;
    stuck.current = true;
    setAwayFrom(null);
    const el = scroller.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: reducedMotion() ? 'auto' : 'smooth' });
  };
  const handlers = { onWheel: onGesture, onTouchMove: onGesture, onKeyDown: onGesture, onPointerDown: onGesture, onScroll: () => { if (scroller.current) onScroll(scroller.current); } };
  return { scroller, list, handlers, toBottom, below, unread };
}

interface Props<Entry> {
  entries: readonly Entry[];
  dropped?: number;
  isNews: (entry: Entry) => boolean;
  isMine: (entry: Entry) => boolean;
  thread?: string | null;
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

export function ThreadScroller<Entry extends { id: number }>({ entries, dropped = 0, isNews, isMine, thread = null, tail, searching, label, className, listClassName, empty, viewing, onView, messages, children }: Props<Entry>) {
  const searchSeed = useSessions((s) => s.searchSeed);
  const { scroller, list, handlers, toBottom, below, unread } = useThreadScroll({ entries, dropped, isNews, isMine, thread, tail, listShown: !empty });
  const words = t.session.feed;
  return (
    <div className="cp-thread">
      {searching && <FeedSearch key={searchSeed} thread={scroller} version={entries} />}
      <div className={className ? `cp-feed ${className}` : 'cp-feed'} ref={scroller} {...PROSE_ACTIONS} {...handlers} tabIndex={0} role="region" aria-label={label}>
        {empty || <MessageLayer thread={messages} scroller={scroller}><ul className={listClassName} ref={list}>{children}</ul></MessageLayer>}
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
