// The proofs of a turn: a few pictures of what the session's own browser showed while the turn ran, taken once a page
// has loaded and once the agent has clicked or typed (server/browser.ts), kept with the thread (OFFICE_DIR/attachments,
// named by an event `proofs` after the turn's end) and copied where the session's agent can read them
// (OFFICE_DIR/uploads/proofs/<session>/<turn>/, which every session may read), so it can mention them.
//
// Never the shared browser (other owners' tabs, the user's own accounts), never a page of a kept site, never a page the
// user is typing in, and none for a while after `os-secret type` put a key in a field (see ProofRecorder.secretTyped).
// Kept Preferences.proofDays days, then swept with the attachments (expiredProofs, sweepAgentProofs).
import { mkdir, readdir, rm, stat, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { laneOf, SHARED_LANE } from '../shared/browser.ts';
import type { LoggedEvent, ProofCapture } from '../shared/protocol.ts';
import { eachLogLine, storeBytes } from './attachments.ts';
import { asJson } from './json.ts';
import { hostOf, isKept } from './shared-browser.ts';

/** The most pictures kept for one turn: past it, the last one is replaced, so the turn's end is always there. */
export const MAX_PROOFS = 12;
/** How long after a page loaded or the agent acted the picture is taken: the page settles first, and a burst of actions makes one picture. */
export const SETTLE_MS = 800;
/** No picture this long after `os-secret type`: the field and the next page may still show what was typed. */
export const SECRET_QUIET_MS = 30_000;
/** Two pictures of the same page whose JPEG sizes differ by less than this share are taken as the same picture. */
const NEAR_SIZE = 0.015;
const DAY_MS = 24 * 60 * 60 * 1000;

/** A picture as taken: its JPEG bytes, the address of its page, and when it was asked for. */
export interface Shot { data: Buffer; url: string; at: number }

export const proofsFolder = (dataDir: string) => path.join(dataDir, 'uploads', 'proofs');

/** The page's path, as the thread shows it: no host, query nor fragment (a query can hold a token). */
export function proofPath(url: string): string {
  try {
    const at = new URL(url);
    return /^https?:$/.test(at.protocol) ? at.pathname || '/' : '';
  } catch { return ''; }
}

/** Whether two pictures show the same thing: the same page, and the same bytes or nearly the same size. */
export function nearlySame(a: Shot, b: Shot): boolean {
  if (proofPath(a.url) !== proofPath(b.url)) return false;
  return a.data.equals(b.data) || Math.abs(a.data.length - b.data.length) <= NEAR_SIZE * Math.max(a.data.length, b.data.length);
}

/** The turn's pictures with `shot`: left out when it shows what the last one shows; past `max`, in place of the last. */
export function keepShot(kept: readonly Shot[], shot: Shot, max = MAX_PROOFS): Shot[] {
  const last = kept.at(-1);
  if (last && nearlySame(last, shot)) return [...kept];
  if (kept.length >= max) return [...kept.slice(0, max - 1), shot];
  return [...kept, shot];
}

/**
 * Whether a picture of `url` in the browser `browser` (shared/browser.ts browserId) may be taken: a web page of the
 * session's own browser or of its testers', on no kept site, while the user does not type in it.
 */
export function mayCapture(browser: string, url: string, keptSites: readonly string[], typing: boolean): boolean {
  if (laneOf(browser) === SHARED_LANE || typing || !proofPath(url)) return false;
  return !isKept(hostOf(url), keptSites);
}

export interface ProofRecorderDeps {
  /** Preferences.keepProofs */
  enabled: () => boolean;
  /** whether the session's turn runs */
  working: (sessionId: string) => boolean;
  now?: () => number;
}

/** The pictures of each session's running turn, gathered until its end. */
export class ProofRecorder {
  private readonly turns = new Map<string, Shot[]>();
  /** the last `os-secret type` of each session, and whether its field may show the key (`--any-field`) */
  private readonly secrets = new Map<string, { at: number; shown: boolean }>();
  private readonly deps: ProofRecorderDeps;

  constructor(deps: ProofRecorderDeps) {
    this.deps = deps;
  }

  private now() { return (this.deps.now ?? Date.now)(); }

  /** Whether a picture asked for at `at` may be kept: none within SECRET_QUIET_MS of a key typed, before or after. */
  private quiet(sessionId: string, at: number): boolean {
    const secret = this.secrets.get(sessionId);
    return !!secret && (secret.shown || secret.at >= at - SECRET_QUIET_MS);
  }

  /** Whether a picture of the session's browser is wanted now. */
  wanted(sessionId: string): boolean {
    return this.deps.enabled() && this.deps.working(sessionId) && !this.quiet(sessionId, this.now());
  }

  /**
   * `os-secret type` put a key in a field of the session's browser: no picture for SECRET_QUIET_MS, and with `anyField`
   * (a field that may show it) none until the browser has loaded another page past that time.
   */
  secretTyped(sessionId: string, anyField: boolean) {
    const before = this.secrets.get(sessionId);
    this.secrets.set(sessionId, { at: this.now(), shown: anyField || (before?.shown ?? false) });
  }

  /** The session's browser loaded a page: a field that showed a key is gone with the one before, once the quiet time is over. */
  loaded(sessionId: string) {
    const secret = this.secrets.get(sessionId);
    if (secret?.shown && this.now() - secret.at > SECRET_QUIET_MS) this.secrets.set(sessionId, { at: secret.at, shown: false });
  }

  offer(sessionId: string, shot: Shot) {
    if (!this.deps.enabled() || !this.deps.working(sessionId) || this.quiet(sessionId, shot.at)) return;
    this.turns.set(sessionId, keepShot(this.turns.get(sessionId) ?? [], shot));
  }

  /** The turn ended: its pictures, handed once. */
  finish(sessionId: string): Shot[] {
    const shots = this.turns.get(sessionId) ?? [];
    this.turns.delete(sessionId);
    return shots;
  }

  forget(sessionId: string) {
    this.turns.delete(sessionId);
    this.secrets.delete(sessionId);
  }
}

/** The pictures stored under /attachments/ (attachments.ts storeBytes), as the thread names them. */
export function storeProofs(attachments: string, shots: readonly Shot[]): ProofCapture[] {
  return shots.map((shot) => ({ stored: storeBytes(attachments, shot.data, 'jpg'), at: shot.at, path: proofPath(shot.url) }));
}

const clock = (at: number) => new Date(at).toTimeString().slice(0, 8);

/**
 * The turn's pictures copied for the session's agent, in a folder of their own with an index.md (time, page path,
 * file), so it can mention them; returns that folder.
 */
export async function writeAgentProofs(folder: string, sessionId: string, captures: readonly ProofCapture[], shots: readonly Shot[], endedAt: number): Promise<string> {
  const turn = path.join(folder, sessionId, new Date(endedAt).toISOString().replace(/[:.]/g, '-'));
  await mkdir(turn, { recursive: true, mode: 0o700 });
  const files = captures.map((_, index) => `${String(index + 1).padStart(2, '0')}.jpg`);
  await Promise.all(shots.map((shot, index) => writeFile(path.join(turn, files[index]), shot.data, { mode: 0o600 })));
  const lines = captures.map((capture, index) => `- ${clock(capture.at)} · ${capture.path} · ${files[index]}`);
  await writeFile(path.join(turn, 'index.md'), `# Browser captures of the turn\n\n${lines.join('\n')}\n`, { mode: 0o600 });
  return turn;
}

/** The stored names of the pictures older than `days` that no fresher turn names too. */
export async function expiredProofs(logsDir: string, days: number, now = Date.now()): Promise<Set<string>> {
  const old = new Set<string>();
  const fresh = new Set<string>();
  await eachLogLine(logsDir, (line) => {
    if (!line.includes('"k":"proofs"')) return;
    let logged: LoggedEvent;
    try { logged = JSON.parse(line) as LoggedEvent; } catch { return; }
    if (logged.ev?.k !== 'proofs' || !Array.isArray(logged.ev.captures)) return;
    for (const capture of logged.ev.captures.map(asJson)) {
      if (typeof capture.stored !== 'string') continue;
      const at = typeof capture.at === 'number' ? capture.at : logged.at;
      (now - at > days * DAY_MS ? old : fresh).add(capture.stored);
    }
  });
  for (const name of fresh) old.delete(name);
  return old;
}

/** Removes the agents' copies of the turns older than `days`, and the sessions' folders left empty. */
export async function sweepAgentProofs(folder: string, days: number, now = Date.now()): Promise<number> {
  let removed = 0;
  for (const session of await readdir(folder).catch(() => [] as string[])) {
    const sessionFolder = path.join(folder, session);
    const turns = await readdir(sessionFolder).catch(() => [] as string[]);
    for (const turn of turns) {
      const turnFolder = path.join(sessionFolder, turn);
      if (now - (await stat(turnFolder)).mtimeMs <= days * DAY_MS) continue;
      await rm(turnFolder, { recursive: true, force: true });
      removed++;
    }
    if (!(await readdir(sessionFolder).catch(() => [''])).length) await rm(sessionFolder, { recursive: true, force: true });
  }
  return removed;
}
