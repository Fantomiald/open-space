// What the page may ask of the Git panel, checked field by field (messages.ts): a path stays inside its repository, a
// text is bounded, and nothing starts like an option of git or gh.
import path from 'node:path';
import { MERGE_METHODS, PILOT_OPTIONS, type GitAction, type GitRange, type PrAction } from '../shared/git.ts';
import { asArray, isJson } from './json.ts';

const MAX_MESSAGE = 10_000;
const MAX_BODY = 60_000;
const MAX_OUTPUT = 4_000;
const MAX_LIST = 500;
const SHA = /^[0-9a-f]{7,64}$/;
const LOGIN = /^[A-Za-z\d][\w-]{0,60}(?:\/[\w.-]{1,60})?$/;

const text = (value: unknown, max: number): string | null => (typeof value === 'string' && value.length <= max && !value.includes('\0') ? value : null);
const filled = (value: unknown, max: number): string | null => { const found = text(value, max); return found?.trim() ? found : null; };
const absolute = (value: unknown): string | null => { const found = text(value, 1024); return found && path.isAbsolute(found) && path.normalize(found) === found ? found : null; };
/** A path from a repository's root, as git writes it. */
export function repoPath(value: unknown): string | null {
  const found = filled(value, 2048);
  if (!found || path.isAbsolute(found)) return null;
  const names = found.split('/');
  return names.every((name) => name && name !== '.' && name !== '..') && names[0]!.toLowerCase() !== '.git' ? found : null;
}
function list<T>(value: unknown, read: (item: unknown) => T | null, max = MAX_LIST): T[] | null {
  if (!Array.isArray(value) || value.length > max) return null;
  const items = value.map(read);
  return items.every((item) => item !== null) ? items as T[] : null;
}
function words(value: unknown): Record<string, string> | null {
  if (!isJson(value)) return null;
  const entries = Object.entries(value);
  return entries.length <= 200 && entries.every(([key, each]) => key.length <= 300 && text(each, MAX_MESSAGE) !== null) ? value as Record<string, string> : null;
}

export function parseGitRange(raw: unknown): GitRange | null {
  if (!isJson(raw)) return null;
  if (raw.kind === 'branch') return { kind: 'branch' };
  return (raw.kind === 'commit' || raw.kind === 'since') && typeof raw.sha === 'string' && SHA.test(raw.sha) ? { kind: raw.kind, sha: raw.sha } : null;
}

export const gitRoot = absolute;

export function parseGitAction(raw: unknown): GitAction | null {
  if (!isJson(raw)) return null;
  if (raw.kind === 'seen') { const point = filled(raw.point, 40); return point ? { kind: 'seen', point } : null; }
  if (raw.kind === 'review') return raw.by === undefined ? { kind: 'review' } : typeof raw.by === 'string' && /^[\w-]{1,60}$/.test(raw.by) ? { kind: 'review', by: raw.by } : null;
  const root = absolute(raw.root);
  if (!root) return null;
  const on = typeof raw.on === 'boolean' ? raw.on : null;
  switch (raw.kind) {
    case 'commit': {
      const message = filled(raw.message, MAX_MESSAGE), files = list(raw.files, repoPath);
      const branch = raw.branch === undefined ? undefined : filled(raw.branch, 200);
      return message && files && branch !== null && !branch?.startsWith('-') ? { kind: 'commit', root, message, files, push: raw.push === true, ...(branch ? { branch } : {}) } : null;
    }
    case 'push': return { kind: 'push', root };
    case 'update': return { kind: 'update', root, ...(raw.own === true ? { own: true as const } : {}) };
    case 'discard': { const file = repoPath(raw.path); return file ? { kind: 'discard', root, path: file } : null; }
    case 'restore': { const undo = filled(raw.undo, 60); return undo ? { kind: 'restore', root, undo } : null; }
    case 'suggest': { const files = list(raw.files, repoPath); return files && (raw.for === 'commit' || raw.for === 'pullRequest') ? { kind: 'suggest', root, files, for: raw.for } : null; }
    case 'open': { const title = filled(raw.title, 256), body = text(raw.body, MAX_BODY); return title && body !== null ? { kind: 'open', root, title, body, draft: raw.draft === true } : null; }
    case 'settle': { const files = list(raw.files, repoPath); return files ? { kind: 'settle', root, files, ...(raw.own === true ? { own: true as const } : {}) } : null; }
    case 'repair': { const output = text(raw.output, MAX_OUTPUT); return output === null ? null : { kind: 'repair', root, output }; }
    case 'fixPoints': case 'passReview': return { kind: raw.kind, root };
    case 'fly': return on === null ? null : { kind: 'fly', root, on };
    case 'flyOption': { const option = PILOT_OPTIONS.find((each) => each === raw.option); return option && on !== null ? { kind: 'flyOption', root, option, on } : null; }
    default: return null;
  }
}

export function parsePrAction(raw: unknown): PrAction | null {
  if (!isJson(raw)) return null;
  const sha = typeof raw.headSha === 'string' && SHA.test(raw.headSha) ? raw.headSha : null;
  const method = MERGE_METHODS.find((each) => each === raw.method);
  switch (raw.kind) {
    case 'triage': case 'cancelFix': case 'ready': case 'reopen': case 'review': return { kind: raw.kind };
    case 'mode': return raw.mode === 'auto' || raw.mode === 'manual' ? { kind: 'mode', mode: raw.mode } : null;
    case 'option': { const option = PILOT_OPTIONS.find((each) => each === raw.option); return option && typeof raw.on === 'boolean' ? { kind: 'option', option, on: raw.on } : null; }
    case 'fix': { const items = list(raw.items, (item) => filled(item, 300), 200); return items?.length ? { kind: 'fix', items } : null; }
    case 'choose': { const item = filled(raw.item, 300), choice = filled(raw.choice, 1_000); return item && choice ? { kind: 'choose', item, choice } : null; }
    case 'push': { const replies = words(raw.replies); return replies ? { kind: 'push', replies } : null; }
    case 'reply': { const thread = filled(raw.thread, 300), said = text(raw.text, MAX_MESSAGE); return thread && said !== null && (said.trim() || raw.resolve === true) ? { kind: 'reply', thread, text: said, resolve: raw.resolve === true } : null; }
    case 'rerun': { const check = filled(raw.check, 300); return check ? { kind: 'rerun', check } : null; }
    case 'method': return method ? { kind: 'method', method } : null;
    case 'merge': {
      const title = raw.title === undefined ? undefined : filled(raw.title, 256), body = raw.body === undefined ? undefined : text(raw.body, MAX_BODY);
      return method && sha && title !== null && body !== null ? { kind: 'merge', method, headSha: sha, ...(title === undefined ? {} : { title }), ...(body === undefined ? {} : { body }) } : null;
    }
    case 'askReview': return typeof raw.login === 'string' && LOGIN.test(raw.login) ? { kind: 'askReview', login: raw.login } : null;
    case 'submitReview': {
      const body = text(raw.body, MAX_BODY);
      const event = (['COMMENT', 'REQUEST_CHANGES', 'APPROVE'] as const).find((each) => each === raw.event);
      const points = list(asArray(raw.points), (item) => {
        if (!isJson(item)) return null;
        const file = item.path === '' ? '' : repoPath(item.path), said = filled(item.text, MAX_MESSAGE);
        const line = item.line === null ? null : typeof item.line === 'number' && Number.isInteger(item.line) && item.line > 0 ? item.line : undefined;
        return file !== null && said && line !== undefined ? { path: file, line, text: said } : null;
      }, 60);
      return body !== null && event && points && sha ? { kind: 'submitReview', event, body, points, headSha: sha } : null;
    }
    default: return null;
  }
}
