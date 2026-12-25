/** The frames a window just shown takes to find its layout, which puts its field in place again. */
const SETTLING_FRAMES = 12;

const FIELDS = '[id^="composer-field-"], [id^="group-field-"]';

/** What takes the keys of a session on screen: the question it asks, else its message field. */
function fieldOf(sessionId: string): HTMLElement | null {
  const slot = document.querySelector(`.cp-stack__slot[data-session="${CSS.escape(sessionId)}"]`);
  return slot?.querySelector<HTMLElement>('.cp-question') ?? slot?.querySelector<HTMLElement>(FIELDS) ?? document.getElementById(`composer-field-${sessionId}`);
}

/**
 * The keyboard goes to a session just shown, from where it is now (a row of the list, a tab); not from what took it
 * meanwhile, which the session itself or the user chose.
 */
export function focusSession(sessionId: string | null) {
  if (!sessionId) return;
  const from = document.activeElement;
  const settle = (frames: number) => {
    const now = document.activeElement;
    if (!now || now === document.body || now === from) fieldOf(sessionId)?.focus({ preventScroll: true });
    if (frames > 0) requestAnimationFrame(() => settle(frames - 1));
  };
  requestAnimationFrame(() => settle(SETTLING_FRAMES));
}
