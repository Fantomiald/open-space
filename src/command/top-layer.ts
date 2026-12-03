/**
 * Puts a panel in the top layer (`popover="manual"`), out of every ancestor's clipping, and places it with `place` now
 * and whenever its button may have moved or the panel changed size: a resize of the window or of the visual viewport
 * (the keyboard), a scroll anywhere (captured), new content in the panel. Returns what stops following.
 * A browser without the Popover API leaves the panel where it is (clipped, but working).
 */
export function followInTopLayer(element: HTMLElement, place: () => void): () => void {
  if (typeof element.showPopover !== 'function') return () => {};
  element.showPopover();
  let frame = 0;
  const schedule = () => { if (!frame) frame = requestAnimationFrame(() => { frame = 0; place(); }); };
  place();
  const visual = window.visualViewport;
  window.addEventListener('resize', schedule);
  window.addEventListener('scroll', schedule, true);
  visual?.addEventListener('resize', schedule);
  visual?.addEventListener('scroll', schedule);
  const resized = typeof ResizeObserver === 'function' ? new ResizeObserver(schedule) : null;
  resized?.observe(element);
  return () => {
    window.removeEventListener('resize', schedule);
    window.removeEventListener('scroll', schedule, true);
    visual?.removeEventListener('resize', schedule);
    visual?.removeEventListener('scroll', schedule);
    resized?.disconnect();
    if (frame) cancelAnimationFrame(frame);
  };
}
