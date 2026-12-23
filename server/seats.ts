// The places among the live processes (OFFICE_MAX_LIVE) for what nobody is there to retry: an automaton's run, a
// pipeline's agent. One that finds none waits its turn, oldest first, instead of failing: it starts as soon as one
// frees (a session rests, a run ends, makeRoom lets an idle process go), and fails past the wait limit. A session the
// user starts never waits here: it takes a free place or says there is none (Session.startProcess). The places handed
// out here stop short of the limit (shared/places.ts sharedPlaces): the last ones are kept for the user.

/** Why a wait for a place ended without one: the limit passed, with every place still taken. */
export class SeatTimeout extends Error {
  readonly minutes: number;
  readonly places: number;
  constructor(minutes: number, places: number, message: string) {
    super(message);
    this.minutes = minutes;
    this.places = places;
  }
}

export interface SeatsOptions {
  /** how many more processes may start now, `wanted` being how many are asked for (it may let idle ones go to make them room) */
  free: (wanted: number) => number;
  /** how many places the waiting ones may take, as of now (the setting changes it) */
  places: () => number;
  /** how long one waits at most */
  limitMs: number;
  /** what a timed-out wait says, in the user's words */
  timedOut: (minutes: number, places: number) => string;
  now?: () => number;
  /** how often the waiting ones look for a place; 0: only when check() is called */
  everyMs?: number;
}

interface Waiter { title: string; since: number; take: (release: () => void) => void; fail: (error: Error) => void; refused?: () => string | null }

export class Seats {
  private readonly options: SeatsOptions;
  private readonly now: () => number;
  private readonly waiters: Waiter[] = [];
  /** places handed out whose process may not be up yet */
  private granted = 0;
  private timer: NodeJS.Timeout | undefined;

  constructor(options: SeatsOptions) {
    this.options = options;
    this.now = options.now ?? Date.now;
  }

  get waiting() { return this.waiters.length; }

  /** Who waits for a place, oldest first. */
  waitingList(): { title: string; since: number }[] {
    return this.waiters.map(({ title, since }) => ({ title, since }));
  }

  /**
   * A place for one process: at once when one is free and nobody waits before, else once one frees. `onWait` is called
   * once, when it has to wait. Resolves with the function to call once the process started, or failed to; rejects with
   * SeatTimeout past the limit. `refused`, asked while it waits: why it is not wanted any more (its trigger deleted, its
   * pipeline closed), which takes it out of the line with that reason, before it makes any process let go.
   */
  take(onWait?: () => void, refused?: () => string | null, title = ''): Promise<() => void> {
    if (!this.waiters.length && this.available() > 0) return Promise.resolve(this.grant());
    onWait?.();
    return new Promise((resolve, reject) => {
      this.waiters.push({ title, since: this.now(), take: resolve, fail: reject, ...(refused ? { refused } : {}) });
      this.arm();
    });
  }

  /** Hands the places now free to the oldest waiting ones, and fails those that waited too long. */
  check() {
    const now = this.now();
    for (let index = this.waiters.length - 1; index >= 0; index--) {
      const waiter = this.waiters[index]!;
      const reason = waiter.refused?.() ?? null;
      if (reason === null && now - waiter.since < this.options.limitMs) continue;
      this.waiters.splice(index, 1);
      const minutes = Math.round(this.options.limitMs / 60_000);
      const places = this.options.places();
      waiter.fail(reason !== null ? new Error(reason) : new SeatTimeout(minutes, places, this.options.timedOut(minutes, places)));
    }
    while (this.waiters.length && this.available() > 0) this.waiters.shift()!.take(this.grant());
    if (!this.waiters.length) this.disarm();
  }

  stop() {
    this.disarm();
  }

  private available() {
    return this.options.free(this.granted + 1) - this.granted;
  }

  private grant(): () => void {
    this.granted++;
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.granted--;
      if (this.waiters.length) this.check();
    };
  }

  private arm() {
    const every = this.options.everyMs ?? 2_000;
    if (this.timer || !every) return;
    this.timer = setInterval(() => this.check(), every);
    this.timer.unref();
  }

  private disarm() {
    clearInterval(this.timer);
    this.timer = undefined;
  }
}
