// What a pipeline or a trigger writes to its sessions (server/teams.ts, the news of a pull request). A sleeping one needs
// a process to read it: its messages wait for a place as a run does (server/seats.ts), one place for the session however
// many messages, so that waking never takes the places kept for the user. Held in memory, sent in order.
import { SeatTimeout, type Seats } from './seats.ts';

export interface WakesOptions {
  seats: Pick<Seats, 'take'>;
  /** sending to it now would start a process: false when it has one, or needs none yet */
  sleeps: (sessionId: string) => boolean;
  /** why nothing is wanted for it any more (gone), or null */
  refused: (sessionId: string) => string | null;
  /** its pipeline run ended: what the pipeline wrote to it is dropped */
  over: (sessionId: string) => boolean;
  /** its name in the list of what waits */
  title: (sessionId: string) => string;
  /** it has to wait for a place */
  onWait: (sessionId: string) => void;
  /** its messages will not arrive: no place came in time, or it could not start */
  onLost: (sessionId: string, error: unknown) => void;
}

/** `outside`: news from outside its pipeline (a pull request's), which neither a stop nor an ended run keeps back */
interface Message { send: () => void; outside: boolean }
/** `stopped`: the user stopped its pipeline, whose messages stay back; `line`: its place in the line, none once out of it */
interface Held { messages: Message[]; stopped: boolean; line?: symbol }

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
    return [...this.held].filter(([sessionId, held]) => this.options.refused(sessionId) === null && this.wanted(sessionId, held).length).map(([sessionId]) => sessionId);
  }

  /**
   * Runs `send` now, its errors let through, unless the session sleeps: then once a place is there, after those before.
   * `outside`: not written by its pipeline.
   */
  send(sessionId: string, send: () => void, outside = false) {
    const before = this.held.get(sessionId);
    // the pipeline writes to it again: what the stop kept back goes with it
    if (before && !outside) before.stopped = false;
    if (!this.options.sleeps(sessionId)) {
      // awake meanwhile: the older ones go first, if still wanted
      if (before && this.options.refused(sessionId) === null) this.sendDue(sessionId, before);
      else this.held.delete(sessionId);
      send();
      return;
    }
    const held = before ?? { messages: [], stopped: false };
    held.messages.push({ send, outside });
    this.held.set(sessionId, held);
    if (!held.line) void this.wait(sessionId, held);
  }

  /** The user stopped it: its pipeline's messages are kept back, news from outside still waits its turn. false: it was not waiting. */
  hold(sessionId: string): boolean {
    if (!this.isWaiting(sessionId)) return false;
    const held = this.held.get(sessionId)!;
    held.stopped = true;
    if (!this.due(sessionId, held).length) held.line = undefined;
    return true;
  }

  /** Its pipeline goes on: what was kept back takes its turn again. */
  resume(sessionId: string) {
    const held = this.held.get(sessionId);
    if (!held) return;
    held.stopped = false;
    if (!held.line) void this.wait(sessionId, held);
  }

  /** Sends all it holds now, whatever the places: the session was woken by hand, or keeps it in its own queue. */
  flush(sessionId: string) {
    const held = this.held.get(sessionId);
    if (!held) return;
    this.held.delete(sessionId);
    this.deliver(sessionId, this.wanted(sessionId, held));
  }

  private wanted(sessionId: string, held: Held): Message[] {
    return this.options.over(sessionId) ? held.messages.filter((message) => message.outside) : held.messages;
  }

  /** What may go to it now. */
  private due(sessionId: string, held: Held): Message[] {
    const wanted = this.wanted(sessionId, held);
    return held.stopped ? wanted.filter((message) => message.outside) : wanted;
  }

  /** Sends what may go now, and keeps what a stop holds back, out of the line. */
  private sendDue(sessionId: string, held: Held) {
    const due = this.due(sessionId, held);
    held.messages = this.wanted(sessionId, held).filter((message) => !due.includes(message));
    held.line = undefined;
    if (!held.messages.length) this.held.delete(sessionId);
    this.deliver(sessionId, due);
  }

  /** No place came in time for what was due: what a stop holds back stays. */
  private lose(sessionId: string, held: Held, error: unknown) {
    const due = this.due(sessionId, held);
    held.messages = this.wanted(sessionId, held).filter((message) => !due.includes(message));
    held.line = undefined;
    if (!held.messages.length) this.held.delete(sessionId);
    this.options.onLost(sessionId, error);
  }

  private async wait(sessionId: string, held: Held) {
    const line = Symbol('line');
    held.line = line;
    const left = () => held.line !== line || this.held.get(sessionId) !== held;
    // why its place in the line is no use any more; 'awake': woken by hand, they go now
    const unwanted = () => {
      if (left()) return 'held';
      const gone = this.options.refused(sessionId);
      if (gone !== null) return gone;
      if (!this.options.sleeps(sessionId)) return 'awake';
      return this.due(sessionId, held).length ? null : 'over';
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
      if (reason === 'awake') this.flush(sessionId);
      else if (release && reason === null) this.sendDue(sessionId, held);
      else if (timedOut && reason === null) this.lose(sessionId, held, timedOut);
      else this.held.delete(sessionId);
    }
    // only now: what was sent has its process, counted among the live ones
    release?.();
  }

  private deliver(sessionId: string, messages: readonly Message[]) {
    let failed: { error: unknown } | undefined;
    for (const { send } of messages) {
      try { send(); } catch (error) { failed ??= { error }; }
    }
    if (failed) this.options.onLost(sessionId, failed.error);
  }
}
