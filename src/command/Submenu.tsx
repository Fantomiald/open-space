import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { submenuPlace } from '../lib/submenu.ts';
import { ChevronRightIcon } from './Icons.tsx';
import { followInTopLayer } from './top-layer.ts';

const OPEN_DELAY_MS = 80;
const CLOSE_DELAY_MS = 200;

/**
 * An item of a menu that opens a menu of its own beside it, on the side where it fits (src/lib/submenu.ts): on hover,
 * a click, Enter or the right arrow; the left arrow brings the focus back to the item.
 */
export function Submenu({ icon, label, title, children }: { icon: ReactNode; label: string; title?: string; children: ReactNode }) {
  const [open, setOpen] = useState(false);
  const item = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const timer = useRef(0);

  useLayoutEffect(() => {
    const element = panel.current, anchor = item.current;
    if (!open || !element || !anchor) return;
    return followInTopLayer(element, () => {
      const place = submenuPlace(anchor.getBoundingClientRect(), { width: element.offsetWidth, height: element.offsetHeight }, { width: window.innerWidth, height: window.innerHeight });
      element.style.setProperty('--submenu-left', `${Math.round(place.left)}px`);
      element.style.setProperty('--submenu-top', `${Math.round(place.top)}px`);
      anchor.dataset.side = place.side;
    });
  }, [open]);
  useEffect(() => () => window.clearTimeout(timer.current), []);

  const later = (next: boolean) => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setOpen(next), next ? OPEN_DELAY_MS : CLOSE_DELAY_MS);
  };
  const openNow = () => {
    window.clearTimeout(timer.current);
    setOpen(true);
    requestAnimationFrame(() => panel.current?.querySelector<HTMLElement>('[role="menuitem"]')?.focus());
  };

  return (
    <div className="cp-submenu" onPointerEnter={() => later(true)} onPointerLeave={() => later(false)}>
      <button
        ref={item} type="button" role="menuitem" aria-haspopup="menu" aria-expanded={open} title={title} onClick={openNow}
        onKeyDown={(event) => { if (event.key === 'ArrowRight') { event.preventDefault(); openNow(); } }}
      >
        {icon}{label}<ChevronRightIcon />
      </button>
      {open && (
        <div
          ref={panel} className="cp-detail__menu cp-submenu__panel" popover="manual" role="menu" aria-label={label}
          onKeyDown={(event) => { if (event.key === 'ArrowLeft') { event.preventDefault(); setOpen(false); item.current?.focus(); } }}
        >
          {children}
        </div>
      )}
    </div>
  );
}
