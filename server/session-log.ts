// Per-session event log: JSONL on disk (source of truth, replayable), recent events in memory.
// Appends go through one write stream so lines are always written in order.
import { createReadStream, createWriteStream, type WriteStream } from 'node:fs';
import path from 'node:path';
import readline from 'node:readline';
import type { LoggedEvent, OfficeEvent } from '../shared/protocol.ts';
import { relayed } from './handoff.ts';
import { asNumber, isJson } from './json.ts';

/** Where the thread of a switched off session waits, under its conversation's id, to come back if it is resumed. */
export const switchedOffFolder = (logsDir: string) => path.join(logsDir, 'off');

/** Events kept in memory per session; older ones stay on disk only. */
export const MEMORY_LIMIT = 5000;

const SAID: ReadonlySet<OfficeEvent['k']> = new Set(['start', 'say', 'report', 'end', 'peer']);
/** What a released log keeps in memory: what people said, and what a handoff to another provider reads. */
const kept = (ev: OfficeEvent) => SAID.has(ev.k) || ev.k === 'cut' || ev.k === 'uncut' || relayed(ev);

export class SessionLog {
  private events: LoggedEvent[] = [];
  private seq = 0;
  private stream: WriteStream | null = null;
  private file: string;
  private onError: (error: Error) => void;
  private releasedAt: number | null = null;
  private writtenSeq = 0;
  private restoring: Promise<void> | null = null;
  private dropped = 0;
  usedAt = 0;

  constructor(file: string, onError: (error: Error) => void) {
    this.file = file;
    this.onError = onError;
  }

  get lastSeq() { return this.seq; }

  get inMemory(): readonly LoggedEvent[] { return this.events; }

  /** The last event that went out of memory for good (past MEMORY_LIMIT, or never loaded): a handoff no longer has it. 0: none. */
  get droppedUpTo() { return this.dropped; }

  /** Reads the file written by an earlier run. Lines cut by a crash are skipped. */
  async load(): Promise<void> {
    const { events, seq } = await this.readFile();
    this.events = events;
    this.seq = seq;
    this.writtenSeq = seq;
    this.dropped = (events[0]?.seq ?? seq + 1) - 1;
  }

  private async readFile(): Promise<{ events: LoggedEvent[]; seq: number; failed?: true }> {
    const events: LoggedEvent[] = [];
    let seq = 0;
    try {
      const lines = readline.createInterface({ input: createReadStream(this.file, { encoding: 'utf8' }), crlfDelay: Infinity });
      for await (const line of lines) {
        try {
          const parsed: unknown = JSON.parse(line);
          if (!isJson(parsed) || !isJson(parsed.ev)) continue;
          const at = asNumber(parsed.seq, seq + 1);
          events.push({ seq: at, at: asNumber(parsed.at), ev: parsed.ev as unknown as OfficeEvent });
          seq = Math.max(seq, at);
          if (events.length >= 2 * MEMORY_LIMIT) events.splice(0, events.length - MEMORY_LIMIT);
        } catch { /* partial line */ }
      }
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== 'ENOENT') {
        this.onError(error as Error);
        return { events: events.slice(-MEMORY_LIMIT), seq, failed: true };
      }
    }
    if (events.length > MEMORY_LIMIT) events.splice(0, events.length - MEMORY_LIMIT);
    return { events, seq };
  }

  release() {
    if (this.restoring) return;
    const written = this.writtenSeq;
    this.events = this.events.filter((event) => event.seq > written || kept(event.ev));
    this.releasedAt = written;
  }

  async read(after: number, now = Date.now()): Promise<{ events: LoggedEvent[]; truncated: boolean }> {
    this.usedAt = now;
    if (this.releasedAt !== null && after < this.releasedAt) await this.restore();
    return this.since(after);
  }

  private restore(): Promise<void> {
    this.restoring ??= this.readFile().then((read) => {
      const until = this.releasedAt;
      if (read.failed || until === null) return;
      this.events = [...read.events.filter((event) => event.seq <= until), ...this.events.filter((event) => event.seq > until)];
      if (this.events.length > MEMORY_LIMIT) this.events.splice(0, this.events.length - MEMORY_LIMIT);
      this.dropped = Math.max(this.dropped, (this.events[0]?.seq ?? 1) - 1);
      this.releasedAt = null;
    }).finally(() => { this.restoring = null; });
    return this.restoring;
  }

  append(at: number, ev: OfficeEvent): LoggedEvent {
    const logged: LoggedEvent = { seq: ++this.seq, at, ev };
    this.usedAt = at;
    this.events.push(logged);
    if (this.events.length > MEMORY_LIMIT) this.dropped = Math.max(this.dropped, this.events.shift()?.seq ?? 0);
    this.write(`${JSON.stringify(logged)}\n`, logged.seq);
    return logged;
  }

  private write(line: string, seq: number) {
    if (!this.stream) {
      const stream = createWriteStream(this.file, { flags: 'a', mode: 0o600 });
      // a failed stream is destroyed by Node and drops later writes silently: forget it so the next append reopens the file
      stream.on('error', (error) => {
        if (this.stream === stream) this.stream = null;
        this.onError(error);
      });
      this.stream = stream;
    }
    this.stream.write(line, (error) => { if (!error) this.writtenSeq = Math.max(this.writtenSeq, seq); });
  }

  /** Events with seq > after. `truncated` when older events were dropped from memory (they remain in the file). */
  since(after: number): { events: LoggedEvent[]; truncated: boolean } {
    const first = this.releasedAt !== null ? this.releasedAt + 1 : this.events[0]?.seq ?? this.seq + 1;
    return { events: this.events.filter((event) => event.seq > after), truncated: after + 1 < first };
  }

  /** Waits until everything appended so far is on disk. */
  close(): Promise<void> {
    const stream = this.stream;
    this.stream = null;
    if (!stream) return Promise.resolve();
    return new Promise((resolve) => stream.end(resolve));
  }
}
