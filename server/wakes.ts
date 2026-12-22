// What a pipeline or a trigger writes to its sessions (server/teams.ts, the news of a pull request). A sleeping one needs
// a process to read it: its messages wait for a place as a run does (server/seats.ts), one place for the session however
// many messages, so that waking never takes the places kept for the user. Held in memory, sent in order.
import { SeatTimeout, type Seats } from './seats.ts';

export interface WakesOptions {
  seats: Pick<Seats, 'take'>;
  /** sending to it now would start a process: false when it has one, or needs none yet */
  sleeps: (sessionId: string) => boolean;
  /** why its messages are not wanted any more (gone, its pipeline over), or null */
  refused: (sessionId: string) => string | null;
  /** its name in the list of what waits */
  title: (sessionId: string) => string;
  /** it has to wait for a place */
  onWait: (sessionId: string) => void;
  /** its messages will not arrive: no place came in time, or it could not start */
  onLost: (sessionId: string, error: unknown) => void;
}

/** `line`: its place in the line, none once held out of it */
interface Held { sends: (() => void)[]; line?: symbol }

export class Wakes {
  private readonly options: WakesOptions;
  private readonly held = new Map<string, Held>();

  constructor(options: WakesOptions) {
    this.options = options;
  }

  /** Its messages wait for a place. */
  isWaiting(sessionId: string): boolean {
    return !!this.held.get(sessionId)?.line && this.options.sleeps(sessionId);
  }

  /** The sessions with messages not sent yet, still wanted. */
  sessions(): string[] {
    return [...this.held.keys()].filter((sessionId) => this.options.refused(sessionId) === null);
  }

  /** Runs `send` now, its errors let through, unless the session sleeps: then once a place is there, after those before. */
  send(sessionId: string, send: () => void) {
    if (!this.options.sleeps(sessionId)) {
      // woken by hand meanwhile: the older ones go first, if still wanted
      if (this.options.refused(sessionId) === null) this.flush(sessionId);
      else this.held.delete(sessionId);
      send();
      return;
    }
    const held = this.held.get(sessionId) ?? { sends: [] };
    held.sends.push(send);
    this.held.set(sessionId, held);
    if (!held.line) void this.wait(sessionId, held);
  }

  /** Stops waiting for a place (the user stopped it), its messages kept for the next one. false: it was not waiting. */
  hold(sessionId: string): boolean {
    if (!this.isWaiting(sessionId)) return false;
    this.held.get(sessionId)!.line = undefined;
    return true;
  }

  /** Takes its turn again for messages held out of the line. */
  resume(sessionId: string) {
    const held = this.held.get(sessionId);
    if (held && !held.line) void this.wait(sessionId, held);
  }

  private async wait(sessionId: string, held: Held) {
    const line = Symbol('line');
    held.line = line;
    const left = () => held.line !== line || this.held.get(sessionId) !== held;
    // why its place in the line is no use any more; 'awake': woken by hand, they go now
    const unwanted = () => {
      if (left()) return 'held';
      return this.options.refused(sessionId) ?? (this.options.sleeps(sessionId) ? null : 'awake');
    };
    let release: (() => void) | undefined;
    let timedOut: SeatTimeout | undefined;
    try {
      release = await this.options.seats.take(() => this.options.onWait(sessionId), unwanted, this.options.title(sessionId));
    } catch (error) {
      if (error instanceof SeatTimeout) timedOut = error;
    }
    if (!left()) {
      const reason = unwanted();
      if (reason === 'awake' || (release && reason === null)) this.flush(sessionId);
      else {
        this.held.delete(sessionId);
        if (timedOut && reason === null) this.options.onLost(sessionId, timedOut);
      }
    }
    // only now: what was sent has its process, counted among the live ones
    release?.();
  }

  /** Sends what it holds now, whatever the places: the session was woken by hand, or keeps it in its own queue. */
  flush(sessionId: string) {
    const held = this.held.get(sessionId);
    if (!held) return;
    this.held.delete(sessionId);
    let failed: { error: unknown } | undefined;
    for (const send of held.sends) {
      try { send(); } catch (error) { failed ??= { error }; }
    }
    if (failed) this.options.onLost(sessionId, failed.error);
  }
}
