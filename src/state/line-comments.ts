// Comments the user leaves on lines of a session's diff (the Changes panel), pending until sent together as one message
// to the session, each with its file and line. Kept per session in this browser, so they survive going to another
// session and a reload; a session switched off takes its comments with it.
import { create } from 'zustand';
import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import type { DiffRow } from './diff.ts';

/** Which side of the diff a line is counted on: the file before (a removed line) or after (an added or kept one). */
export type LineSide = 'old' | 'new';

/** A pending comment: the file as the session wrote it, the line on its side, what that line says, and the comment. */
export interface LineComment {
  path: string;
  side: LineSide;
  line: number;
  code: string;
  text: string;
}

export type LineComments = Readonly<Record<string, readonly LineComment[]>>;

/** One key per commented line of a file. */
export const lineKey = (path: string, side: LineSide, line: number) => `${side}:${line}:${path}`;

export const commentKey = (comment: LineComment) => lineKey(comment.path, comment.side, comment.line);

/** The line a row of a diff stands for: a removed line by its old number, any other by its new one; none for a hunk. */
export function rowTarget(row: DiffRow): { side: LineSide; line: number } | null {
  if (row.kind === 'hunk') return null;
  if (row.kind === 'remove') return row.before === null ? null : { side: 'old', line: row.before };
  return row.after === null ? null : { side: 'new', line: row.after };
}

/** A session's comments with this one put in: in place of the one on the same line, gone when its text is empty. */
export function putComment(comments: readonly LineComment[], comment: LineComment): LineComment[] {
  const key = commentKey(comment);
  const others = comments.filter((other) => commentKey(other) !== key);
  if (!comment.text.trim()) return others;
  const at = comments.findIndex((other) => commentKey(other) === key);
  return at === -1 ? [...others, comment] : [...others.slice(0, at), comment, ...others.slice(at)];
}

export const dropComment = (comments: readonly LineComment[], key: string) => comments.filter((comment) => commentKey(comment) !== key);

/** The comments in reading order: by file, then by line. */
export const sortedComments = (comments: readonly LineComment[]) =>
  [...comments].sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line || (a.side === b.side ? 0 : a.side === 'old' ? -1 : 1));

/** A path from the session's folder when it is inside it, as written otherwise. */
export function sessionPath(file: string, cwd: string) {
  const normalized = file.replace(/\\/g, '/'), base = cwd.replace(/\\/g, '/').replace(/\/$/, '');
  return normalized.startsWith(`${base}/`) ? normalized.slice(base.length + 1) : normalized;
}

/**
 * The one message the comments leave in: a short introduction, then each comment under its `path:line` (a removed line
 * said as such, by its number in the file before), the line it is about quoted, the files and lines in reading order.
 */
export function composeReview(comments: readonly LineComment[], cwd: string): string {
  const words = t.session.changes.comments;
  const items = sortedComments(comments).map((comment, index) => {
    const where = `${sessionPath(comment.path, cwd)}:${comment.line}${comment.side === 'old' ? ` (${words.removedLine})` : ''}`;
    const quote = comment.code.trim() ? [`   > ${comment.code.trim()}`] : [];
    const text = comment.text.trim().split('\n').map((line) => `   ${line}`.trimEnd());
    return [`${index + 1}. ${where}`, ...quote, ...text].join('\n');
  });
  return [words.intro(comments.length), ...items].join('\n\n');
}

/** Only the comments of the sessions still there. */
export function keptFor(all: LineComments, sessionIds: readonly string[]): LineComments {
  return Object.fromEntries(Object.entries(all).filter(([id, comments]) => sessionIds.includes(id) && comments.length));
}

const KEY = 'lineComments';

interface LineCommentsStore {
  bySession: LineComments;
  /** what is being typed and not kept yet, in one field at a time */
  draft: { sessionId: string; comment: LineComment } | null;
  type: (sessionId: string, comment: LineComment) => void;
  /** keeps what was being typed as a pending comment (its field closes: another line opened, the diff changed); an empty text changes nothing */
  keepDraft: () => void;
  dropDraft: () => void;
  put: (sessionId: string, comment: LineComment) => void;
  drop: (sessionId: string, key: string) => void;
  clear: (sessionId: string) => void;
  keep: (sessionIds: readonly string[]) => void;
}

export const useLineComments = create<LineCommentsStore>((set, get) => {
  const save = (bySession: LineComments) => { writePreference(KEY, bySession); set({ bySession }); };
  const withSession = (sessionId: string, comments: readonly LineComment[]) => {
    const { [sessionId]: _previous, ...others } = get().bySession;
    save(comments.length ? { ...others, [sessionId]: comments } : others);
  };
  return {
    bySession: readPreference<LineComments>(KEY, {}),
    draft: null,
    type: (sessionId, comment) => set({ draft: { sessionId, comment } }),
    keepDraft: () => {
      const { draft } = get();
      if (!draft) return;
      set({ draft: null });
      if (draft.comment.text.trim()) withSession(draft.sessionId, putComment(get().bySession[draft.sessionId] ?? [], draft.comment));
    },
    dropDraft: () => set({ draft: null }),
    put: (sessionId, comment) => withSession(sessionId, putComment(get().bySession[sessionId] ?? [], comment)),
    drop: (sessionId, key) => withSession(sessionId, dropComment(get().bySession[sessionId] ?? [], key)),
    clear: (sessionId) => withSession(sessionId, []),
    keep: (sessionIds) => {
      const kept = keptFor(get().bySession, sessionIds);
      if (Object.keys(kept).length !== Object.keys(get().bySession).length) save(kept);
    },
  };
});

const NONE: readonly LineComment[] = [];

/** A session's pending comments (the same empty list when it has none, for a stable selector). */
export const useSessionComments = (sessionId: string) => useLineComments((s) => s.bySession[sessionId] ?? NONE);
