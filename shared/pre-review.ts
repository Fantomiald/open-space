// The pre-review: once a session changed files or linked a pull request, another agent reads the diff, read only, and
// says how risky it looks with a few points, before the user reads it (server/pre-review.ts). What is shared with the
// page: the settings, the result kept on the session, and the pure rules (who reviews, when, how its answer is read).
import { BUILT_IN_CLIS, type Provider, isWorkerCli } from './providers.ts';

/** In the order the settings show them. */
export const PRE_REVIEW_WHEN = ['never', 'onDemand', 'onPullRequest', 'turnEnd'] as const;
export type PreReviewWhen = (typeof PRE_REVIEW_WHEN)[number];
/**
 * Who reviews: Claude (a fresh `claude -p` on Opus, read only, even for a session that runs on Claude), another agent,
 * or `auto`: Claude when it is there, else Codex, else the first agent ready that did not write the code.
 */
export type PreReviewer = Provider | 'auto';
/** The cost caps offered, in dollars per review. */
export const PRE_REVIEW_CAPS = [0.1, 0.2, 0.5, 1] as const;

/** Settings > Review and pull requests > Pre-review (Preferences.preReview); absent from a file: these defaults. Each review costs money: none starts by itself until the user says so. */
export interface PreReviewSettings { when: PreReviewWhen; reviewer: PreReviewer; capUsd: number }
export const DEFAULT_PRE_REVIEW: PreReviewSettings = { when: 'onDemand', reviewer: 'claude', capUsd: 0.2 };

export const RISKS = ['low', 'medium', 'high'] as const;
export type Risk = (typeof RISKS)[number];
/** How many points a review keeps, and how long each may be. */
export const MAX_POINTS = 5;
export const MAX_POINT_TEXT = 400;
const MAX_PATH = 300;
const MAX_NOTE = 300;

/** One thing the reviewer flags: what, and where in the new file when it said so. */
export interface PreReviewPoint { text: string; path?: string; line?: number }

/** The pull request a pre-review read the diff of, against its base, at that head commit ('' when the forge gives none). */
export interface PreReviewPullRequest { url: string; number: number; head: string }

/**
 * The pre-review of a pull request, kept on its link (PullRequestLink.preReview): which one in the session's thread, the
 * head commit it read (a pull request is reviewed once per head), and what it came to.
 */
export interface PullRequestPreReview { id: string; head: string; status: PreReview['status']; risk?: Risk; points: number }

/**
 * A pre-review of a session's changes since the one before. `running` while the reviewer reads; `capped` when it was
 * stopped at the cost cap (what it said by then is kept); `failed` with a quiet `note`. The counts are those of the
 * diff it was given; `covered`: each file of the session as it was then, by a hash of its diff, so that the next one
 * only reads what moved since.
 */
export interface PreReview {
  id: string;
  by: Provider;
  at: number;
  /** the session's turn it reviewed */
  turn: number;
  status: 'running' | 'done' | 'capped' | 'failed';
  risk?: Risk;
  points: PreReviewPoint[];
  /** in dollars, when the agent says what it spent (Codex does not) */
  costUsd?: number;
  added: number;
  removed: number;
  files: number;
  /** the diff was longer than what the reviewer was given: only its start was read */
  cut?: true;
  note?: string;
  covered?: Record<string, string>;
  /** a pull request's diff it read, instead of the session's uncommitted changes */
  pullRequest?: PreReviewPullRequest;
}

/**
 * The changes of a session the user has not looked at yet (SessionInfo.review): what its diff holds now, how many of
 * its turns changed files since the user last opened the diff or wrote to it, and the highest risk a pre-review saw
 * in them. Absent: nothing to read.
 */
export interface ReviewMark { added: number; removed: number; files: number; turns: number; since: number; risk?: Risk }

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const isProvider = (value: unknown): value is Provider => value === 'claude' || isWorkerCli(value);
const count = (value: unknown) => (typeof value === 'number' && Number.isInteger(value) && value >= 0 ? value : 0);

/** The pre-review settings found in untrusted JSON, each field missing or wrong taking its default; null when it is no object. */
export function parsePreReviewSettings(raw: unknown): PreReviewSettings | null {
  if (!isObject(raw)) return null;
  const when = PRE_REVIEW_WHEN.find((each) => each === raw.when) ?? DEFAULT_PRE_REVIEW.when;
  const reviewer = raw.reviewer === 'auto' || isProvider(raw.reviewer) ? raw.reviewer : DEFAULT_PRE_REVIEW.reviewer;
  const capUsd = PRE_REVIEW_CAPS.find((cap) => cap === raw.capUsd) ?? DEFAULT_PRE_REVIEW.capUsd;
  return { when, reviewer, capUsd };
}

/**
 * Who reviews a session that runs on `author`: the agent chosen when it is ready, else Claude, else Codex, else the
 * first agent ready in the registry's order, else one the user added. Another agent than Claude never reviews its own session; Claude may, as a
 * separate read-only process. Null when nobody is ready.
 */
export function pickReviewer(choice: PreReviewer, author: Provider, ready: readonly Provider[]): Provider | null {
  const can = (cli: Provider) => ready.includes(cli) && (cli === 'claude' || cli !== author);
  if (choice !== 'auto' && can(choice)) return choice;
  return (['claude', ...BUILT_IN_CLIS, ...ready] as const).find(can) ?? null;
}

export type PreReviewCause = 'turnEnd' | 'pullRequest' | 'demand';
export type PreReviewRefusal = 'off' | 'notNow' | 'nothingNew' | 'running' | 'noReviewer' | 'untrusted' | 'automated';

/**
 * Whether a pre-review starts. At a turn's end, or once a pull request is linked, only when the settings say so, and
 * never for a session started by a trigger or kept hidden (nobody reads it); asked by the user whenever the settings do
 * not turn it off. Always: something to read, none running, a reviewer ready, a trusted folder.
 */
export function preReviewStarts(input: { when: PreReviewWhen; cause: PreReviewCause; changedFiles: number; running: boolean; reviewer: Provider | null; untrusted: boolean; automated: boolean }): { start: true } | { start: false; why: PreReviewRefusal } {
  if (input.when === 'never') return { start: false, why: 'off' };
  if (input.cause === 'turnEnd' && input.when !== 'turnEnd') return { start: false, why: 'notNow' };
  if (input.cause === 'pullRequest' && input.when !== 'onPullRequest') return { start: false, why: 'notNow' };
  if (input.cause !== 'demand' && input.automated) return { start: false, why: 'automated' };
  if (input.untrusted) return { start: false, why: 'untrusted' };
  if (input.running) return { start: false, why: 'running' };
  if (input.changedFiles === 0) return { start: false, why: 'nothingNew' };
  if (!input.reviewer) return { start: false, why: 'noReviewer' };
  return { start: true };
}

/** A short hash of a text (FNV-1a, 32 bits, hex): enough to tell whether a file's diff moved. */
export function textHash(text: string): string {
  let hash = 0x811c9dc5;
  for (let index = 0; index < text.length; index++) {
    hash ^= text.charCodeAt(index);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return hash.toString(16).padStart(8, '0');
}

/** Each file by the hash of its diff. */
export function diffHashes(files: readonly { path: string; patch: string; added: number; removed: number }[]): Record<string, string> {
  return Object.fromEntries(files.map((file) => [file.path, textHash(`${file.added}:${file.removed}:${file.patch}`)]));
}

/** The files whose diff is new or moved since `before`. */
export function movedFiles(now: Readonly<Record<string, string>>, before: Readonly<Record<string, string>> | undefined): string[] {
  return Object.keys(now).filter((file) => before?.[file] !== now[file]);
}

const RISK_WORDS: Readonly<Record<string, Risk>> = {
  low: 'low', faible: 'low', minor: 'low', bas: 'low',
  medium: 'medium', moderate: 'medium', moyen: 'medium', moyenne: 'medium', med: 'medium',
  high: 'high', élevé: 'high', eleve: 'high', haut: 'high', critical: 'high', severe: 'high',
};

const riskOf = (value: unknown): Risk | undefined => (typeof value === 'string' ? RISK_WORDS[value.trim().toLowerCase()] : undefined);

/** The higher of two risks. */
export function maxRisk(a: Risk | undefined, b: Risk | undefined): Risk | undefined {
  if (!a || !b) return a ?? b;
  return RISKS.indexOf(a) >= RISKS.indexOf(b) ? a : b;
}

const oneLine = (text: string, max: number) => text.replace(/\s+/g, ' ').trim().slice(0, max);

/** A file the reviewer named, as a path in the folder: no absolute path, no way up, no control character. */
function cleanPath(raw: string): string | undefined {
  const file = raw.trim().replace(/^[ab]\//, '').replace(/^\.\//, '');
  if (!file || file.length > MAX_PATH || /[\p{Cc}]/u.test(file) || file.startsWith('/') || /^[A-Za-z]:[\\/]/.test(file) || file.split(/[\\/]/).includes('..')) return undefined;
  return file;
}

function pointOf(raw: unknown): PreReviewPoint | null {
  if (typeof raw === 'string') return raw.trim() ? { text: oneLine(raw, MAX_POINT_TEXT) } : null;
  if (!isObject(raw)) return null;
  const said = [raw.text, raw.message, raw.description, raw.issue, raw.point].find((value): value is string => typeof value === 'string' && value.trim() !== '');
  if (!said) return null;
  const where = [raw.path, raw.file, raw.location, raw.where].find((value): value is string => typeof value === 'string' && value.trim() !== '');
  const [file, lineInPath] = where ? (/^(.*?):(\d+)(?:[-:]\d+)?$/.exec(where.trim())?.slice(1) ?? [where]) : [];
  const path = file ? cleanPath(file) : undefined;
  const lineValue = typeof raw.line === 'number' ? raw.line : typeof raw.line === 'string' ? Number.parseInt(raw.line, 10) : lineInPath ? Number(lineInPath) : NaN;
  const line = path && Number.isInteger(lineValue) && lineValue > 0 ? lineValue : undefined;
  return { text: oneLine(said, MAX_POINT_TEXT), ...(path ? { path } : {}), ...(line ? { line } : {}) };
}

/** The JSON objects a text may hold: each fenced block, then the text from its first "{" to its last "}". */
function jsonCandidates(text: string): unknown[] {
  const blocks = [...text.matchAll(/```(?:json)?\s*\n([\s\S]*?)```/gi)].map((match) => match[1]);
  const first = text.indexOf('{');
  const last = text.lastIndexOf('}');
  const whole = first !== -1 && last > first ? [text.slice(first, last + 1)] : [];
  return [...blocks, ...whole].flatMap((candidate) => {
    try {
      return [JSON.parse(candidate)];
    } catch {
      return [];
    }
  });
}

/**
 * What the reviewer answered: its risk and at most MAX_POINTS points, from the JSON it was asked for (fenced or among
 * other words, with the usual synonyms of each field); without JSON, a "risk: high" line. Null when no risk is found.
 */
export function parsePreReviewAnswer(text: string): { risk: Risk; points: PreReviewPoint[] } | null {
  for (const candidate of jsonCandidates(text)) {
    if (!isObject(candidate)) continue;
    const risk = riskOf(candidate.risk ?? candidate.level ?? candidate.risque);
    if (!risk) continue;
    const list = [candidate.points, candidate.issues, candidate.findings].find(Array.isArray) ?? [];
    const points = list.map(pointOf).filter((point): point is PreReviewPoint => point !== null).slice(0, MAX_POINTS);
    return { risk, points };
  }
  const plain = /\b(?:risk|risque)\b\W{0,3}(?:level\W{0,3})?([\p{L}]+)/iu.exec(text);
  const risk = riskOf(plain?.[1]);
  return risk ? { risk, points: [] } : null;
}

/** A stored pre-review, checked; a review still running when the server stopped is dropped (its agent went with it). */
export function parseStoredPreReview(raw: unknown): PreReview | undefined {
  if (!isObject(raw) || typeof raw.id !== 'string' || !/^[\w-]{1,40}$/.test(raw.id) || !isProvider(raw.by)) return undefined;
  const status = (['done', 'capped', 'failed'] as const).find((each) => each === raw.status);
  if (!status) return undefined;
  const risk = riskOf(raw.risk);
  const points = (Array.isArray(raw.points) ? raw.points : []).map(pointOf).filter((point): point is PreReviewPoint => point !== null).slice(0, MAX_POINTS);
  const covered = isObject(raw.covered) ? Object.fromEntries(Object.entries(raw.covered).filter((entry): entry is [string, string] => typeof entry[1] === 'string' && /^[0-9a-f]{8}$/.test(entry[1]))) : undefined;
  const costUsd = typeof raw.costUsd === 'number' && Number.isFinite(raw.costUsd) && raw.costUsd >= 0 ? raw.costUsd : undefined;
  return {
    id: raw.id, by: raw.by, at: count(raw.at), turn: count(raw.turn), status, points, added: count(raw.added), removed: count(raw.removed), files: count(raw.files),
    ...(risk ? { risk } : {}), ...(raw.cut === true ? { cut: true as const } : {}), ...(costUsd !== undefined ? { costUsd } : {}), ...(typeof raw.note === 'string' && raw.note ? { note: oneLine(raw.note, MAX_NOTE) } : {}),
    ...(covered && Object.keys(covered).length ? { covered } : {}),
    ...pullRequestOf(raw.pullRequest),
  };
}

const HEAD = /^[0-9a-f]{0,64}$/i;

function pullRequestOf(raw: unknown): { pullRequest?: PreReviewPullRequest } {
  if (!isObject(raw) || typeof raw.url !== 'string' || !/^https?:\/\//.test(raw.url) || raw.url.length > 2000 || count(raw.number) === 0) return {};
  const head = typeof raw.head === 'string' && HEAD.test(raw.head) ? raw.head : '';
  return { pullRequest: { url: raw.url, number: count(raw.number), head } };
}

/** A stored PullRequestPreReview, checked; a running one is dropped (its review went with the server). */
export function parsePullRequestPreReview(raw: unknown): PullRequestPreReview | undefined {
  if (!isObject(raw) || typeof raw.id !== 'string' || !/^[\w-]{1,40}$/.test(raw.id) || typeof raw.head !== 'string' || !HEAD.test(raw.head)) return undefined;
  const status = (['done', 'capped', 'failed'] as const).find((each) => each === raw.status);
  if (!status) return undefined;
  const risk = riskOf(raw.risk);
  return { id: raw.id, head: raw.head, status, points: Math.min(count(raw.points), MAX_POINTS), ...(risk ? { risk } : {}) };
}

/** A stored ReviewMark, checked; undefined when it does not fit. */
export function parseReviewMark(raw: unknown): ReviewMark | undefined {
  if (!isObject(raw) || count(raw.turns) === 0) return undefined;
  const risk = riskOf(raw.risk);
  return { added: count(raw.added), removed: count(raw.removed), files: count(raw.files), turns: count(raw.turns), since: count(raw.since), ...(risk ? { risk } : {}) };
}
