import { useLayoutEffect, type RefObject } from 'react';
import { followInTopLayer } from './top-layer.ts';

/**
 * A panel that opens above its button (the composer is at the bottom of the window), out of the clipping of the launcher and
 * the detail (`overflow: hidden`, for their rounded corners): it goes in the top layer (`popover="manual"`), its left edge
 * under the button's (moved in when it would pass the window's), its bottom just over the button's top, and its height
 * capped to the room there (`--panel-max`, scrolling inside), so it is never cut off. Below the button when there is more
 * room there and it does not fit above (`--panel-top`). See .cp-popup. With `sameWidth`, as wide as its button (`--panel-width`).
 * It stays over its own session's window: its right edge never passes the window's, onto the one beside it.
 */
export function usePanelAbove(open: boolean, button: RefObject<HTMLElement | null>, panel: RefObject<HTMLElement | null>, sameWidth = false) {
  useLayoutEffect(() => {
    const element = panel.current, anchor = button.current;
    if (!open || !element || !anchor) return;
    return followInTopLayer(element, () => {
      const gap = 8, screen = document.documentElement;
      const box = anchor.getBoundingClientRect();
      const above = box.top - 2 * gap, below = screen.clientHeight - box.bottom - 2 * gap;
      if (sameWidth) element.style.setProperty('--panel-width', `${Math.round(box.width)}px`);
      // measured with no cap, to know what it needs
      element.style.removeProperty('--panel-max');
      const needs = element.scrollHeight;
      const under = needs > above && below > above;
      element.style.setProperty('--panel-max', `${Math.max(0, Math.floor(under ? below : above))}px`);
      element.style.setProperty('--panel-top', under ? `${Math.round(box.bottom + gap)}px` : 'auto');
      element.style.setProperty('--panel-bottom', under ? 'auto' : `${Math.round(screen.clientHeight - box.top + gap)}px`);
      const pane = anchor.closest('.cp-detail')?.getBoundingClientRect();
      const right = Math.min(screen.clientWidth, pane?.right ?? Number.POSITIVE_INFINITY) - gap;
      const left = Math.min(box.left, right - element.offsetWidth);
      element.style.setProperty('--panel-left', `${Math.round(Math.max(pane ? pane.left + gap : gap, gap, left))}px`);
    });
  }, [open, button, panel, sameWidth]);
}

/**
 * A panel whose content changes while it is open (an agent chosen hides the model's effort and switches) keeps the
 * tallest height it had since it opened (`--panel-min`): it never jumps under the pointer. Back to its own height once closed.
 */
export function useSteadyPanel(open: boolean, panel: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const element = panel.current;
    if (!open || !element) return;
    let tallest = 0;
    const keep = () => {
      const height = element.offsetHeight;
      if (height <= tallest) return;
      tallest = height;
      element.style.setProperty('--panel-min', `${tallest}px`);
    };
    keep();
    const observer = new ResizeObserver(keep);
    observer.observe(element);
    return () => { observer.disconnect(); element.style.removeProperty('--panel-min'); };
  }, [open, panel]);
}
