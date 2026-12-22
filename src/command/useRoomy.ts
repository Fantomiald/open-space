import { type CSSProperties, type RefObject, useEffect, useRef, useState } from 'react';
import { readPreference, writePreference } from '../lib/preferences.ts';

export const SPLIT_WIDTH = 840;
const SPLIT_MIN = { thread: 380, side: 360 };

export function useRoomy(panel: RefObject<HTMLElement | null>, watching: boolean, known: boolean) {
  const [roomy, setRoomy] = useState(false);
  useEffect(() => {
    const element = panel.current;
    if (!element || !watching) return;
    // a width of 0 is a window hidden (Settings, the dashboards), not a narrow one: the split stays
    const observer = new ResizeObserver(() => { if (element.clientWidth) setRoomy(element.clientWidth >= SPLIT_WIDTH); });
    observer.observe(element);
    return () => observer.disconnect();
  }, [panel, watching, known]);
  return roomy;
}

export function useSplitShare() {
  const box = useRef<HTMLDivElement>(null);
  const [share, setShare] = useState(() => readPreference<number | null>('splitShare', null));
  const drag = useRef(share);
  const onMove = (x: number) => {
    const rect = box.current?.getBoundingClientRect();
    if (!rect) return;
    const lowest = SPLIT_MIN.thread / rect.width, highest = 1 - SPLIT_MIN.side / rect.width;
    const next = Math.min(Math.max((x - rect.left) / rect.width, lowest), highest);
    drag.current = next;
    setShare(next);
  };
  const onEnd = () => writePreference('splitShare', drag.current);
  const onReset = () => { writePreference('splitShare', null); drag.current = null; setShare(null); };
  const style = share ? ({ '--thread-share': `${share * 100}%` } as CSSProperties) : undefined;
  return { box, style, onMove, onEnd, onReset };
}
