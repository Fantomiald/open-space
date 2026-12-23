import { useEffect, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { branchFrom, type GitAction, type GitFile, type GitOutcome, type GitRepo, type GitState } from '../../shared/git.ts';
import { agentClis } from '../../shared/providers.ts';
import { agentOn, type SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { agentName } from '../state/agent-name.ts';
import { batchesOf, countsOf, isTicked, pathKey, placesOf, prKey, toneOf, useGit, viewOf, type FileSource, type GitPlace } from '../state/git.ts';
import { homeOf } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { gitSummary } from '../state/pending.ts';
import { usePendingLater } from '../state/pending-later.ts';
import { GitCode, PendingComments, useSourceFiles } from './GitCode.tsx';
import { ChoiceMenu, ConfirmButton, FileCounts, FilePath, Fold, MainAction, Notice, Section, Tick, type Choice } from './GitParts.tsx';
import { GitPullRequest } from './GitPullRequest.tsx';
import { BranchIcon, ChevronDownIcon, CommitIcon, DownloadIcon, ExternalLinkIcon, PlanIcon, RefreshIcon, SparklesIcon, UndoIcon } from './Icons.tsx';
import { LineCounts } from './LineCounts.tsx';
import { AwayNote, useReach } from './MachineBadge.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Segmented } from './Segmented.tsx';
import { useCan } from './useCan.ts';

const EMPTY: GitState = { repos: [], outside: [], points: [], reviewing: false };

export function useGitCount(session: SessionInfo | undefined): number | undefined {
  return useGit((s) => (session ? s.states[session.id]?.repos.reduce((sum, repo) => sum + repo.files.filter((file) => file.mine).length, 0) : undefined));
}

export function useGitState(session: SessionInfo | undefined, shown: boolean) {
  const reach = useReach(session?.machine);
  const id = session?.id, turns = session?.turns, live = useSessions((s) => s.connection === 'live'), stale = useGit((s) => (id ? s.stale[id] ?? 0 : 0));
  useEffect(() => { if (id && live && shown && reach !== null) useGit.getState().read(id); }, [id, live, shown, reach, turns, stale]);
}

export function GitPanel({ session, center = false }: { session: SessionInfo; center?: boolean }) {
  useGitState(session, !center);
  const state = useGit((s) => s.states[session.id]);
  const view = useGit((s) => viewOf(s.views, session.id));
  const open = useGit((s) => s.open[session.id]);
  const prs = useGit((s) => s.prs);
  const { show, read, readPr, act } = useGit.getState();
  const places = useMemo(() => placesOf((state ?? EMPTY).repos, session.pullRequests ?? []), [state, session.pullRequests]);
  const [first, setFirst] = useState<string | null>(null);
  const place = places.find((each) => each.key === (view.root ?? view.url ?? first)) ?? places.find((each) => each.repo?.files.some((file) => file.mine)) ?? places[0];
  const [outcome, setOutcome] = useState<{ kind: 'update'; root: string; result: GitOutcome } | null>(null);
  const [updating, setUpdating] = useState(false);
  const canAct = useCan('gitAct', session), reach = useReach(session.machine);
  const shownKey = place?.key ?? null;
  useEffect(() => { setFirst(shownKey); }, [shownKey]);
  if (!state && reach === null) return <section className="cp-git" aria-label={t.git.title}><AwayNote machine={session.machine} className="cp-git__away" /></section>;
  if (open && !center) return <GitCode session={session} open={open} />;
  const words = t.git, repo = place?.repo, link = place?.link;
  const tab = !repo && link ? 'pr' : view.tab;
  const total = (state ?? EMPTY).repos.reduce((sum, each) => sum + each.files.filter((file) => file.mine).length, 0);
  const tone = link ? toneOf(link, prs[prKey(session.id, link.url)]) : undefined;
  const refresh = () => { read(session.id); if (link) readPr(session.id, link.url); };
  const update = async () => {
    if (!repo?.base) return;
    setUpdating(true);
    const result = await act(session.id, { kind: 'update', root: repo.root });
    setUpdating(false);
    setOutcome({ kind: 'update', root: repo.root, result });
  };
  const failed = outcome && outcome.root === repo?.root && !outcome.result.ok ? outcome.result : null;
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey) || event.defaultPrevented) return;
    event.preventDefault();
    event.currentTarget.querySelector<HTMLButtonElement>('[data-git-main]')?.click();
  };
  const select = (key: string) => { const next = places.find((each) => each.key === key); show(session.id, next?.repo ? { root: key, url: null } : { root: null, url: key, tab: 'pr' }); };
  return (
    <section className="cp-git" aria-label={words.title} onKeyDown={onKeyDown}>
      <header className="cp-git__bar">
        <Segmented
          label={words.title} value={tab} onChange={(next) => show(session.id, { tab: next, ...(next === 'changes' && !repo ? { root: places.find((each) => each.repo)?.key ?? null, url: null } : {}) })}
          items={[
            { key: 'changes' as const, label: <>{words.changes}{total > 0 && <span className="cp-git__count">{total}</span>}</> },
            { key: 'pr' as const, label: <>{tone && <i className="cp-git-dot" data-tone={tone} />}{link ? words.pullRequestNumber(link.number) : words.pullRequest}</>, title: tone ? words.tones[tone] : undefined },
          ]}
        />
        <span className="cp-git__end">
          <button type="button" className="cp-icon-button" aria-label={words.refresh} title={words.refresh} onClick={refresh}><RefreshIcon /></button>
          {link && tab === 'pr' && <a className="cp-icon-button" href={link.url} target="_blank" rel="noreferrer" aria-label={words.open} title={words.open}><ExternalLinkIcon /></a>}
        </span>
      </header>
      <AwayNote machine={session.machine} className="cp-git__away" />
      {place && (
        <div className="cp-git__where">
          {places.length > 1 && <Places places={places} current={place} session={session} onSelect={select} />}
          <BranchIcon /><code title={repo?.branch ?? link?.head}>{repo ? repo.branch ?? words.detached : link?.head}</code>
          {(link?.base ?? repo?.base) && !repo?.onBase && <span className="cp-git__into">{words.into((tab === 'pr' && link?.base) || repo?.base || link?.base || '')}</span>}
          {canAct && !!repo?.behind && repo.base && !repo.operation && !failed && (
            <button type="button" className="cp-button cp-git__end" data-variant="quiet" data-size="small" disabled={updating} title={words.updateTitle(repo.base, repo.behind)} onClick={() => { void update(); }}>{updating ? <span className="cp-git-spin" aria-hidden="true" /> : <DownloadIcon />}{words.update(repo.base, repo.behind)}</button>
          )}
        </div>
      )}
      {failed && repo && (
        <div className="cp-git__top">
          <Notice
            tone="warn" title={words.commit.conflict(repo.base ?? '')}
            end={<>
              {failed.conflict && <button type="button" className="cp-button" data-size="small" onClick={() => { setOutcome(null); void act(session.id, { kind: 'settle', root: repo.root, files: failed.conflict! }).then(toastFailure); }}>{words.commit.settle}</button>}
              <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => setOutcome(null)}>{words.close}</button>
            </>}
          >{failed.why}{failed.conflict && ` ${failed.conflict.slice(0, 5).join(', ')}`}</Notice>
        </div>
      )}
      {!state ? <div className="cp-git__body"><EmptyState halo="busy" icon={<BranchIcon />} title={words.reading} /></div>
        : tab === 'pr' ? <GitPullRequest key={place?.key ?? 'none'} session={session} place={place} places={places} />
          : <Changes session={session} state={state} place={place} />}
    </section>
  );
}

export function toastFailure(outcome: GitOutcome) {
  if (!outcome.ok) useSessions.getState().toast('error', outcome.why);
  return outcome.ok;
}

function Places({ places, current, session, onSelect }: { places: readonly GitPlace[]; current: GitPlace; session: SessionInfo; onSelect: (key: string) => void }) {
  const prs = useGit((s) => s.prs);
  const label = (place: GitPlace) => { const tone = place.link && toneOf(place.link, prs[prKey(session.id, place.link.url)]); return <>{tone && <i className="cp-git-dot" data-tone={tone} />}{place.name}</>; };
  if (places.length <= 3) return <Segmented label={t.git.places} value={current.key} onChange={onSelect} items={places.map((place) => ({ key: place.key, label: label(place), title: place.repo ? homeRelative(place.repo.root) : place.link?.title }))} />;
  return <ChoiceMenu className="cp-button cp-git__picker" label={t.git.places} trigger={<>{label(current)}<ChevronDownIcon /></>} choices={places.map((place) => ({ key: place.key, label: place.name, text: place.repo ? place.repo.branch ?? '' : place.link?.title, checked: place.key === current.key, run: () => onSelect(place.key) }))} />;
}

function Changes({ session, state, place }: { session: SessionInfo; state: GitState; place: GitPlace | undefined }) {
  const words = t.git.work, repo = place?.repo;
  const ticks = useGit((s) => s.ticks[session.id]);
  const batches = useMemo(() => batchesOf(state.repos, ticks), [state.repos, ticks]);
  const canAct = useCan('gitAct', session), reading = useGit((s) => !!s.open[session.id]);
  if (!repo) return <div className="cp-git__body"><EmptyState halo="calm" icon={<BranchIcon />} title={words.noRepository} text={words.noRepositoryText} /><Outside files={state.outside} /></div>;
  const mine = repo.files.filter((file) => file.mine), conflicts = repo.files.filter((file) => file.status === 'conflict').length, counts = countsOf(mine);
  const title = state.points.length ? words.look(state.points.length) : conflicts ? words.conflicts(conflicts) : mine.length ? words.files(mine.length) : repo.operation === 'merge' ? words.merging : repo.unpushed ? words.unpushed(repo.unpushed) : repo.commits.length ? words.clean : words.nothing;
  return (
    <>
      <div className="cp-git__body">
        <header className="cp-git__lead">
          <div>
            <h2>{title}</h2>
            {mine.length > 0 ? <p><LineCounts added={counts.added} removed={counts.removed} /></p> : !repo.commits.length && !repo.unpushed && !conflicts && <p>{words.nothingText}</p>}
          </div>
          {canAct && mine.length > 0 && <ReviewButton session={session} reviewing={state.reviewing} />}
        </header>
        {state.points.length > 0 && (
          <Section title={words.points} note={words.pointsFrom}>
            <ul className="cp-git__list">
              {state.points.map((point) => (
                <li key={point.id} className="cp-git-item">
                  <div className="cp-git-item__text">
                    <button type="button" className="cp-git-item__title" disabled={!point.path || !point.root} onClick={() => useGit.getState().openFile(session.id, { root: point.root ?? repo.root, path: point.path, source: { kind: 'work' }, ...(point.line ? { line: point.line } : {}) })}>{point.text}</button>
                    {point.path && <span className="cp-git-item__from"><FilePath path={point.path} /></span>}
                  </div>
                  <button type="button" className="cp-button" data-size="small" title={words.seenTitle} onClick={() => { void useGit.getState().act(session.id, { kind: 'seen', point: point.id }); }}>{words.seen}</button>
                </li>
              ))}
            </ul>
          </Section>
        )}
        <FilesSection session={session} repo={repo} />
        <Commits session={session} repo={repo} />
        <Outside files={state.outside} />
        <ToFinish session={session} />
      </div>
      {!reading && <PendingComments session={session} />}
      {canAct && <CommitBox key={repo.root} session={session} repo={repo} batches={batches} hasPr={!!place?.link && place.link.state !== 'merged' && place.link.state !== 'closed'} />}
    </>
  );
}

function ReviewButton({ session, reviewing }: { session: SessionInfo; reviewing: boolean }) {
  const words = t.git.work;
  const local = useSessions((s) => s.preferences), preferences = useSessions((s) => homeOf(s, session).preferences) ?? local, status = useSessions((s) => homeOf(s, session).workerStatus);
  const ready = agentClis(preferences).filter((cli) => status[cli] === 'ready' && agentOn(cli, preferences));
  if (reviewing) return <span className="cp-git__quiet cp-git__busy"><span className="cp-git-spin" aria-hidden="true" />{words.reviewing}</span>;
  const review = (by?: string) => { void useGit.getState().act(session.id, { kind: 'review', ...(by ? { by } : {}) }).then(toastFailure); };
  if (!ready.length) return <button type="button" className="cp-button" data-size="small" title={words.reviewTitle} onClick={() => review()}>{words.review}</button>;
  const choices: Choice[] = [...ready.map((cli) => ({ key: cli, label: words.reviewBy(agentName(cli, preferences)), run: () => review(cli) })), { key: 'self', label: words.reviewSelf, run: () => review() }];
  return <ChoiceMenu className="cp-button cp-git__picker" label={words.reviewTitle} trigger={<>{words.review}<ChevronDownIcon /></>} choices={choices} />;
}

function FilesSection({ session, repo }: { session: SessionInfo; repo: GitRepo }) {
  const view = useGit((s) => viewOf(s.views, session.id));
  const chosen = view.range;
  const range: FileSource = chosen.kind === 'commit' && !repo.commits.some((commit) => commit.sha === chosen.sha) ? { kind: 'work' } : chosen;
  const files = useSourceFiles(session.id, repo.root, range);
  const words = t.git.work;
  const { show } = useGit.getState();
  const label = range.kind === 'commit' ? repo.commits.find((commit) => commit.sha === range.sha)?.subject ?? words.ranges.commit : words.ranges[range.kind as 'work' | 'branch' | 'since'];
  const work = range.kind === 'work';
  const own = work ? repo.files.filter((file) => file.mine) : files ?? [], others = work ? repo.files.filter((file) => !file.mine) : [];
  const ranges: Choice[] = [
    { key: 'work', label: words.ranges.work, checked: work, run: () => show(session.id, { range: { kind: 'work' } }) },
    ...(!repo.onBase ? [{ key: 'branch', label: words.ranges.branch, checked: range.kind === 'branch', run: () => show(session.id, { range: { kind: 'branch' } }) }] : []),
    ...repo.commits.slice(0, 12).map((commit): Choice => ({ key: commit.sha, label: commit.subject, icon: <CommitIcon />, checked: range.kind === 'commit' && range.sha === commit.sha, run: () => show(session.id, { range: { kind: 'commit', sha: commit.sha } }) })),
  ];
  if (work && !own.length && !others.length && !repo.commits.length) return null;
  return (
    <>
      <Section
        title={words.list} note={own.length ? words.count(own.length) : undefined}
        end={ranges.length > 1 && <ChoiceMenu quiet className="cp-button cp-git__range" label={words.ranges.label} trigger={<><span>{label}</span><ChevronDownIcon /></>} choices={ranges} />}
      >
        {!work && !files ? <p className="cp-git__empty">{t.git.reading}</p> : <FileList session={session} root={repo.root} files={own} source={range} ticks={work} />}
        {work && !own.length && <p className="cp-git__empty">{words.committed}</p>}
      </Section>
      {others.length > 0 && <Fold title={words.others} note={words.othersNote(others.length)}><FileList session={session} root={repo.root} files={others} source={range} ticks />{repo.more > 0 && <p className="cp-git__empty">{words.hidden(repo.more)}</p>}</Fold>}
    </>
  );
}

export function FileList({ session, root, files, source, ticks = false }: { session: SessionInfo; root: string; files: readonly GitFile[]; source: FileSource; ticks?: boolean }) {
  const words = t.git.work;
  const ticked = useGit((s) => s.ticks[session.id]);
  const open = useGit((s) => s.open[session.id]);
  const canAct = useCan('gitAct', session) && ticks;
  const [undone, setUndone] = useState<{ path: string; undo: string } | null>(null);
  const { tick, openFile, act } = useGit.getState();
  const discard = async (file: GitFile) => {
    const outcome = await act(session.id, { kind: 'discard', root, path: file.path });
    if (toastFailure(outcome) && outcome.ok && outcome.undo) setUndone({ path: file.path, undo: outcome.undo });
  };
  return (
    <ul className="cp-git__files">
      {files.map((file) => (
        <li key={file.path} className="cp-git-file" data-open={open?.path === file.path && open.root === root ? true : undefined}>
          {canAct && <Tick checked={isTicked(ticked, root, file)} disabled={file.status === 'conflict'} label={words.tick(file.path)} onChange={(on) => tick(session.id, pathKey(root, file.path), on)} />}
          <button type="button" className="cp-git-file__open" aria-label={words.openFile(file.path)} onClick={() => openFile(session.id, { root, path: file.path, source })}><FilePath path={file.path} />{file.by && <span className="cp-git__quiet">{words.by(file.by)}</span>}</button>
          <FileCounts file={file} />
          {canAct && file.status !== 'conflict' && <ConfirmButton className="cp-icon-button cp-git-file__undo" label={words.discard} confirm={words.discardAgain} onConfirm={() => { void discard(file); }}><UndoIcon /></ConfirmButton>}
        </li>
      ))}
      {undone && (
        <li className="cp-git-file cp-git-file--undone" role="status">
          <span>{words.discarded(undone.path.split('/').at(-1) ?? undone.path)}</span>
          <button type="button" className="cp-button" data-size="small" onClick={() => { void act(session.id, { kind: 'restore', root, undo: undone.undo }).then(toastFailure); setUndone(null); }}>{words.restore}</button>
        </li>
      )}
    </ul>
  );
}

function Commits({ session, repo }: { session: SessionInfo; repo: GitRepo }) {
  const words = t.git.work;
  if (!repo.commits.length) return null;
  return (
    <Fold title={words.commits} note={String(repo.commits.length)}>
      <ul className="cp-git__list cp-git__commits">
        {repo.commits.map((commit) => (
          <li key={commit.sha}>
            <button type="button" onClick={() => useGit.getState().show(session.id, { range: { kind: 'commit', sha: commit.sha } })}><CommitIcon /><span>{commit.subject}</span>{!commit.pushed && <small>{words.local}</small>}<code>{commit.sha.slice(0, 7)}</code></button>
          </li>
        ))}
      </ul>
    </Fold>
  );
}

const Outside = ({ files }: { files: readonly string[] }) => (files.length ? <Fold title={t.git.work.outside} note={t.git.work.count(files.length)}><ul className="cp-git__files">{files.map((file) => <li key={file} className="cp-git-file"><FilePath path={homeRelative(file)} /></li>)}</ul></Fold> : null);

function ToFinish({ session }: { session: SessionInfo }) {
  const putOff = usePendingLater((s) => s.putOff);
  const items = session.pending ?? [];
  const git = session.git ? gitSummary(session.git) : null;
  if (!items.length) return null;
  const words = t.focus;
  return (
    <section className="cp-work__finish" aria-label={words.toFinish}>
      <header><PlanIcon /><b>{words.toFinish}</b><button type="button" className="cp-work__later" onClick={() => putOff(session)}>{words.toFinishLater}</button></header>
      <ul>{items.map((item) => <li key={item.id}>{item.text}</li>)}{git && <li>{git}</li>}</ul>
    </section>
  );
}

type Refusal = { root: string; name: string; outcome: Extract<GitOutcome, { ok: false }>; committed: boolean };

function CommitBox({ session, repo, batches, hasPr }: { session: SessionInfo; repo: GitRepo; batches: ReturnType<typeof batchesOf>; hasPr: boolean }) {
  const words = t.git.commit;
  const draftKey = `commit ${session.id}`;
  const draft = useGit((s) => s.drafts[draftKey]);
  const { act, draft: setDraft, show } = useGit.getState();
  const [busy, setBusy] = useState<'commit' | 'write' | null>(null);
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const merging = batches.find((batch) => batch.repo.operation === 'merge');
  const text = draft ?? (merging ? words.merge(merging.repo.base ?? '') : '');
  const working = session.state === 'work' || session.state === 'perm';
  useEffect(() => {
    const element = field.current;
    if (!element) return;
    element.style.setProperty('height', 'auto');
    element.style.setProperty('height', `${Math.min(element.scrollHeight, 160)}px`);
  }, [text, batches.length]);
  const run = async (push: boolean, branch?: string): Promise<boolean> => {
    setBusy('commit');
    setRefusal(null);
    let unsent: Refusal | null = null;
    for (const batch of batches) {
      const outcome = await act(session.id, { kind: 'commit', root: batch.repo.root, message: text, files: batch.files, push, ...(branch && batch.repo.onBase ? { branch } : {}) });
      if (outcome.ok) continue;
      const refused = { root: batch.repo.root, name: batch.repo.name, outcome, committed: outcome.refused === 'push' };
      if (refused.committed) { unsent ??= refused; continue; }
      setBusy(null);
      setRefusal(refused);
      return false;
    }
    setBusy(null);
    setRefusal(unsent);
    setDraft(draftKey, null);
    return !unsent;
  };
  const single = async (action: GitAction) => {
    setBusy('commit');
    setRefusal(null);
    const outcome = await act(session.id, action);
    setBusy(null);
    if (!outcome.ok) setRefusal({ root: repo.root, name: repo.name, outcome, committed: true });
  };
  const retry = async (refused: Refusal) => {
    setBusy('commit');
    const taken = await act(session.id, { kind: 'update', root: refused.root, own: true });
    const outcome = taken.ok ? await act(session.id, { kind: 'push', root: refused.root }) : taken;
    setBusy(null);
    setRefusal(outcome.ok ? null : { ...refused, outcome: { ...outcome, refused: 'push' } });
  };
  const write = async () => {
    const batch = batches[0];
    if (!batch) return;
    setBusy('write');
    const outcome = await act(session.id, { kind: 'suggest', root: batch.repo.root, files: batch.files, for: 'commit' });
    setBusy(null);
    if (toastFailure(outcome) && outcome.ok && outcome.text) setDraft(draftKey, outcome.text);
  };
  const branch = branchFrom(text);
  const onBase = batches.filter((batch) => batch.repo.onBase);
  const notice = refusal && (
    <Notice
      tone={refusal.outcome.refused ? 'bad' : 'warn'} title={`${refusal.outcome.refused === 'push' ? words.refusedPush : words.refused}${batches.length > 1 || refusal.root !== repo.root ? ` (${refusal.name})` : ''}`} log={refusal.outcome.why}
      end={<>
        {refusal.outcome.refused === 'commit' && <button type="button" className="cp-button" data-size="small" onClick={() => { void act(session.id, { kind: 'repair', root: refusal.root, output: refusal.outcome.why.slice(-4000) }).then((outcome) => { if (toastFailure(outcome)) setRefusal(null); }); }}>{words.repair}</button>}
        {refusal.outcome.refused === 'push' && <button type="button" className="cp-button" data-size="small" disabled={busy !== null} onClick={() => { void retry(refusal); }}>{words.catchUp}</button>}
        <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => setRefusal(null)}>{t.git.close}</button>
      </>}
    >{refusal.committed && refusal.outcome.refused === 'push' ? words.committedOnly : null}</Notice>
  );
  let content: ReactNode = null;
  if (batches.length) {
    const ready = !!text.trim();
    const choices: Choice[] = [
      { key: 'only', label: words.only, text: words.onlyText, run: () => { void run(false); } },
      ...(!hasPr ? [{ key: 'open', label: words.open, text: onBase.length ? words.toBranch(onBase[0]!.repo.base ?? '', branch) : words.openText, run: () => { void run(false, branch).then((done) => { if (done) show(session.id, { tab: 'pr' }); }); } }] : []),
    ];
    const note = working ? words.busy : onBase.length ? words.onBase(onBase[0]!.repo.base ?? '') : words.from(batches.map((batch) => ({ name: batch.repo.name, count: batch.files.length })));
    content = (
      <>
        <div className="cp-git__message">
          <textarea
            ref={field} rows={1} value={text} aria-label={words.message} placeholder={busy === 'write' ? words.writing : words.placeholder} onChange={(event) => setDraft(draftKey, event.target.value)}
            onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.nativeEvent.isComposing) event.preventDefault(); }}
          />
          <button type="button" className="cp-icon-button" aria-label={words.write} title={words.write} disabled={busy !== null} aria-busy={busy === 'write'} onClick={() => { void write(); }}>{busy === 'write' ? <span className="cp-git-spin" aria-hidden="true" /> : <SparklesIcon />}</button>
        </div>
        <MainAction label={ready ? words.push : busy === 'write' ? words.writing : words.writeFirst} note={note} busy={busy !== null} choices={ready && !busy ? choices : undefined} onClick={() => { void (ready ? run(true) : write()); }} />
      </>
    );
  } else if (repo.unpushed > 0) {
    content = <MainAction label={words.pushCommits(repo.unpushed)} busy={busy === 'commit'} onClick={() => { void single({ kind: 'push', root: repo.root }); }} />;
  } else if (!hasPr && repo.commits.length > 0 && !repo.onBase && repo.remote) {
    content = <MainAction label={words.createPr} onClick={() => show(session.id, { tab: 'pr' })} />;
  }
  return content || notice ? <footer className="cp-git__send">{notice}{content}</footer> : null;
}
