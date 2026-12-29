import { Fragment, useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { stageOf, type GitFile, type PrThread } from '../../shared/git.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { diffRows, splitRows, withoutBlanks, type DiffRow } from '../state/diff.ts';
import { useDiffView } from '../state/diff-view.ts';
import { entryAt, filesKey, pathKey, prKey, rangeKey, replyKey, threadsAt, useGit, type FileSource, type OpenFile } from '../state/git.ts';
import { commentKey, composeReview, lineKey, rowTarget, useLineComments, useSessionComments, type LineComment } from '../state/line-comments.ts';
import { machineOf } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { useEditorChoices } from './EditorMenu.tsx';
import { ChoiceMenu, Face, FileCounts, FilePath, toastFailure } from './GitParts.tsx';
import { useReach } from './MachineBadge.tsx';
import { AgentIcon, BackIcon, CheckIcon, ChevronDownIcon, ChevronUpIcon, ColumnsIcon, MessageIcon, MoreIcon, PencilIcon, RemoveIcon, SpaceIcon } from './Icons.tsx';
import { Prose } from './Prose.tsx';
import { Segmented } from './Segmented.tsx';
import { useCan } from './useCan.ts';

const NONE: readonly GitFile[] = [];
const NO_THREADS: readonly PrThread[] = [];
const FIELDS = 'input, textarea, select, [contenteditable]';

export function useSourceFiles(sessionId: string, root: string, source: FileSource): readonly GitFile[] | undefined {
  const key = filesKey(sessionId, root, source);
  const stale = useGit((s) => s.stale[sessionId] ?? 0);
  const work = useGit((s) => (source.kind === 'work' ? s.states[sessionId]?.repos.find((repo) => repo.root === root)?.files ?? (s.states[sessionId] ? NONE : undefined) : undefined));
  const files = useGit((s) => (source.kind === 'work' ? undefined : s.files[key]));
  const asked = useRef(source);
  asked.current = source;
  const reach = useReach(machineOf(sessionId));
  useEffect(() => { if (reach !== null) useGit.getState().readFiles(sessionId, root, asked.current); }, [sessionId, root, key, reach, stale]);
  return source.kind === 'work' ? work : files;
}

function CommentCard({ comment, target, editing, onEdit, onClose, onSendAll, sessionId }: { sessionId: string; comment: LineComment | undefined; target: Omit<LineComment, 'text'>; editing: boolean; onEdit: () => void; onClose: () => void; onSendAll: () => void }) {
  const words = t.session.changes.comments;
  const { put, drop, type } = useLineComments.getState();
  const save = (text: string) => { put(sessionId, { ...target, text }); onClose(); };
  useEffect(() => {
    if (!editing) return;
    return () => useLineComments.getState().keepDraft();
  }, [editing]);
  return (
    <div className="cp-line-comment" data-editing={editing || undefined}>
      <header className="cp-line-comment__head">
        <b>{words.you}</b><span className="cp-muted">{words.pending}</span>
        {comment && !editing && (
          <span className="cp-line-comment__actions">
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.edit} title={words.edit} onClick={onEdit}><PencilIcon /></button>
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.remove} title={words.remove} onClick={() => drop(sessionId, commentKey(comment))}><RemoveIcon /></button>
          </span>
        )}
      </header>
      {editing ? (
        <form className="cp-line-comment__form" onSubmit={(event) => { event.preventDefault(); save(String(new FormData(event.currentTarget).get('comment') ?? '')); }}>
          <label className="cp-line-comment__field">
            <span className="cp-sr-only">{words.field}</span>
            <textarea
              name="comment" rows={2} autoFocus defaultValue={comment?.text ?? ''} placeholder={words.placeholder} onChange={(event) => type(sessionId, { ...target, text: event.target.value })}
              onKeyDown={(event) => {
                if (event.key === 'Escape') { event.stopPropagation(); useLineComments.getState().dropDraft(); onClose(); }
                if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return;
                event.preventDefault();
                event.stopPropagation();
                save(event.currentTarget.value);
                if (event.metaKey || event.ctrlKey) onSendAll();
              }}
            />
          </label>
          <span className="cp-line-comment__buttons">
            <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => { useLineComments.getState().dropDraft(); onClose(); }}>{words.cancel}</button>
            <button type="submit" className="cp-button" data-size="small">{words.save}</button>
          </span>
        </form>
      ) : comment && <p className="cp-line-comment__text">{comment.text}</p>}
    </div>
  );
}

function Answer({ sessionId, url, thread }: { sessionId: string; url: string; thread: PrThread }) {
  const key = replyKey(url, thread.id), text = useGit((s) => s.drafts[key]) ?? '', author = thread.comments[0]?.author ?? '';
  const [busy, setBusy] = useState(false);
  const send = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    const done = toastFailure(await useGit.getState().actPr(sessionId, url, { kind: 'reply', thread: thread.id, text, resolve: false }));
    setBusy(false);
    if (done) useGit.getState().draft(key, null);
  };
  return (
    <form className="cp-git-thread__answer" onSubmit={(event) => { event.preventDefault(); void send(); }}>
      <input value={text} maxLength={5000} disabled={busy} placeholder={t.git.code.answer(author)} aria-label={t.git.code.answer(author)} autoComplete="off" onChange={(event) => useGit.getState().draft(key, event.target.value)} onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); event.currentTarget.blur(); } }} />
      <button type="submit" className="cp-button" data-size="small" disabled={busy || !text.trim()}>{t.git.pr.send}</button>
    </form>
  );
}

function ThreadCard({ thread, sessionId, url }: { thread: PrThread; sessionId: string; url: string | undefined }) {
  const canAnswer = useCan('prAct', useSessions((s) => s.sessions[sessionId])) && !!url && !thread.resolved;
  return (
    <div className="cp-line-comment cp-git-thread" data-resolved={thread.resolved || undefined}>
      {thread.comments.map((comment, index) => (
        <div key={comment.id} className="cp-git-thread__said">
          <header>{comment.bot ? <AgentIcon /> : <Face login={comment.author} />}<b>{comment.author}</b>{index === 0 && thread.resolved && <span className="cp-git__quiet">{t.git.code.settled}</span>}</header>
          <Prose text={comment.body} className="cp-git-thread__text" />
        </div>
      ))}
      {canAnswer && <Answer sessionId={sessionId} url={url} thread={thread} />}
    </div>
  );
}

function useColours(rows: readonly DiffRow[], path: string): readonly string[] | null {
  const [coloured, setColoured] = useState<{ rows: readonly DiffRow[]; lines: string[] } | null>(null);
  useEffect(() => {
    let current = true;
    const code = rows.map((row) => row.text).join('\n');
    void import('../lib/highlight.ts').then(({ highlightedLines }) => highlightedLines(code, path)).then((lines) => { if (current && lines) setColoured({ rows, lines }); });
    return () => { current = false; };
  }, [rows, path]);
  return coloured?.rows === rows ? coloured.lines : null;
}

function Diff({ session, file, open, threads, url, split }: { split: boolean; session: SessionInfo; file: GitFile; open: OpenFile; threads: readonly PrThread[]; url: string | undefined }) {
  const words = t.session.changes;
  const blanks = useDiffView((s) => s.blanks);
  const rows = useMemo(() => (blanks ? withoutBlanks(diffRows(file.patch)) : diffRows(file.patch)), [file.patch, blanks]);
  const lines = useMemo(() => (split ? splitRows(rows) : rows.map((row, at) => (row.kind === 'remove' ? { left: at, right: null } : { left: null, right: at }))), [rows, split]);
  const colours = useColours(rows, file.path);
  const canSend = useCan('send', session) && open.root !== '';
  const absolute = pathKey(open.root, file.path);
  const pending = useSessionComments(session.id);
  const [editing, setEditing] = useState<string | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const sendAll = useSendComments(session);
  useEffect(() => { if (open.line) body.current?.querySelector(`[data-line='${open.line}']`)?.scrollIntoView({ block: 'center' }); }, [open.line, open.path, rows.length]);
  if (file.binary) return <p className="cp-git__empty">{words.binary}</p>;
  if (!rows.length && blanks && file.patch) return <p className="cp-git__empty">{t.git.code.onlyBlanks}</p>;
  if (!rows.length) return <p className="cp-git__empty">{file.truncated ? words.tooLong : t.git.work.status[file.status]}</p>;
  const span = split ? 6 : 3;
  const noteOf = (at: number) => {
    const row = rows[at], target = rowTarget(row);
    if (!target) return null;
    const key = lineKey(absolute, target.side, target.line), comment = pending.find((each) => commentKey(each) === key), here = threadsAt(threads, file.path, target.side, target.line);
    const label = target.side === 'old' ? words.comments.commentOldLine(target.line) : words.comments.commentLine(target.line);
    const shown = canSend && (!!comment || editing === key);
    const edit = () => { if (editing !== key) useLineComments.getState().keepDraft(); setEditing(key); };
    return { row, target, key, comment, here, label, shown, edit };
  };
  const cells = (at: number, number: number | null, newSide = true) => {
    const note = noteOf(at);
    if (!note) return null;
    const { row, target, label, edit } = note;
    const hot = open.line === target.line && target.side === 'new' && newSide;
    return (
      <Fragment key={`${target.side}${number}`}>
        <td className="cp-diff__number" data-kind={row.kind} data-hot={hot || undefined}>{number}</td>
        <td className="cp-diff__line" data-kind={row.kind} onClick={() => { if (canSend && !window.getSelection()?.toString()) edit(); }}>
          <span aria-hidden="true">{row.kind === 'add' ? '+' : row.kind === 'remove' ? '−' : ' '}</span>
          {colours?.[at] !== undefined
            // biome-ignore lint/security/noDangerouslySetInnerHtml: highlightedLines escapes the code and only adds tok-* spans
            ? <code dangerouslySetInnerHTML={{ __html: colours[at] }} />
            : <code>{row.text}</code>}
        </td>
        <td className="cp-git-code__gutter" data-kind={row.kind}>{canSend && (newSide || row.kind === 'remove') && <button type="button" className="cp-diff__comment" aria-label={label} title={label} onClick={edit}><MessageIcon /></button>}</td>
      </Fragment>
    );
  };
  const nothing = (side: string) => <td key={`${side}-none`} colSpan={3} className="cp-git-code__none" />;
  const columns = <><col className="cp-git-code__numbers" /><col /><col className="cp-git-code__margin" /></>;
  return (
    <div ref={body} className="cp-diff cp-git-code__diff" data-commentable={canSend || undefined} data-split={split || undefined}>
      <table className="cp-code">
        <colgroup>{columns}{split && columns}</colgroup>
        <tbody>
          {lines.map(({ left, right }, index) => {
            const first = rows[left ?? right ?? 0];
            if (first.kind === 'hunk' && index === 0 && (first.after ?? 0) <= 1) return null;
            if (first.kind === 'hunk') return <tr key={`h${first.before}:${first.after}`} data-kind="hunk"><td colSpan={span}>⋯ {first.text}</td></tr>;
            const notes = [...new Set([left, right])].flatMap((at) => (at === null ? [] : noteOf(at) ?? [])).filter((note) => note.shown || note.here.length > 0);
            const target = right === null ? null : rowTarget(rows[right]);
            return (
              <Fragment key={`${first.kind}${first.before}:${first.after}`}>
                <tr data-kind={split ? undefined : first.kind} data-line={target?.side === 'new' ? target.line : undefined}>
                  {split ? <>{left === null ? nothing('left') : cells(left, rows[left].before, false)}{right === null ? nothing('right') : cells(right, rows[right].after)}</> : cells(left ?? right ?? 0, first.after ?? first.before)}
                </tr>
                {notes.map(({ row, target: place, key, comment, here, shown, edit }) => (
                  <tr key={key} className="cp-diff__thread">
                    <td colSpan={span}>
                      {here.map((thread) => <ThreadCard key={thread.id} thread={thread} sessionId={session.id} url={url} />)}
                      {shown && <CommentCard sessionId={session.id} comment={comment} target={{ path: absolute, ...place, code: row.text }} editing={editing === key} onEdit={edit} onClose={() => setEditing(null)} onSendAll={sendAll} />}
                    </td>
                  </tr>
                ))}
              </Fragment>
            );
          })}
        </tbody>
      </table>
      {file.truncated && <p className="cp-git__empty">{words.cut}</p>}
    </div>
  );
}

function useSendComments(session: SessionInfo) {
  const sendText = useSessions((s) => s.sendText);
  return () => {
    useLineComments.getState().keepDraft();
    const comments = useLineComments.getState().bySession[session.id] ?? [];
    if (comments.length && sendText(session.id, composeReview(comments, session.cwd))) useLineComments.getState().clear(session.id);
  };
}

export function PendingComments({ session }: { session: SessionInfo }) {
  const pending = useSessionComments(session.id);
  const words = t.session.changes.comments;
  const send = useSendComments(session);
  if (!pending.length) return null;
  const files = new Set(pending.map((comment) => comment.path)).size;
  return (
    <div className="cp-git-pending" role="status">
      <MessageIcon /><span>{files > 1 ? words.countInFiles(pending.length, files) : words.count(pending.length)}</span>
      <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => useLineComments.getState().clear(session.id)}>{words.clearAll}</button>
      <button type="button" className="cp-button" data-size="small" title={words.together(pending.length)} onClick={send}>{words.send}</button>
    </div>
  );
}

const SPLIT_WIDTH = 520;

function useWide(box: RefObject<HTMLElement | null>) {
  const [wide, setWide] = useState(false);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const observer = new ResizeObserver(() => { if (element.clientWidth) setWide(element.clientWidth >= SPLIT_WIDTH); });
    observer.observe(element);
    return () => observer.disconnect();
  }, [box]);
  return wide;
}

const firstChange = (patch = '') => diffRows(patch).find((row) => row.kind === 'add')?.after ?? undefined;

export function GitCode({ session, open }: { session: SessionInfo; open: OpenFile }) {
  const { openFile, markSeen } = useGit.getState();
  const files = useSourceFiles(session.id, open.root, open.source);
  const url = open.source.kind === 'pr' ? open.source.url : null;
  const entry = useGit((s) => (url ? s.prs[prKey(session.id, url)] : entryAt(s.prs, session.id, open.root)));
  const place = files?.findIndex((file) => file.path === open.path) ?? -1;
  const file = place >= 0 ? files![place] : undefined;
  const stamp = `${open.root} ${rangeKey(open.source)} ${open.path} ${file?.patch.length ?? 0}:${file?.added}:${file?.removed}`;
  const seen = useGit((s) => s.seen[session.id]?.includes(stamp) ?? false);
  const words = t.git.code;
  const close = () => openFile(session.id, null);
  const go = (step: number) => {
    const next = files?.[place + step];
    if (next) openFile(session.id, { ...open, path: next.path, line: undefined });
  };
  const box = useRef<HTMLElement>(null);
  const { split, blanks, set } = useDiffView();
  const wide = useWide(box);
  const editors = useEditorChoices(session.id, () => { const line = open.line ?? firstChange(file?.patch); return { root: open.root, path: open.path, ...(line ? { line } : {}) }; });
  const act = useRef({ close, go, toggle: () => {} });
  act.current = { close, go, toggle: () => { markSeen(session.id, stamp, !seen); if (!seen) go(1); } };
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.metaKey || event.ctrlKey || event.altKey || event.defaultPrevented || (event.target as Element | null)?.closest?.(FIELDS)) return;
      if (!box.current?.closest('.cp-detail')?.matches('[data-active="true"]') || document.querySelector('dialog[open]')) return;
      const run = { j: () => act.current.go(1), k: () => act.current.go(-1), v: () => act.current.toggle(), Escape: () => act.current.close() }[event.key];
      if (!run) return;
      event.preventDefault();
      event.stopPropagation();
      run();
    };
    document.addEventListener('keydown', onKey, true);
    return () => document.removeEventListener('keydown', onKey, true);
  }, []);
  const { pilot, detail } = entry ?? {};
  const fix = detail && pilot?.fix && stageOf(detail, pilot) === 'ready' && detail.root === open.root ? pilot.fix : undefined;
  const whole: FileSource = { kind: 'branch' };
  return (
    <section ref={box} className="cp-git-code" aria-label={open.path}>
      <header className="cp-git-code__head">
        <button type="button" className="cp-icon-button" aria-label={words.back} title={`${words.back} (Esc)`} onClick={close}><BackIcon /></button>
        <FilePath path={open.path} />
        {file && <FileCounts file={file} />}
        <span className="cp-git__end">
          {fix && (open.source.kind === 'since' || open.source.kind === 'branch') && (
            <Segmented label={t.git.work.ranges.label} value={open.source.kind} onChange={(kind) => openFile(session.id, { ...open, source: kind === 'since' ? { kind: 'since', sha: fix.from } : whole })} items={[{ key: 'since', label: t.git.fix.only }, { key: 'branch', label: t.git.fix.whole }]} />
          )}
          {files && files.length > 1 && place >= 0 && (
            <>
              <span className="cp-git__quiet cp-git-code__place">{words.position(place + 1, files.length)}</span>
              <button type="button" className="cp-icon-button" disabled={place === 0} aria-label={words.previous} title={`${words.previous} (K)`} onClick={() => go(-1)}><ChevronUpIcon /></button>
              <button type="button" className="cp-icon-button" disabled={place === files.length - 1} aria-label={words.next} title={`${words.next} (J)`} onClick={() => go(1)}><ChevronDownIcon /></button>
            </>
          )}
          <ChoiceMenu className="cp-icon-button" label={words.view} trigger={<MoreIcon />} choices={[
            { key: 'split', label: words.split, ...(wide ? {} : { text: words.splitNarrow }), checked: split, toggle: true, icon: <ColumnsIcon />, run: () => set({ split: !split }) },
            { key: 'blanks', label: words.blanks, checked: blanks, toggle: true, icon: <SpaceIcon />, run: () => set({ blanks: !blanks }) },
            ...(open.root ? editors : []),
          ]} />
          {file && <button type="button" className="cp-button" data-size="small" aria-pressed={seen} title={`${words.seen} (V)`} onClick={() => act.current.toggle()}>{seen && <CheckIcon />}{words.seen}</button>}
        </span>
      </header>
      <div className="cp-git-code__body">
        {file ? <Diff key={`${rangeKey(open.source)} ${open.path}`} split={split && wide} session={session} file={file} open={open} threads={detail && open.source.kind !== 'work' ? detail.threads : NO_THREADS} url={detail?.state === 'open' || detail?.state === 'draft' ? detail.url : undefined} /> : <p className="cp-git__empty">{files ? words.gone : words.reading}</p>}
      </div>
      <PendingComments session={session} />
    </section>
  );
}
