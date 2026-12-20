/**
 * The height of what the user sees, kept in --app-height (the page's height in design/components.css), and where it
 * starts, kept in --app-shift.
 *
 * `height: 100%` follows the layout viewport, and browsers do not agree on what the keyboard does to it. index.html asks
 * for `interactive-widget=resizes-content`: Chrome (108+) and Firefox for Android (132+) then shrink the layout viewport
 * with the keyboard, as they do the visual one. Without it they shrink only the visual viewport, then pan it down
 * inside the layout viewport (visualViewport.offsetTop) to keep the field in view; Safari ignores the setting and
 * scrolls the page itself (window.scrollY). Some of them do not give the height back when the keyboard is closed with
 * the Back button (no blur, sometimes no resize on the window). The visual viewport is the one that always tells the
 * truth, so the page is sized on it, both ways, and put where it is: never a band of the page's background under it.
 */

/** The page's height in px: the visual viewport's, in layout pixels (a pinch-zoom shrinks it without changing the page), or the window's. */
export function appHeight(visual: { height: number; scale: number } | null | undefined, windowHeight: number): number {
  if (!visual || !(visual.height > 0)) return Math.round(windowHeight);
  return Math.round(visual.height * (visual.scale > 0 ? visual.scale : 1));
}

/**
 * How far down the page is moved to sit in the visual viewport: by as much as the browser panned it (offsetTop) and
 * scrolled the page (scrollY), both at once if it did both. 0 for a page that scrolls on its own (it is where the user
 * put it) and while pinch-zoomed (the user moves the view, the page stays).
 */
export function appShift(visual: { offsetTop: number; scale: number } | null | undefined, scrollY: number, fits: boolean): number {
  if (!visual || !fits || visual.scale > 1) return 0;
  return Math.max(0, Math.round(visual.offsetTop + scrollY));
}

export const keyboardOpen = (visualHeight: number, windowHeight: number) => windowHeight - visualHeight > 120;

const typing = () => {
  const field = document.activeElement;
  if (!(field instanceof HTMLElement) || !window.matchMedia('(pointer: coarse)').matches) return false;
  return field.isContentEditable || field instanceof HTMLTextAreaElement || (field instanceof HTMLInputElement && !['checkbox', 'radio', 'button', 'submit', 'range', 'color', 'file'].includes(field.type));
};

/** Keeps --app-height and --app-shift in step with the visual viewport; returns what stops it. */
export function trackViewport(): () => void {
  const root = document.documentElement;
  const visual = window.visualViewport;
  let frame = 0;
  let shift = 0;
  const apply = () => {
    frame = 0;
    root.style.setProperty('--app-height', `${appHeight(visual, window.innerHeight)}px`);
    if (keyboardOpen(appHeight(visual, window.innerHeight), window.innerHeight) || typing()) root.dataset.keyboard = 'open';
    else delete root.dataset.keyboard;
    // the page as it is laid out, without the shift given last time: only one that fits the window is put back. One
    // that scrolls on its own (onboarding, the out windows) keeps where the user is
    const fits = root.scrollHeight - shift <= root.clientHeight + 1;
    // the browser scrolled the page to keep the field in view; closed, the keyboard leaves it scrolled
    if (window.scrollY && fits && (visual?.scale ?? 1) <= 1) window.scrollTo(0, 0);
    // what the browser still keeps panned or scrolled (it may refuse the scroll back while the keyboard is open)
    shift = appShift(visual, window.scrollY, fits);
    if (shift) root.style.setProperty('--app-shift', `${shift}px`);
    else root.style.removeProperty('--app-shift');
  };
  // one measure per frame, whatever the number of events (the keyboard sends a burst of them)
  const schedule = () => { if (!frame) frame = requestAnimationFrame(apply); };
  const listeners: [EventTarget, string][] = [[window, 'resize'], [window, 'scroll'], [window, 'orientationchange'], [window, 'pageshow'], [document, 'focusin'], [document, 'focusout']];
  if (visual) listeners.push([visual, 'resize'], [visual, 'scroll']);
  for (const [target, type] of listeners) target.addEventListener(type, schedule);
  apply();
  return () => {
    for (const [target, type] of listeners) target.removeEventListener(type, schedule);
    if (frame) cancelAnimationFrame(frame);
    root.style.removeProperty('--app-height');
    root.style.removeProperty('--app-shift');
  };
}
