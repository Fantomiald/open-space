// What a session wrote that the hub has not acknowledged yet: sessions/<sid>.jsonl, one DaemonFrame (msg or exit) per
// line in seq order, appended as it comes so nothing is lost if the daemon restarts; sessions/<sid>.json keeps the rest
// (alive, pid, lastSeq, acked). Acknowledged lines are dropped lazily, by rewriting the unacknowledged end of the file.
import { closeSync, existsSync, fstatSync, ftruncateSync, openSync, readdirSync, readFileSync, readSync, renameSync, rmSync, writeFileSync, writeSync } from 'node:fs';
import path from 'node:path';
import type { DaemonFrame } from '../shared/agent-protocol.ts';

export type JournaledFrame = Extract<DaemonFrame, { t: 'msg' | 'exit' }>;

export interface JournalMeta {
  alive: boolean;
  pid: number | null;
  lastSeq: number;
  /** every line up to this seq is gone: acknowledged by the hub, or dropped above the size cap */
  acked: number;
}

/** Beyond this, the oldest lines go (the hub hears it at its next resume). */
export const MAX_JOURNAL_BYTES = 256 * 1024 * 1024;
/** The file is rewritten without its acknowledged lines once they weigh this much, or are this many. */
const COMPACT_BYTES = 1024 * 1024;
const COMPACT_LINES = 1000;

interface Entry { seq: number; offset: number; length: number }

export const SID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function writeAtomic(file: string, data: string | Buffer) {
  const temporary = `${file}.${process.pid}.tmp`;
  writeFileSync(temporary, data, { mode: 0o600 });
  renameSync(temporary, file);
}

export class Journal {
  readonly sid: string;
  meta: JournalMeta;
  private file: string;
  private metaFile: string;
  private fd: number;
  /** lines still in the file, the acknowledged ones first until the next compaction */
  private entries: Entry[] = [];
  private size = 0;
  private closed = false;

  private constructor(folder: string, sid: string) {
    this.sid = sid;
    this.file = path.join(folder, `${sid}.jsonl`);
    this.metaFile = path.join(folder, `${sid}.json`);
    this.meta = { alive: false, pid: null, lastSeq: 0, acked: 0 };
    try { this.meta = { ...this.meta, ...JSON.parse(readFileSync(this.metaFile, 'utf8')) }; } catch { /* a new session */ }
    this.fd = openSync(this.file, 'a+', 0o600);
    this.scan();
  }

  /** The journal of `sid` under `folder`, created when it has none. */
  static open(folder: string, sid: string) { return new Journal(folder, sid); }

  /** The sessions that have a journal under `folder`. */
  static list(folder: string): string[] {
    try {
      return readdirSync(folder).filter((name) => name.endsWith('.json')).map((name) => name.slice(0, -5)).filter((sid) => SID.test(sid));
    } catch {
      return [];
    }
  }

  /** Rebuilds the line index; a line cut short by a crash is cut off. Only the head of each line is read (seq comes third). */
  private scan() {
    const total = fstatSync(this.fd).size;
    const chunk = Buffer.alloc(1024 * 1024);
    const head = Buffer.alloc(160);
    let start = 0;
    let good = 0;
    for (let position = 0; position < total;) {
      const read = readSync(this.fd, chunk, 0, chunk.length, position);
      if (read === 0) break;
      for (let index = chunk.indexOf(10); index !== -1 && index < read; index = chunk.indexOf(10, index + 1)) {
        const end = position + index;
        const got = readSync(this.fd, head, 0, Math.min(head.length, end - start), start);
        const seq = Number(/"seq":(\d+)/.exec(head.toString('utf8', 0, got))?.[1] ?? Number.NaN);
        if (!Number.isFinite(seq)) { position = total; break; }
        this.entries.push({ seq, offset: start, length: end - start });
        start = end + 1;
        good = start;
      }
      if (position < total) position += read;
    }
    if (good < total) ftruncateSync(this.fd, good);
    this.size = good;
    this.meta.lastSeq = Math.max(this.meta.lastSeq, this.entries.at(-1)?.seq ?? 0);
    this.dropAcked();
  }

  saveMeta() { writeAtomic(this.metaFile, JSON.stringify(this.meta)); }

  setAlive(alive: boolean, pid: number | null) {
    this.meta.alive = alive;
    this.meta.pid = pid;
    this.saveMeta();
  }

  /** Appends the frame `build` makes with the next seq; returns its line (the frame as sent to the hub). */
  append(build: (seq: number) => JournaledFrame): string {
    if (this.closed) throw new Error(`the journal of ${this.sid} is closed`);
    const line = JSON.stringify(build(this.meta.lastSeq + 1));
    const bytes = Buffer.from(`${line}\n`);
    try {
      writeSync(this.fd, bytes);
    } catch (error) {
      // a full disk may have taken part of it: the next line must not be glued to that part
      try { ftruncateSync(this.fd, this.size); } catch { /* the scan at the next start cuts it */ }
      throw error;
    }
    this.meta.lastSeq += 1;
    this.entries.push({ seq: this.meta.lastSeq, offset: this.size, length: bytes.length - 1 });
    this.size += bytes.length;
    if (this.size > MAX_JOURNAL_BYTES) {
      try { this.dropOldest(); } catch { /* tried again at the next line */ }
    }
    return line;
  }

  /** The first kept line after `seq`, or null when there is none (yet). */
  next(seq: number): { seq: number; line: string } | null {
    let low = 0;
    let high = this.entries.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (this.entries[middle].seq <= seq) low = middle + 1; else high = middle;
    }
    const entry = this.entries[low];
    if (this.closed) return null;
    if (!entry || entry.seq <= this.meta.acked) return entry ? this.next(this.meta.acked) : null;
    const buffer = Buffer.alloc(entry.length);
    readSync(this.fd, buffer, 0, entry.length, entry.offset);
    return { seq: entry.seq, line: buffer.toString('utf8') };
  }

  ack(seq: number) {
    if (seq <= this.meta.acked) return;
    this.meta.acked = Math.min(seq, this.meta.lastSeq);
    this.dropAcked();
    this.saveMeta();
  }

  /** Over the cap: forgets the oldest lines down to three quarters of it, as if acknowledged. */
  private dropOldest() {
    const keepFrom = this.size - (MAX_JOURNAL_BYTES * 3) / 4;
    const last = this.entries.findLast((entry) => entry.offset < keepFrom);
    if (last) this.meta.acked = Math.max(this.meta.acked, last.seq);
    this.dropAcked(true);
    this.saveMeta();
  }

  private dropAcked(force = false) {
    const count = this.entries.findIndex((entry) => entry.seq > this.meta.acked);
    const dropped = count === -1 ? this.entries.length : count;
    const offset = dropped === this.entries.length ? this.size : this.entries[dropped].offset;
    if (dropped === 0 || (!force && offset < COMPACT_BYTES && dropped < COMPACT_LINES)) return;
    const rest = Buffer.alloc(this.size - offset);
    if (rest.length > 0) readSync(this.fd, rest, 0, rest.length, offset);
    // the new file is written while the old one stays open: when anything fails, the old one is kept, fd open on it
    const temporary = `${this.file}.${process.pid}.tmp`;
    try {
      writeFileSync(temporary, rest, { mode: 0o600 });
    } catch {
      rmSync(temporary, { force: true });
      return;
    }
    closeSync(this.fd);
    let moved = false;
    try {
      renameSync(temporary, this.file);
      moved = true;
    } catch {
      rmSync(temporary, { force: true });
    } finally {
      this.fd = openSync(this.file, 'a+', 0o600);
    }
    if (!moved) return;
    this.entries = this.entries.slice(dropped).map((entry) => ({ ...entry, offset: entry.offset - offset }));
    this.size = rest.length;
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    closeSync(this.fd);
  }

  /** Closes and deletes both files. */
  remove() {
    this.close();
    for (const file of [this.file, this.metaFile]) if (existsSync(file)) rmSync(file, { force: true });
  }
}
