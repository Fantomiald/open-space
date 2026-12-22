import { Fragment, useEffect, useMemo, useRef, useState } from 'react';
import type { FileChange, SessionChanges, SessionInfo } from '../../shared/protocol.ts';
import { gitSummary } from '../state/pending.ts';
import { usePendingLater } from '../state/pending-later.ts';
import { ExternalLinkIcon, PlanIcon, PullRequestIcon, DiffIcon, CheckIcon, RefreshIcon, MessageIcon, PencilIcon, RemoveIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { t } from '../i18n/index.ts';
import { formatShortCount, homeRelative, splitPath } from '../lib/format.ts';
import { diffRows, type DiffRow } from '../state/diff.ts';
import { commentKey, composeReview, lineKey, rowTarget, sessionPath, useLineComments, useSessionComments, type LineComment } from '../state/line-comments.ts';
import { useSessions } from '../state/sessions.ts';
import { MODIFIER } from '../lib/platform.ts';
import { useCan } from './useCan.ts';
import { PanelFrame } from './PanelFrame.tsx';
import { PreReviewButton } from './PreReview.tsx';

const STATUS_LETTERS = { modified: 'M', added: 'A', deleted: 'D', outside: '?' } as const;

/** "+12 −3", the way Claude Code counts lines; `short` for a header: "+11k −2k". */
export function LineCounts({ added, removed, short = false }: { added: number; removed: number; short?: boolean }) {
  const shown = short ? formatShortCount : String;
  return (
    <span className="cp-line-counts">
      <span data-sign="add" aria-hidden="true">+{shown(added)}</span> <span data-sign="remove" aria-hidden="true">−{shown(removed)}</span>
      <span className="cp-sr-only">{t.session.changes.lineCounts(added, removed)}</span>
    </span>
  );
}

/** A path from the session's folder when it is inside it, from the home otherwise; the folder part quiet. */
function shownPath(file: string, cwd: string) {
  const normalized = file.replace(/\\/g, '/'), base = cwd.replace(/\\/g, '/');
  const relative = normalized.startsWith(`${base}/`) ? normalized.slice(base.length + 1) : homeRelative(file);
  return splitPath(relative);
}

/** The line a comment is on, as shown above it: its number on its side of the diff. */
const lineLabel = (comment: Pick<LineComment, 'side' | 'line'>) =>
  comment.side === 'old' ? t.session.changes.comments.oldLine(comment.line) : t.session.changes.comments.line(comment.line);

/** What the comment cards do with their line: open it to write, keep what was written, take it away. */
interface Commenting {
  editing: string | null;
  edit: (key: string) => void;
  /** gives up the edit */
  cancel: () => void;
  type: (comment: LineComment) => void;
  save: (comment: LineComment) => void;
  remove: (key: string) => void;
  sendAll: () => void;
}

/**
 * A pending comment under its line, or the field to write it: Enter keeps it (Shift+Enter for a new line), ⌘↵ keeps it
 * and sends them all, Escape gives up the edit. A field that goes away any other way keeps what was typed.
 */
function LineCommentCard({ target, comment, where, commenting }: { target: Omit<LineComment, 'text'>; comment: LineComment | undefined; where: string; commenting: Commenting }) {
  const words = t.session.changes.comments;
  const key = lineKey(target.path, target.side, target.line);
  const editing = commenting.editing === key;
  const save = (text: string) => commenting.save({ ...target, text });
  useEffect(() => {
    if (!editing) return;
    return () => useLineComments.getState().keepDraft();
  }, [editing]);
  return (
    <div className="cp-line-comment" data-editing={editing || undefined}>
      <header className="cp-line-comment__head">
        <b>{words.you}</b><span className="cp-muted">{where} · {words.pending}</span>
        {comment && !editing && (
          <span className="cp-line-comment__actions">
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.edit} title={words.edit} onClick={() => commenting.edit(key)}><PencilIcon /></button>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove} title={words.remove} onClick={() => commenting.remove(key)}><RemoveIcon /></button>
          </span>
        )}
      </header>
      {editing ? (
        <form className="cp-line-comment__form" onSubmit={(event) => { event.preventDefault(); save(String(new FormData(event.currentTarget).get('comment') ?? '')); }}>
          <label className="cp-line-comment__field">
            <span className="cp-muted">{words.field}</span>
            <textarea
              name="comment" rows={2} autoFocus defaultValue={comment?.text ?? ''} placeholder={words.placeholder}
              onChange={(event) => commenting.type({ ...target, text: event.target.value })}
              onKeyDown={(event) => {
                if (event.key === 'Escape') { event.stopPropagation(); commenting.cancel(); }
                if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
                event.preventDefault();
                save(event.currentTarget.value);
                if (event.metaKey || event.ctrlKey) commenting.sendAll();
              }}
            />
          </label>
          <span className="cp-line-comment__buttons">
            <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={commenting.cancel}>{words.cancel}</button>
            <button type="submit" className="cp-button" data-size="small">{words.save}</button>
          </span>
        </form>
      ) : comment && <p className="cp-line-comment__text">{comment.text}</p>}
    </div>
  );
}

/** `focus`: a pre-review point leads here, to that line of the new file when it has one (0: the file itself). */
function FileDiff({ change, rows, cwd, open, comments, commenting, focus }: { change: FileChange; rows: DiffRow[]; cwd: string; open: boolean; comments: ReadonlyMap<string, LineComment>; commenting: Commenting | null; focus: number | null }) {
  const box = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    if (focus === null) return;
    (box.current?.querySelector('[data-focus]') ?? box.current)?.scrollIntoView({ block: 'center' });
  }, [focus]);
  const { folder, name } = shownPath(change.path, cwd);
  const words = t.session.changes.comments;
  const commentCount = [...comments.values()].filter((comment) => comment.path === change.path).length;
  const note = change.status === 'outside' ? t.session.changes.outside
    : change.binary ? t.session.changes.binary
      : change.truncated && !rows.length ? t.session.changes.tooLong : null;
  return (
    <details ref={box} className="cp-change" open={open || focus !== null} data-focus={focus !== null || undefined}>
      <summary title={change.path}>
        <span className="cp-change__status" data-status={change.status} title={t.session.changes.status[change.status]}>{STATUS_LETTERS[change.status]}</span>
        <span className="cp-change__path"><span className="cp-muted">{folder}</span><span>{name}</span></span>
        {commentCount > 0 && <span className="cp-change__comments" title={words.count(commentCount)}><MessageIcon /><span aria-hidden="true">{commentCount}</span><span className="cp-sr-only">{words.count(commentCount)}</span></span>}
        {change.status !== 'outside' && !change.binary && <LineCounts added={change.added} removed={change.removed} />}
      </summary>
      {note ? <p className="cp-change__note">{note}</p> : (
        <div className="cp-diff" data-commentable={commenting ? true : undefined}>
          <table>
            <tbody>
              {rows.map((row) => {
                if (row.kind === 'hunk') return <tr key={`hunk:${row.before}:${row.after}`} data-kind="hunk"><td colSpan={commenting ? 4 : 3}>⋯ {row.text}</td></tr>;
                const target = rowTarget(row);
                const key = target && lineKey(change.path, target.side, target.line);
                const comment = key ? comments.get(key) : undefined;
                const shown = !!commenting && !!key && (!!comment || commenting.editing === key);
                const label = target && (target.side === 'old' ? words.commentOldLine(target.line) : words.commentLine(target.line));
                const openHere = () => { if (commenting && key && !window.getSelection()?.toString()) commenting.edit(key); };
                return (
                  <Fragment key={`${row.kind}:${row.before}:${row.after}`}>
                    <tr data-kind={row.kind} data-commented={shown || undefined} data-focus={(focus && row.kind !== 'remove' && row.after === focus) || undefined}>
                      {commenting && (
                        <td className="cp-diff__gutter">
                          {key && label && <button type="button" className="cp-diff__comment" aria-label={label} title={label} onClick={() => commenting.edit(key)}><MessageIcon /></button>}
                        </td>
                      )}
                      <td className="cp-diff__number">{row.before ?? ''}</td>
                      <td className="cp-diff__number">{row.after ?? ''}</td>
                      <td className="cp-diff__line" onClick={openHere}><span aria-hidden="true">{row.kind === 'add' ? '+' : row.kind === 'remove' ? '−' : ' '}</span>{row.text}</td>
                    </tr>
                    {shown && commenting && target && (
                      <tr className="cp-diff__thread">
                        <td colSpan={4}>
                          <LineCommentCard target={{ path: change.path, ...target, code: row.text }} comment={comment} where={lineLabel(target)} commenting={commenting} />
                        </td>
                      </tr>
                    )}
                  </Fragment>
                );
              })}
            </tbody>
          </table>
          {change.truncated && <p className="cp-change__note">{t.session.changes.cut}</p>}
        </div>
      )}
    </details>
  );
}

/** The comments whose line is no longer in the diff (the session changed it since): still sent, unless taken away. */
function LeftComments({ comments, cwd, commenting }: { comments: readonly LineComment[]; cwd: string; commenting: Commenting }) {
  if (!comments.length) return null;
  const words = t.session.changes.comments;
  return (
    <section className="cp-line-comments__left" aria-label={words.elsewhere}>
      <h3 className="cp-panel-view__heading">{words.elsewhere}</h3>
      {comments.map((comment) => (
        <LineCommentCard
          key={commentKey(comment)} target={comment} comment={comment} commenting={commenting}
          where={`${sessionPath(comment.path, cwd)} · ${lineLabel(comment)} · ${words.gone}`}
        />
      ))}
    </section>
  );
}

/** The bar under the diff once comments wait: how many, clear them all, or send them to the session as one message. */
function ReviewBar({ count, fileCount, onClear, onSend }: { count: number; fileCount: number; onClear: () => void; onSend: () => void }) {
  const words = t.session.changes.comments;
  return (
    <footer className="cp-review-bar">
      <p className="cp-review-bar__count" aria-live="polite"><MessageIcon />{fileCount > 1 ? words.countInFiles(count, fileCount) : words.count(count)}</p>
      <button type="button" className="cp-button" data-variant="quiet" onClick={onClear}>{words.clearAll}</button>
      <button type="button" className="cp-button" data-variant="primary" title={words.together(count)} onClick={onSend}>{words.send} <kbd className="cp-kbd">{MODIFIER}↵</kbd></button>
    </footer>
  );
}

function PullRequestCard({ session }: { session: SessionInfo }) {
  const latest = session.pullRequests?.at(-1);
  if (!latest) return null;
  const words = t.focus;
  const branch = session.worktree;
  return (
    <a className="cp-work__pr" href={latest.url} target="_blank" rel="noreferrer" title={words.pullRequestOpen}>
      <span className="cp-work__pr-title"><PullRequestIcon /><b>#{latest.number}</b> {latest.title}<ExternalLinkIcon /></span>
      <span className="cp-work__pr-facts">
        {branch && <code>{branch.branch} → {branch.base}</code>}
        {latest.checks !== 'none' && <span className="cp-work__pr-fact" data-checks={latest.checks}>{words.checks[latest.checks === 'success' ? 'passing' : latest.checks === 'failure' ? 'failing' : 'pending']}</span>}
        {latest.review !== 'none' && <span className="cp-work__pr-fact">{words.reviews[latest.review]}</span>}
      </span>
    </a>
  );
}

function ToFinish({ session }: { session: SessionInfo }) {
  const putOff = usePendingLater((s) => s.putOff);
  const items = session.pending ?? [];
  const git = session.git ? gitSummary(session.git) : null;
  if (!items.length && !git) return null;
  const words = t.focus;
  return (
    <section className="cp-work__finish" aria-label={words.toFinish}>
      <header><PlanIcon /><b>{words.toFinish}</b><button type="button" className="cp-work__later" onClick={() => putOff(session)}>{words.toFinishLater}</button></header>
      <ul>
        {items.map((item) => <li key={item.id}>{item.text}</li>)}
        {git && <li>{git}</li>}
      </ul>
    </section>
  );
}

/**
 * What a session changed: the files it and its sub-agents wrote that differ from their last commit, the latest first,
 * each with its diff. `changes`: undefined until the server answered. A line clicked (or its gutter button) takes a
 * comment; the comments wait, per session, until sent together as one message with their file and line.
 */
export function ChangesView({ session, changes, onRefresh }: { session: SessionInfo; changes: SessionChanges | undefined; onRefresh: () => void }) {
  const cwd = session.cwd;
  const files = changes?.files ?? [];
  const focus = useSessions((s) => (s.diffFocus?.sessionId === session.id ? s.diffFocus : null));
  const tellsSeen = useCan('reviewed');
  const toReview = !!session.review;
  useEffect(() => { if (toReview && tellsSeen) useSessions.getState().send({ t: 'reviewed', sessionId: session.id }); }, [toReview, tellsSeen, session.id]);
  const focusOf = (change: FileChange) => {
    if (!focus) return null;
    const file = change.path.replace(/\\/g, '/');
    return file === `${cwd.replace(/\\/g, '/')}/${focus.path}` || file.endsWith(`/${focus.path}`) ? focus.line ?? 0 : null;
  };
  const rowsByPath = useMemo(() => new Map((changes?.files ?? []).map((change) => [change.path, diffRows(change.patch)])), [changes]);
  const pending = useSessionComments(session.id);
  const { put, drop, clear, type, keepDraft, dropDraft } = useLineComments.getState();
  const sendText = useSessions((s) => s.sendText);
  const canSend = useCan('send');
  const [editing, setEditing] = useState<{ sessionId: string; key: string } | null>(null);
  const byKey = useMemo(() => new Map(pending.map((comment) => [commentKey(comment), comment])), [pending]);
  const left = useMemo(() => {
    const shown = new Set([...rowsByPath].flatMap(([path, rows]) => rows.flatMap((row) => {
      const target = rowTarget(row);
      return target ? [lineKey(path, target.side, target.line)] : [];
    })));
    return changes ? pending.filter((comment) => !shown.has(commentKey(comment))) : [];
  }, [changes, rowsByPath, pending]);
  const close = () => { dropDraft(); setEditing(null); };
  const sendAll = () => {
    keepDraft();
    const comments = useLineComments.getState().bySession[session.id] ?? [];
    if (comments.length && sendText(session.id, composeReview(comments, cwd))) { clear(session.id); close(); }
  };
  const commenting: Commenting | null = canSend ? {
    editing: editing?.sessionId === session.id ? editing.key : null,
    edit: (key) => { if (key !== editing?.key) keepDraft(); setEditing({ sessionId: session.id, key }); },
    cancel: close,
    type: (comment) => type(session.id, comment),
    save: (comment) => { put(session.id, comment); close(); },
    remove: (key) => drop(session.id, key),
    sendAll,
  } : null;
  const latest = session.pullRequests?.at(-1);
  const openPullRequest = latest && latest.state !== 'merged' && latest.state !== 'closed' ? latest : undefined;
  const settled = changes ? changes.touched - files.length : 0;
  const summary = !changes ? t.session.changes.computing : files.length === 0 ? null : (
    <>{t.session.files(files.length)} · <LineCounts added={changes.added} removed={changes.removed} /></>
  );
  const refresh = <button type="button" className="cp-button" data-variant="quiet" onClick={onRefresh}><RefreshIcon />{t.session.panel.refresh}</button>;
  const footer = commenting && pending.length > 0 ? <ReviewBar count={pending.length} fileCount={new Set(pending.map((comment) => comment.path)).size} onClear={() => { clear(session.id); close(); }} onSend={sendAll} /> : null;
  return (
    <PanelFrame
      label={t.session.changes.label} summary={summary} onRefresh={onRefresh} footer={footer} actions={files.length > 0 ? <PreReviewButton session={session} /> : null}
      onKeyDown={(event) => {
        if (!commenting || event.key !== 'Enter' || !(event.metaKey || event.ctrlKey) || event.defaultPrevented) return;
        event.preventDefault();
        sendAll();
      }}
    >
        <PullRequestCard session={session} />
        {openPullRequest && !(files.length > 0 && session.preReview?.status === 'running') && <div className="cp-prereview__ask"><PreReviewButton session={session} pullRequest={openPullRequest} /></div>}
        {changes && files.length === 0 && (
          changes.touched === 0
            ? <EmptyState icon={<DiffIcon />} title={t.common.empty.changes} text={t.session.changes.nothingWritten}>{refresh}</EmptyState>
            : <EmptyState icon={<CheckIcon />} title={t.common.empty.settled} text={t.session.changes.allSettled}>{refresh}</EmptyState>
        )}
        {files.map((change) => (
          <FileDiff
            key={change.path} change={change} rows={rowsByPath.get(change.path) ?? []} cwd={cwd} commenting={commenting} comments={byKey} focus={focusOf(change)}
            open={files.length <= 3 || pending.some((comment) => comment.path === change.path)}
          />
        ))}
        {commenting && <LeftComments comments={left} cwd={cwd} commenting={commenting} />}
        {files.length > 0 && settled > 0 && (
          <p className="cp-panel-view__note">{t.session.changes.settled(settled)}</p>
        )}
        {files.length > 0 && <p className="cp-panel-view__note">{t.session.changes.tracked}</p>}
        <ToFinish session={session} />
    </PanelFrame>
  );
}
