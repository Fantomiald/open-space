export const RENAME_EVENT = 'snowkite:rename-session';
export const REST_EVENT = 'snowkite:rest-session';

const NEAR_PX = 8;

export function sessionBeside(step: 1 | -1): string | null {
  const rows = [...document.querySelectorAll<HTMLElement>('.cp-list [data-list-session]')];
  const at = rows.findIndex((row) => row.querySelector('[data-active="true"]'));
  const next = at < 0 ? rows.at(step > 0 ? 0 : -1) : rows[at + step];
  return next?.dataset.listSession ?? null;
}

export function goToAsk(down: boolean) {
  const thread = document.querySelector<HTMLElement>('.cp-detail[data-active="true"] .cp-feed');
  if (!thread) return;
  const edge = thread.getBoundingClientRect().top;
  const asks = [...thread.querySelectorAll<HTMLElement>('[data-kind="user"]')].map((ask) => ask.getBoundingClientRect().top - edge);
  const next = down ? asks.find((top) => top > NEAR_PX) : asks.findLast((top) => top < -NEAR_PX);
  thread.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
  if (next !== undefined) thread.scrollTop += next;
  else thread.scrollTop = down ? thread.scrollHeight : 0;
}
