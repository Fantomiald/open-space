import { useLayoutEffect, type RefObject } from 'react';
import { followInTopLayer } from './top-layer.ts';

/**
 * A panel that opens above its button (the composer is at the bottom of the window), out of the clipping of the launcher and
 * the detail (`overflow: hidden`, for their rounded corners): it goes in the top layer (`popover="manual"`), its left edge
 * under the button's (moved in when it would pass the window's), its bottom just over the button's top, and its height
 * capped to the room there (`--panel-max`, scrolling inside), so it is never cut off. Below the button when there is more
 * room there and it does not fit above (`--panel-top`). See .cp-popup. With `sameWidth`, as wide as its button (`--panel-width`).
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
      const left = Math.min(box.left, screen.clientWidth - element.offsetWidth - gap);
      element.style.setProperty('--panel-left', `${Math.round(Math.max(gap, left))}px`);
    });
  }, [open, button, panel, sameWidth]);
}
