import { useLayoutEffect, useState, type RefObject } from 'react';
import { belowOf } from '../state/below.ts';
import { NEEDS, type Need } from '../state/list-groups.ts';

const SHOWN_PX = 20;

interface Below { need: Need | null; count: number; reveal: () => void }

/** What the scroller hides under its edge: rows and folded sections carry what they need in `data-need`. */
export function useBelow(scroller: RefObject<HTMLElement | null>): Below | null {
  const [below, setBelow] = useState<{ need: Need | null; count: number } | null>(null);
  const hidden = () => {
    const box = scroller.current;
    if (!box) return [];
    const edge = box.getBoundingClientRect().bottom;
    return [...box.querySelectorAll<HTMLElement>('[data-need]')]
      .filter((element) => element.getClientRects().length > 0 && element.getBoundingClientRect().top + SHOWN_PX > edge)
      .map((element) => ({ element, need: NEEDS.find((need) => need === element.dataset.need) ?? null, count: Number(element.dataset.count ?? 1), row: element.dataset.count === undefined }));
  };
  useLayoutEffect(() => {
    const box = scroller.current;
    if (!box) return;
    const measure = () => {
      const next = belowOf(hidden());
      setBelow((current) => (current?.need === next?.need && current?.count === next?.count ? current : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    for (const child of box.children) observer.observe(child);
    box.addEventListener('scroll', measure, { passive: true });
    return () => { observer.disconnect(); box.removeEventListener('scroll', measure); };
  });
  const reveal = () => {
    const rows = hidden();
    const wanted = rows.find((each) => each.need === below?.need) ?? rows[0];
    const calm = document.documentElement.dataset.motion === 'reduced' || window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    wanted?.element.scrollIntoView({ block: 'center', behavior: calm ? 'auto' : 'smooth' });
  };
  return below && { ...below, reveal };
}
