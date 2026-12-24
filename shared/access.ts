// How a phone reaches this computer (Settings > Devices, step 1): through Tailscale (server/src/devices/linked/tailscale.rs), on the same
// Wi-Fi as on 4G. It is switched on by the user and shown as what it really is: off, on but waiting (and why: the step that fixes it), or ready with its address. Never
// ready while something is missing. Pure: the server works the state out from what it saw, the page shows it.

/** Why an access that is switched on does not work yet. */
export type AccessWait =
  /** Tailscale: its CLI is nowhere on this computer */
  | 'noTailscale'
  /** Tailscale: stopped, or signed out */
  | 'signedOut'
  /** Tailscale: `tailscale serve` refused, as it does while HTTPS certificates are off in the tailnet's settings */
  | 'httpsOff'
  /** another program serves this computer's https address (port 443): it is not taken back, so the two do not fight */
  | 'taken'
  /** being set up: in a moment, ready or one of the above */
  | 'starting'
  /** anything else that went wrong, said in `detail` */
  | 'failed';

export type AccessState = { state: 'off' } | { state: 'waiting'; reason: AccessWait; detail?: string } | { state: 'ready'; address: string };

export const ACCESS_OFF: AccessState = { state: 'off' };
const waiting = (reason: AccessWait, detail?: string): AccessState => ({ state: 'waiting', reason, ...(detail ? { detail } : {}) });

/** What `tailscale serve` answered for a name: it serves it, or the error it gave. */
export type ServeOutcome = { name: string; ok: true } | { name: string; error: string };

/** What the server saw of Tailscale, last time it looked (`checked`: since the access was turned on). */
export interface TailscaleSeen {
  checked: boolean;
  /** the Tailscale CLI was found on this computer */
  installed: boolean;
  /** this computer's name on the tailnet; null while Tailscale is stopped or signed out */
  name: string | null;
  /** the last `tailscale serve` for a name; null before any */
  serve: ServeOutcome | null;
  /** another program keeps taking port 443 back from us: serveAgain stopped serving it again */
  taken?: boolean;
}

export interface TailscaleFacts extends TailscaleSeen { enabled: boolean }

/**
 * Why `tailscale serve` failed, from what it said: certificates off in the tailnet (it names HTTPS, or the admin page
 * that turns serving on, or waits there until the command times out) or anything else.
 */
export function serveProblem(message: string): 'httpsOff' | 'failed' {
  return /https|certificate|serve is not enabled|login\.tailscale\.com\/f\/|timed? ?out|killed|SIGTERM/i.test(message) ? 'httpsOff' : 'failed';
}

export function tailscaleState({ enabled, checked, installed, name, serve, taken }: TailscaleFacts): AccessState {
  if (!enabled) return ACCESS_OFF;
  // what was seen before the access was turned on says nothing yet
  if (!checked) return waiting('starting');
  if (!installed) return waiting('noTailscale');
  if (!name) return waiting('signedOut');
  if (taken) return waiting('taken');
  // a serve for another name (Tailscale renamed the computer) says nothing of this one
  if (!serve || serve.name !== name) return waiting('starting');
  if ('error' in serve) return waiting(serveProblem(serve.error), serve.error);
  return { state: 'ready', address: `https://${name}` };
}

/**
 * What the desktop's page shows of an access while the user just switched it (`wanted`, the setting as the page has it,
 * not yet applied): off at once when switched off, starting until the server says more when switched on.
 */
export function accessShown(state: AccessState, wanted: boolean): AccessState {
  if (!wanted) return ACCESS_OFF;
  return state.state === 'off' ? waiting('starting') : state;
}

/** Serving again an address another program took away: at most RESERVE_MAX times within RESERVE_WINDOW_MS, else the two would fight for it. */
export const RESERVE_MAX = 2;
export const RESERVE_WINDOW_MS = 10 * 60_000;

/** Whether to serve again now, and the times served again that still count (to pass on the next time). */
export function serveAgain(times: number[], now: number): { serve: boolean; times: number[] } {
  const recent = times.filter((time) => now - time < RESERVE_WINDOW_MS);
  return recent.length >= RESERVE_MAX ? { serve: false, times: recent } : { serve: true, times: [...recent, now] };
}

/** How long the server waits before it looks at Tailscale again: soon while a switched-on access does not work, so it comes back by itself. */
export const ACCESS_RETRY_MS = 7_000;
export const ACCESS_CHECK_MS = 30_000;
/** At the start (or once switched on), an access is given this long to get ready before the user is told it does not. */
export const ACCESS_GRACE_MS = 60_000;

/**
 * What the desktop was last told of the phone's access, outside Settings: nothing yet (`known` null: at the start, or
 * since it was switched on, from `since`), that it works, or that it went down.
 */
export interface AccessWatch { known: 'ready' | 'down' | null; since: number }

/**
 * The news of the access to tell the desktop (a notification), from what it was last told and the state just seen: it went
 * down (`lost`, with the state that says why) or came back (`back`), once each. 'starting' is only on the way to another
 * state: nothing is told of it. At the start, a state that is not ready is told only once ACCESS_GRACE_MS have gone by
 * (Tailscale launched after Open Space in the morning); switched off, nothing is told and the watch starts again.
 */
export function accessNews(watch: AccessWatch, state: AccessState, now: number): { watch: AccessWatch; news: 'lost' | 'back' | null } {
  if (state.state === 'off') return { watch: { known: null, since: now }, news: null };
  if (state.state === 'ready') return { watch: { ...watch, known: 'ready' }, news: watch.known === 'down' ? 'back' : null };
  if (state.reason === 'starting' || watch.known === 'down') return { watch, news: null };
  if (watch.known === null && now - watch.since < ACCESS_GRACE_MS) return { watch, news: null };
  return { watch: { ...watch, known: 'down' }, news: 'lost' };
}
