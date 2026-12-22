// Keeps the native app's Live Activity and widget right once the app is closed, through Apple (server/apns.ts): the
// Live Activity by its own push token, the widget by a silent push that wakes the app a moment. Nothing goes to a phone
// that has the app in front (it draws both itself), nor without the user's APNs key. Apple allows few of these: what
// asks for an answer goes at once, the rest is spaced out.
import { type ApnsTokens, sendApnsActivity, sendApnsGlance, type ApnsConfig, type ApnsOutcome, type ApnsRegistration, type ApnsTransport } from './apns.ts';
import { activityKey, widgetKey } from './glance.ts';
import type { Glance } from '../shared/glance.ts';
import type { PageState } from './push.ts';

/** Changes come in bursts: gathered this long. */
export const GLANCE_GATHER_MS = 2_000;
/** Between two updates of a Live Activity that ask nothing of the user. */
export const ACTIVITY_EVERY_MS = 60_000;
/** Between two silent pushes: Apple recommends no more than two or three an hour. */
export const WIDGET_EVERY_MS = 20 * 60_000;
/** How long a Live Activity stays with nothing to show: a session often goes on after a pause, and only the app may start another. */
export const ACTIVITY_QUIET_MS = 10 * 60_000;

/** A phone with the app: its APNs registration, and the token of its running Live Activity when there is one. */
export interface GlanceTarget { deviceId: string; registration: ApnsRegistration; activity?: string }

interface GlanceDeps {
  config: () => ApnsConfig | null;
  tokens: ApnsTokens;
  targets: () => GlanceTarget[];
  pages: () => PageState[];
  glance: (now: number) => Glance;
  /** this Live Activity ended, or Apple no longer knows its token */
  dropActivity: (deviceId: string, token: string) => void;
  transport: ApnsTransport;
  log: (message: string) => void;
  now?: () => number;
}

/** What a phone shows, as far as this computer knows. */
interface Shown { activity?: string; activityToken?: string; activityAt: number; asking: number; quietSince?: number; widget?: string; widgetAt: number }

export class GlanceSender {
  private readonly deps: GlanceDeps;
  private readonly shown = new Map<string, Shown>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private due = Infinity;

  constructor(deps: GlanceDeps) {
    this.deps = deps;
  }

  private now() { return (this.deps.now ?? Date.now)(); }

  /** Something of a session, a phone or its Live Activity changed. */
  changed() {
    if (this.deps.config() && this.deps.targets().length) this.wake(this.now() + GLANCE_GATHER_MS);
  }

  private wake(at: number) {
    if (at >= this.due) return;
    if (this.timer) clearTimeout(this.timer);
    this.due = at;
    this.timer = setTimeout(() => {
      this.timer = null;
      this.due = Infinity;
      this.flush().catch((error: unknown) => this.deps.log(`glance failed: ${error instanceof Error ? error.message : String(error)}`));
    }, Math.max(0, at - this.now()));
    this.timer.unref?.();
  }

  private async flush() {
    const config = this.deps.config();
    const targets = this.deps.targets();
    for (const id of this.shown.keys()) if (!targets.some((target) => target.deviceId === id)) this.shown.delete(id);
    if (!config || !targets.length) return;
    const now = this.now();
    const glance = this.deps.glance(now);
    const inFront = new Set(this.deps.pages().flatMap((page) => (page.active && page.deviceId ? [page.deviceId] : [])));
    await Promise.all(targets.map((target) => {
      const shown = this.shownOn(target);
      if (inFront.has(target.deviceId)) { this.drawnByTheApp(shown, glance, now); return undefined; }
      return Promise.all([this.activity(target, shown, glance, config, now), this.widget(target, shown, glance, config, now)]);
    }));
  }

  private shownOn(target: GlanceTarget): Shown {
    const shown = this.shown.get(target.deviceId) ?? { activityAt: 0, asking: 0, widgetAt: 0 };
    if (shown.activityToken !== target.activity) { shown.activityToken = target.activity; delete shown.activity; delete shown.quietSince; shown.activityAt = 0; }
    this.shown.set(target.deviceId, shown);
    return shown;
  }

  private drawnByTheApp(shown: Shown, glance: Glance, now: number) {
    shown.activity = activityKey(glance);
    shown.asking = glance.asking;
    shown.widget = widgetKey(glance);
    if (glance.focus) delete shown.quietSince;
    else shown.quietSince ??= now;
  }

  private async activity(target: GlanceTarget, shown: Shown, glance: Glance, config: ApnsConfig, now: number) {
    const { deviceId, registration, activity: token } = target;
    if (!token) return;
    if (glance.focus) delete shown.quietSince;
    else shown.quietSince ??= now;
    const ends = shown.quietSince !== undefined && now - shown.quietSince >= ACTIVITY_QUIET_MS;
    if (shown.quietSince !== undefined && !ends) this.wake(shown.quietSince + ACTIVITY_QUIET_MS);
    const key = activityKey(glance);
    if (key === shown.activity && !ends) return;
    const urgent = glance.asking !== shown.asking;
    if (!urgent && !ends && now - shown.activityAt < ACTIVITY_EVERY_MS) { this.wake(shown.activityAt + ACTIVITY_EVERY_MS); return; }
    Object.assign(shown, { activity: key, activityAt: now, asking: glance.asking });
    const outcome = await sendApnsActivity({ token, sandbox: registration.sandbox }, { glance, ends }, urgent, config, this.deps.tokens.token(config, now), now, this.deps.transport);
    if (outcome.kind === 'gone' || (ends && outcome.kind === 'sent')) this.deps.dropActivity(deviceId, token);
    if (outcome.kind === 'failed') delete shown.activity;
    this.told('Live Activity', outcome);
  }

  private async widget({ registration }: GlanceTarget, shown: Shown, glance: Glance, config: ApnsConfig, now: number) {
    const key = widgetKey(glance);
    if (key === shown.widget) return;
    if (now - shown.widgetAt < WIDGET_EVERY_MS) { this.wake(shown.widgetAt + WIDGET_EVERY_MS); return; }
    Object.assign(shown, { widget: key, widgetAt: now });
    const outcome = await sendApnsGlance(registration, glance, config, this.deps.tokens.token(config, now), now, this.deps.transport);
    if (outcome.kind === 'failed') delete shown.widget;
    this.told('widget', outcome);
  }

  private told(what: string, { kind, status, reason }: ApnsOutcome) {
    if (kind !== 'sent') this.deps.log(`${what} push ${kind}${status ? ` (${status}${reason ? ` ${reason}` : ''})` : ''}`);
  }
}
