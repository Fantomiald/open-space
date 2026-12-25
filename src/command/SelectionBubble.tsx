import { type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { useQuotes } from '../state/quotes.ts';
import { useSessions } from '../state/sessions.ts';
import { selectedWithLinks } from './copyLinks.ts';
import { CopyIcon, ForwardIcon, QuoteIcon } from './Icons.tsx';
import type { ThreadMessages } from './MessageLayer.tsx';
import { followInTopLayer } from './top-layer.ts';

const GAP = 8;
const SETTLE_MS = 120;

interface Picked { text: string; range: Range; author: string }

function pickedIn(root: HTMLElement | null): Picked | null {
  const selection = window.getSelection();
  if (!root || !selection || selection.isCollapsed || !selection.rangeCount) return null;
  const messageAt = (node: Node | null) => (node instanceof Element ? node : node?.parentElement)?.closest<HTMLElement>('[data-message]');
  const from = messageAt(selection.anchorNode), to = messageAt(selection.focusNode);
  if (!from || !to || !root.contains(from) || !root.contains(to)) return null;
  const text = selectedWithLinks(selection).trim();
  return text ? { text, range: selection.getRangeAt(0).cloneRange(), author: from === to ? from.dataset.author ?? '' : '' } : null;
}

export function SelectionBubble({ scroller, thread, onSend }: { scroller: RefObject<HTMLElement | null>; thread: ThreadMessages; onSend: (text: string, place: { at: { x: number; y: number }; keyboard: boolean; anchor: HTMLElement }) => void }) {
  const [picked, setPicked] = useState<Picked | null>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let pressed = false, timer = 0;
    const read = () => { window.clearTimeout(timer); timer = window.setTimeout(() => { if (!pressed) setPicked(pickedIn(scroller.current)); }, SETTLE_MS); };
    const onDown = (event: PointerEvent) => { if (box.current?.contains(event.target as Node)) return; pressed = true; setPicked(null); };
    const onUp = () => { pressed = false; read(); };
    const onChange = () => { if (window.getSelection()?.isCollapsed) setPicked(null); else read(); };
    document.addEventListener('pointerdown', onDown, true);
    document.addEventListener('pointerup', onUp, true);
    document.addEventListener('pointercancel', onUp, true);
    document.addEventListener('selectionchange', onChange);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener('pointerdown', onDown, true);
      document.removeEventListener('pointerup', onUp, true);
      document.removeEventListener('pointercancel', onUp, true);
      document.removeEventListener('selectionchange', onChange);
    };
  }, [scroller]);

  useLayoutEffect(() => {
    const element = box.current;
    if (!picked || !element) return;
    return followInTopLayer(element, () => {
      const lines = picked.range.getClientRects();
      const first = lines[0] ?? picked.range.getBoundingClientRect(), last = lines[lines.length - 1] ?? first;
      const frame = scroller.current?.getBoundingClientRect();
      const under = window.matchMedia('(pointer: coarse)').matches || first.top - element.offsetHeight - GAP < (frame?.top ?? 0);
      const line = under ? last : first;
      const top = under ? line.bottom + GAP : line.top - element.offsetHeight - GAP;
      const edges = { left: (frame?.left ?? 0) + GAP, right: Math.min(frame?.right ?? window.innerWidth, window.innerWidth) - GAP };
      const left = Math.max(edges.left, Math.min(line.left + line.width / 2 - element.offsetWidth / 2, edges.right - element.offsetWidth));
      element.style.setProperty('--bubble-left', `${Math.round(left)}px`);
      element.style.setProperty('--bubble-top', `${Math.round(top)}px`);
      element.dataset.away = String(!!frame && (line.bottom < frame.top || line.top > frame.bottom));
    });
  }, [picked, scroller]);

  if (!picked) return null;
  const words = t.session.message;
  const done = () => { window.getSelection()?.removeAllRanges(); setPicked(null); };
  const quote = () => {
    useQuotes.getState().quote(thread.field, { text: picked.text, ...(thread.named && picked.author ? { from: picked.author } : {}) });
    done();
    const { fillDraft } = useSessions.getState();
    fillDraft(thread.field, '');
  };
  return (
    <div ref={box} className="cp-selection" popover="manual" role="toolbar" aria-label={words.selection} onPointerDown={(event) => event.preventDefault()}>
      <button type="button" onClick={quote}><QuoteIcon />{words.quote}</button>
      <button type="button" onClick={() => { void navigator.clipboard.writeText(picked.text); done(); }}><CopyIcon />{words.copy}</button>
      <button
        type="button" aria-haspopup="menu"
        onClick={(event) => {
          const place = event.currentTarget.getBoundingClientRect();
          onSend(picked.text, { at: { x: place.left, y: place.bottom + 4 }, keyboard: event.detail === 0, anchor: scroller.current ?? event.currentTarget });
          done();
        }}
      ><ForwardIcon />{words.sendToShort}</button>
    </div>
  );
}
