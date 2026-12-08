// What Claude Code spent on this computer, read from its own transcripts (<home>/.claude/projects/**/*.jsonl, the
// sub-agents' under <session>/subagents/) and cached in OFFICE_DIR/usage-cache.json. The files only grow, so each is
// read once from where the last scan stopped; a file that shrank or was replaced is read again from its start.
// The page prices the tokens (shared/usage.ts): this file only counts them, by hour, model and project, with the
// prompt cache rebuilds of each main conversation (shared/cache.ts), followed answer after answer.
import { readFileSync, type Dirent } from 'node:fs';
import { open, readdir, rename, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { addRequest, cacheRequest, parseCache } from '../shared/cache.ts';
import type { CacheRequest, SessionCache } from '../shared/protocol.ts';
import {
  HOUR_MS, RECENT_HOURS, USAGE_DAYS, addTokens, dayOf, type ActiveHour, type ConversationSpan, type CostReport, type ModelDay, type ModelHour, type ProjectDay, type RebuildDay, type Tokens,
} from '../shared/usage.ts';
import { asJson, isJson, type Json, asNumber, asString } from './json.ts';

/** Bump when the cache's format changes: an older cache is then dropped and rebuilt. */
const CACHE_VERSION = 2;
const FRESH_MS = 60_000;
const CHUNK = 4 * 1024 * 1024;
/** How many (message id | request id) keys a file remembers: enough to recognize a message cut by the end of the last read. */
const RECENT_KEYS = 50;
const DAY_MS = 86_400_000;

/** The tokens of one hour for one model, as [input, output, cacheWrite5m, cacheWrite1h, cacheRead], and its answers. */
interface Bucket { hour: number; model: string; fast: boolean; tokens: number[]; turns: number }
/** The prompt cache rebuilds of one hour for one model: how many, and what they cost above reading (dollars). */
interface RebuildBucket { hour: number; model: string; count: number; usd: number }

/** The tokens of an answer's usage (`message.usage` in the stream and the transcripts), and whether fast mode served it. */
export function answerUsage(usage: Json): { tokens: Tokens; fast: boolean } {
  const split = asJson(usage.cache_creation);
  const splitKnown = Object.keys(split).length > 0;
  return {
    tokens: {
      input: asNumber(usage.input_tokens), output: asNumber(usage.output_tokens), cacheRead: asNumber(usage.cache_read_input_tokens),
      cacheWrite5m: splitKnown ? asNumber(split.ephemeral_5m_input_tokens) : asNumber(usage.cache_creation_input_tokens),
      cacheWrite1h: splitKnown ? asNumber(split.ephemeral_1h_input_tokens) : 0,
    },
    fast: usage.speed === 'fast',
  };
}

/** How many answer ids a CacheTrail remembers: an answer's blocks come one after the other. */
export const TRAIL_IDS = 20;

/**
 * A transcript's main conversation (sub-agents left out) followed entry after entry, for its prompt cache: the cache
 * so far, when the last entry was written (a request is sent just after the entry before its answer), a compaction
 * waiting for the next answer, and the last answers' ids (Claude Code writes an answer once per block).
 */
export interface CacheTrail { cache?: SessionCache; lastAt: number; compacted: boolean; answered: string[] }

export const newTrail = (): CacheTrail => ({ lastAt: 0, compacted: false, answered: [] });

/** Follows one transcript entry: the request it adds to the cache when it is a new answer of the main conversation, else null. */
export function followRecord(trail: CacheTrail, record: Json): CacheRequest | null {
  if (record.isSidechain === true) return null;
  const time = Date.parse(asString(record.timestamp));
  const message = asJson(record.message);
  const usage = asJson(message.usage);
  const model = asString(message.model);
  const id = asString(message.id);
  let added: CacheRequest | null = null;
  if (record.type === 'system' && record.subtype === 'compact_boundary') {
    trail.compacted = true;
  } else if (record.type === 'assistant' && model && model !== '<synthetic>' && Object.keys(usage).length && !(id && trail.answered.includes(id))) {
    if (id) trail.answered = [...trail.answered, id].slice(-TRAIL_IDS);
    const { tokens, fast } = answerUsage(usage);
    const at = trail.lastAt || (Number.isNaN(time) ? 0 : time);
    trail.cache = addRequest(trail.cache, cacheRequest(model, tokens, at, fast), trail.compacted ? 'compact' : undefined);
    trail.compacted = false;
    added = trail.cache.requests.at(-1) ?? null;
  }
  if (!Number.isNaN(time)) trail.lastAt = time;
  return added;
}

/** What one transcript file adds up to. `offset`: how far it was read (after its last complete line). */
interface FileTotals {
  size: number; mtimeMs: number; ino: number; offset: number;
  sessionId: string; project: string;
  /** keyed by hour (ms) | model | fast */
  buckets: Map<string, Bucket>;
  /** the minutes (epoch minutes) in which something was written */
  minutes: Set<number>;
  recent: string[];
  /** the cache rebuilds, keyed by hour (ms) | model */
  rebuilds: Map<string, RebuildBucket>;
  /** where its main conversation's cache stands; none for a sub-agent's file */
  trail?: CacheTrail;
}

const emptyTotals = (sessionId: string): FileTotals => ({ size: 0, mtimeMs: 0, ino: 0, offset: 0, sessionId, project: '', buckets: new Map(), minutes: new Set(), recent: [], rebuilds: new Map() });
/** A sub-agent's transcript (<session>/subagents/agent-<id>.jsonl) has a cache of its own, not the conversation's. */
const isSubagentFile = (file: string) => path.basename(path.dirname(file)) === 'subagents';
const tokensOf = (list: number[]): Tokens => ({ input: list[0], output: list[1], cacheWrite5m: list[2], cacheWrite1h: list[3], cacheRead: list[4] });
const startOfDay = (time: number) => { const date = new Date(time); return new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime(); };
const nextTurn = () => new Promise<void>((resolve) => setImmediate(resolve));

/** Adds `row` to the one of `rows` under `key`: its tokens, and its answers when it counts them; a new key takes the row. */
function tally<T extends { tokens: Tokens; turns?: number }>(rows: Map<string, T>, key: string, row: T) {
  const known = rows.get(key);
  if (!known) { rows.set(key, row); return; }
  known.tokens = addTokens(known.tokens, row.tokens);
  if (known.turns !== undefined) known.turns += row.turns ?? 0;
}

/** The string value of `"name":"` in a JSON line, found without decoding the whole line (lines can be megabytes). */
function stringField(line: Buffer, marker: Buffer): string | null {
  const at = line.indexOf(marker);
  if (at === -1) return null;
  const from = at + marker.length;
  const end = line.indexOf(0x22, from);
  return end === -1 ? null : line.toString('utf8', from, end);
}
const TIMESTAMP = Buffer.from('"timestamp":"');
const SESSION_ID = Buffer.from('"sessionId":"');
const CWD = Buffer.from('"cwd":"');
const USAGE = Buffer.from('"usage"');
const COMPACT = Buffer.from('"compact_boundary"');
const SIDECHAIN = Buffer.from('"isSidechain":true');

/** Adds the rebuild of a request, if it is one, to a file's totals. */
function addRebuild(totals: FileTotals, request: CacheRequest | null, time: number) {
  if (!request?.rebuild) return;
  const hour = Math.floor(time / 3_600_000) * 3_600_000;
  const id = `${hour}|${request.model}`;
  const bucket = totals.rebuilds.get(id) ?? { hour, model: request.model, count: 0, usd: 0 };
  bucket.count += 1;
  bucket.usd += request.rebuildUsd ?? 0;
  totals.rebuilds.set(id, bucket);
}

/** Adds one transcript line to a file's totals. A line that is not what we look for, or broken, adds nothing. */
function addLine(totals: FileTotals, line: Buffer, earliest: number) {
  const stamp = stringField(line, TIMESTAMP);
  const time = stamp ? Date.parse(stamp) : NaN;
  if (Number.isNaN(time) || time < earliest) return;
  totals.minutes.add(Math.floor(time / 60_000));
  if (!totals.project) totals.project = stringField(line, CWD) ?? '';
  if (totals.sessionId === '') totals.sessionId = stringField(line, SESSION_ID) ?? '';
  if (line.indexOf(USAGE) === -1 && line.indexOf(COMPACT) === -1) {
    // only its time matters to the cache: the next request was sent after it
    if (totals.trail && line.indexOf(SIDECHAIN) === -1) totals.trail.lastAt = time;
    return;
  }
  let record: Json;
  try { record = asJson(JSON.parse(line.toString('utf8'))); } catch { return; }
  if (totals.trail) addRebuild(totals, followRecord(totals.trail, record), time);
  if (record.type !== 'assistant') return;
  const message = asJson(record.message);
  const usage = asJson(message.usage);
  const model = asString(message.model);
  if (!model || model === '<synthetic>' || Object.keys(usage).length === 0) return;
  const key = `${asString(message.id)}|${asString(record.requestId)}`;
  if (key !== '|') {
    if (totals.recent.includes(key)) return;
    totals.recent.push(key);
    if (totals.recent.length > RECENT_KEYS) totals.recent.shift();
  }
  const { tokens, fast } = answerUsage(usage);
  const hour = Math.floor(time / HOUR_MS) * HOUR_MS;
  const id = `${hour}|${model}|${fast ? 1 : 0}`;
  let bucket = totals.buckets.get(id);
  if (!bucket) { bucket = { hour, model, fast, tokens: [0, 0, 0, 0, 0], turns: 0 }; totals.buckets.set(id, bucket); }
  bucket.tokens[0] += tokens.input;
  bucket.tokens[1] += tokens.output;
  bucket.tokens[2] += tokens.cacheWrite5m;
  bucket.tokens[3] += tokens.cacheWrite1h;
  bucket.tokens[4] += tokens.cacheRead;
  bucket.turns += 1;
}

/** Reads the complete lines of `file` from `totals.offset` on, and moves the offset after the last one. */
async function readFrom(file: string, totals: FileTotals, earliest: number) {
  const handle = await open(file, 'r');
  try {
    const buffer = Buffer.allocUnsafe(CHUNK);
    let pending: Buffer[] = [];
    let pendingLength = 0;
    let position = totals.offset;
    for (;;) {
      const { bytesRead } = await handle.read(buffer, 0, CHUNK, position);
      if (bytesRead === 0) break;
      position += bytesRead;
      const data = buffer.subarray(0, bytesRead);
      let start = 0;
      for (let end = data.indexOf(0x0a); end !== -1; end = data.indexOf(0x0a, start)) {
        const line = pendingLength ? Buffer.concat([...pending, data.subarray(start, end)]) : data.subarray(start, end);
        pending = [];
        pendingLength = 0;
        if (line.length) addLine(totals, line, earliest);
        start = end + 1;
      }
      // the end of the chunk is the start of a line still being written: kept (copied, the buffer is reused) for the next chunk
      if (start < bytesRead) {
        pending.push(Buffer.from(data.subarray(start)));
        pendingLength += bytesRead - start;
      }
      totals.offset = position - pendingLength;
    }
  } finally { await handle.close(); }
}

/** Every `.jsonl` file under `folder`, whatever the depth; an unreadable folder is skipped. */
async function transcriptFiles(folder: string): Promise<string[]> {
  const found: string[] = [];
  let entries: Dirent[];
  try { entries = await readdir(folder, { withFileTypes: true }); } catch { return found; }
  for (const entry of entries) {
    const child = path.join(folder, entry.name);
    if (entry.isDirectory()) found.push(...await transcriptFiles(child));
    else if (entry.isFile() && entry.name.endsWith('.jsonl')) found.push(child);
  }
  return found;
}

interface UsageOptions { home: string; cacheFile: string; log: (message: string, error?: unknown) => void; now?: () => number }

export class UsageLedger {
  private options: UsageOptions;
  private files = new Map<string, FileTotals>();
  private running: Promise<CostReport> | null = null;
  private scannedAt = 0;
  private built: CostReport | null = null;
  private changed = false;

  constructor(options: UsageOptions) {
    this.options = options;
    this.load();
  }

  private now() { return this.options.now ? this.options.now() : Date.now(); }

  /** The last report built, flagged as scanning while a scan runs; null before the first one (no cache either). */
  current(): CostReport | null {
    if (!this.built && this.files.size) this.built = this.build();
    return this.built && { ...this.built, scanning: this.running !== null };
  }

  /** True when `report(fresh)` will have to read the transcripts first. */
  needsScan(fresh: boolean): boolean {
    return this.running !== null || fresh || this.now() - this.scannedAt >= FRESH_MS;
  }

  /** The report: the last one when its scan ended less than a minute ago (unless `fresh`), else after a new scan. Calls during a scan share it. */
  report(fresh = false): Promise<CostReport> {
    if (this.running) return this.running;
    if (!fresh && this.built && this.now() - this.scannedAt < FRESH_MS) return Promise.resolve({ ...this.built, scanning: false });
    this.running = this.scan().finally(() => { this.running = null; });
    return this.running;
  }

  private async scan(): Promise<CostReport> {
    const now = this.now();
    const earliest = startOfDay(now - (USAGE_DAYS + 1) * DAY_MS);
    const seen = new Set<string>();
    for (const file of await transcriptFiles(path.join(this.options.home, '.claude', 'projects'))) {
      seen.add(file);
      try { await this.scanFile(file, earliest); } catch (error) { this.options.log(`usage: ${path.basename(file)} skipped`, error); }
      await nextTurn();
    }
    this.prune(earliest, seen);
    this.scannedAt = this.now();
    this.built = this.build();
    if (this.changed) {
      this.changed = false;
      await this.save();
    }
    return this.built;
  }

  private async scanFile(file: string, earliest: number) {
    const info = await stat(file);
    let totals = this.files.get(file);
    if (totals && totals.size === info.size && totals.mtimeMs === info.mtimeMs && totals.ino === info.ino) return;
    this.changed = true;
    // shrunk, replaced or touched back in time: what was counted from it is dropped and it is read again
    if (!totals || info.size < totals.offset || info.ino !== totals.ino || info.mtimeMs < totals.mtimeMs) {
      totals = emptyTotals('');
      this.files.set(file, totals);
    }
    if (!totals.trail && !isSubagentFile(file)) totals.trail = newTrail();
    totals.ino = info.ino;
    await readFrom(file, totals, earliest);
    totals.size = info.size;
    totals.mtimeMs = info.mtimeMs;
    if (totals.sessionId === '') totals.sessionId = path.basename(file, '.jsonl');
  }

  /** Forgets what is older than the report needs, and the files that are gone with nothing left in them. */
  private prune(earliest: number, onDisk: ReadonlySet<string>) {
    const earliestMinute = Math.floor(earliest / 60_000);
    for (const [file, totals] of this.files) {
      const before = totals.buckets.size + totals.minutes.size + totals.rebuilds.size;
      for (const [id, bucket] of totals.buckets) if (bucket.hour < earliest) totals.buckets.delete(id);
      for (const minute of totals.minutes) if (minute < earliestMinute) totals.minutes.delete(minute);
      for (const [id, bucket] of totals.rebuilds) if (bucket.hour < earliest) totals.rebuilds.delete(id);
      if (totals.buckets.size + totals.minutes.size + totals.rebuilds.size !== before) this.changed = true;
      if (!onDisk.has(file) && totals.buckets.size === 0 && totals.minutes.size === 0) {
        this.files.delete(file);
        this.changed = true;
      }
    }
  }

  private build(): CostReport {
    const now = this.now();
    const firstDay = dayOf(startOfDay(now - (USAGE_DAYS - 1) * DAY_MS));
    const firstTime = startOfDay(now - (USAGE_DAYS - 1) * DAY_MS);
    const models = new Map<string, ModelDay>();
    const projects = new Map<string, ProjectDay>();
    const recent = new Map<string, ModelHour>();
    // the current hour and the ones before it, as the buckets are cut (whole hours since the epoch)
    const firstHour = Math.floor(now / HOUR_MS) * HOUR_MS - (RECENT_HOURS - 1) * HOUR_MS;
    const rebuilds = new Map<string, RebuildDay>();
    const sessions = new Map<string, { project: string; minutes: Set<number> }>();
    for (const totals of this.files.values()) {
      for (const bucket of totals.buckets.values()) {
        const day = dayOf(bucket.hour);
        if (day < firstDay) continue;
        const tokens = tokensOf(bucket.tokens);
        const fast = bucket.fast ? { fast: true as const } : {};
        const { model, turns } = bucket;
        tally(models, `${day}|${model}|${bucket.fast}`, { day, model, ...fast, tokens, turns });
        tally(projects, `${day}|${totals.project}|${model}|${bucket.fast}`, { day, project: totals.project, model, ...fast, tokens });
        if (bucket.hour >= firstHour) tally(recent, `${bucket.hour}|${totals.project}|${model}|${bucket.fast}`, { hour: bucket.hour, project: totals.project, model, ...fast, tokens, turns });
      }
      for (const bucket of totals.rebuilds.values()) {
        const day = dayOf(bucket.hour);
        if (day < firstDay) continue;
        const key = `${day}|${totals.project}|${bucket.model}`;
        const row = rebuilds.get(key);
        if (row) { row.count += bucket.count; row.usd += bucket.usd; }
        else rebuilds.set(key, { day, project: totals.project, model: bucket.model, count: bucket.count, usd: bucket.usd });
      }
      // a conversation's minutes are the union over its main file and its sub-agents' files
      const session = sessions.get(totals.sessionId) ?? { project: '', minutes: new Set<number>() };
      sessions.set(totals.sessionId, session);
      if (!session.project) session.project = totals.project;
      for (const minute of totals.minutes) if (minute * 60_000 >= firstTime) session.minutes.add(minute);
    }
    const hours = new Map<string, ActiveHour>();
    const conversations: ConversationSpan[] = [];
    for (const [id, session] of sessions) {
      if (session.minutes.size === 0) continue;
      const days = new Set<string>();
      let start = Infinity;
      let end = 0;
      for (const minute of session.minutes) {
        const date = new Date(minute * 60_000);
        const day = dayOf(minute * 60_000);
        days.add(day);
        start = Math.min(start, minute);
        end = Math.max(end, minute);
        const hourKey = `${day}|${date.getHours()}`;
        const hour = hours.get(hourKey);
        if (hour) hour.minutes += 1;
        else hours.set(hourKey, { day, hour: date.getHours(), minutes: 1 });
      }
      conversations.push({ id, project: session.project, start: start * 60_000, end: end * 60_000, minutes: session.minutes.size, days: [...days].sort() });
    }
    conversations.sort((a, b) => b.end - a.end);
    return { generatedAt: now, scanning: false, models: [...models.values()], projects: [...projects.values()], recent: [...recent.values()], hours: [...hours.values()], conversations, rebuilds: [...rebuilds.values()] };
  }

  private load() {
    try {
      const raw = asJson(JSON.parse(readFileSync(this.options.cacheFile, 'utf8')));
      if (raw.version !== CACHE_VERSION) return;
      for (const [file, value] of Object.entries(asJson(raw.files))) {
        const entry = asJson(value);
        const totals = emptyTotals(asString(entry.sessionId));
        totals.size = asNumber(entry.size);
        totals.mtimeMs = asNumber(entry.mtimeMs);
        totals.ino = asNumber(entry.ino);
        totals.offset = asNumber(entry.offset);
        totals.project = asString(entry.project);
        totals.recent = Array.isArray(entry.recent) ? entry.recent.filter((key): key is string => typeof key === 'string') : [];
        totals.minutes = new Set(Array.isArray(entry.minutes) ? entry.minutes.filter((minute): minute is number => typeof minute === 'number') : []);
        for (const row of Array.isArray(entry.buckets) ? entry.buckets : []) {
          if (!Array.isArray(row) || row.length !== 9) continue;
          const [hour, model, fast, ...rest] = row as [number, string, number, ...number[]];
          totals.buckets.set(`${hour}|${model}|${fast}`, { hour, model, fast: fast === 1, tokens: rest.slice(0, 5), turns: rest[5] });
        }
        for (const row of Array.isArray(entry.rebuilds) ? entry.rebuilds : []) {
          if (!Array.isArray(row) || row.length !== 4) continue;
          const [hour, model, count, usd] = row as [number, string, number, number];
          if (![hour, count, usd].every((value) => Number.isFinite(value) && value >= 0) || typeof model !== 'string') continue;
          totals.rebuilds.set(`${hour}|${model}`, { hour, model, count, usd });
        }
        if (isJson(entry.trail)) {
          const trail = entry.trail;
          totals.trail = {
            cache: parseCache(trail.cache), lastAt: asNumber(trail.lastAt), compacted: trail.compacted === true,
            answered: Array.isArray(trail.answered) ? trail.answered.filter((id): id is string => typeof id === 'string') : [],
          };
        }
        this.files.set(file, totals);
      }
    } catch { /* missing or unreadable: everything is read again */ }
  }

  private async save() {
    const files: Record<string, unknown> = {};
    for (const [file, totals] of this.files) {
      files[file] = {
        size: totals.size, mtimeMs: totals.mtimeMs, ino: totals.ino, offset: totals.offset, sessionId: totals.sessionId, project: totals.project,
        recent: totals.recent, minutes: [...totals.minutes].sort((a, b) => a - b),
        buckets: [...totals.buckets.values()].map((bucket) => [bucket.hour, bucket.model, bucket.fast ? 1 : 0, ...bucket.tokens, bucket.turns]),
        rebuilds: [...totals.rebuilds.values()].map((bucket) => [bucket.hour, bucket.model, bucket.count, bucket.usd]),
        // the last request is all the next one is compared with
        ...(totals.trail ? { trail: { ...totals.trail, cache: totals.trail.cache && { ...totals.trail.cache, requests: totals.trail.cache.requests.slice(-1) } } } : {}),
      };
    }
    const temporary = `${this.options.cacheFile}.${process.pid}.${Date.now()}.tmp`;
    try {
      await writeFile(temporary, JSON.stringify({ version: CACHE_VERSION, files }), { mode: 0o600 });
      await rename(temporary, this.options.cacheFile);
    } catch (error) { this.options.log('usage: cache not saved', error); }
  }
}
