import { useEffect, useMemo, useRef } from 'react';
import type { FileChange, SessionChanges, SessionInfo } from '../../shared/protocol.ts';
import { gitSummary } from '../state/pending.ts';
import { usePendingLater } from '../state/pending-later.ts';
import { ExternalLinkIcon, PlanIcon, PullRequestIcon, DiffIcon, CheckIcon, RefreshIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { t } from '../i18n/index.ts';
import { homeRelative, splitPath } from '../lib/format.ts';
import { diffRows } from '../state/diff.ts';
import { useSessions } from '../state/sessions.ts';
import { useCan } from './useCan.ts';
import { PanelFrame } from './PanelFrame.tsx';
import { PreReviewButton } from './PreReview.tsx';

const STATUS_LETTERS = { modified: 'M', added: 'A', deleted: 'D', outside: '?' } as const;

/** "+12 −3", the way Claude Code counts lines. */
export function LineCounts({ added, removed }: { added: number; removed: number }) {
  return (
    <span className="cp-line-counts">
      <span data-sign="add" aria-hidden="true">+{added}</span> <span data-sign="remove" aria-hidden="true">−{removed}</span>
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

/** `focus`: a pre-review point leads here, to that line of the new file when it has one (0: the file itself). */
function FileDiff({ change, cwd, open, focus }: { change: FileChange; cwd: string; open: boolean; focus: number | null }) {
  const box = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    if (focus === null) return;
    (box.current?.querySelector('[data-focus]') ?? box.current)?.scrollIntoView({ block: 'center' });
  }, [focus]);
  const rows = useMemo(() => diffRows(change.patch), [change.patch]);
  const { folder, name } = shownPath(change.path, cwd);
  const note = change.status === 'outside' ? t.session.changes.outside
    : change.binary ? t.session.changes.binary
      : change.truncated && !rows.length ? t.session.changes.tooLong : null;
  return (
    <details ref={box} className="cp-change" open={open || focus !== null} data-focus={focus !== null || undefined}>
      <summary title={change.path}>
        <span className="cp-change__status" data-status={change.status} title={t.session.changes.status[change.status]}>{STATUS_LETTERS[change.status]}</span>
        <span className="cp-change__path"><span className="cp-muted">{folder}</span><span>{name}</span></span>
        {change.status !== 'outside' && !change.binary && <LineCounts added={change.added} removed={change.removed} />}
      </summary>
      {note ? <p className="cp-change__note">{note}</p> : (
        <div className="cp-diff">
          <table>
            <tbody>
              {rows.map((row) => row.kind === 'hunk'
                ? <tr key={`hunk:${row.before}:${row.after}`} data-kind="hunk"><td colSpan={3}>⋯ {row.text}</td></tr>
                : (
                  <tr key={`${row.kind}:${row.before}:${row.after}`} data-kind={row.kind} data-focus={(focus && row.kind !== 'remove' && row.after === focus) || undefined}>
                    <td className="cp-diff__number">{row.before ?? ''}</td>
                    <td className="cp-diff__number">{row.after ?? ''}</td>
                    <td className="cp-diff__line"><span aria-hidden="true">{row.kind === 'add' ? '+' : row.kind === 'remove' ? '−' : ' '}</span>{row.text}</td>
                  </tr>
                ))}
            </tbody>
          </table>
          {change.truncated && <p className="cp-change__note">{t.session.changes.cut}</p>}
        </div>
      )}
    </details>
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
 * each with its diff. `changes`: undefined until the server answered.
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
  const settled = changes ? changes.touched - files.length : 0;
  const summary = !changes ? t.session.changes.computing : files.length === 0 ? null : (
    <>{t.session.files(files.length)} · <LineCounts added={changes.added} removed={changes.removed} /></>
  );
  const refresh = <button type="button" className="cp-button" data-variant="quiet" onClick={onRefresh}><RefreshIcon />{t.session.panel.refresh}</button>;
  return (
    <PanelFrame label={t.session.changes.label} summary={summary} onRefresh={onRefresh} actions={files.length > 0 ? <PreReviewButton session={session} /> : null}>
        <PullRequestCard session={session} />
        {changes && files.length === 0 && (
          changes.touched === 0
            ? <EmptyState icon={<DiffIcon />} title={t.common.empty.changes} text={t.session.changes.nothingWritten}>{refresh}</EmptyState>
            : <EmptyState icon={<CheckIcon />} title={t.common.empty.settled} text={t.session.changes.allSettled}>{refresh}</EmptyState>
        )}
        {files.map((change) => <FileDiff key={change.path} change={change} cwd={cwd} open={files.length <= 3} focus={focusOf(change)} />)}
        {files.length > 0 && settled > 0 && (
          <p className="cp-panel-view__note">{t.session.changes.settled(settled)}</p>
        )}
        {files.length > 0 && <p className="cp-panel-view__note">{t.session.changes.tracked}</p>}
        <ToFinish session={session} />
    </PanelFrame>
  );
}
