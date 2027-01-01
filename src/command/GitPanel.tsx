import { useEffect, useEffectEvent, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { branchFrom, type GitAction, type GitFile, type GitOutcome, type GitRepo, type GitState } from '../../shared/git.ts';
import { agentClis } from '../../shared/providers.ts';
import { agentOn, type PullRequestLink, type SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { homeRelative, shortPath } from '../lib/format.ts';
import { agentName } from '../state/agent-name.ts';
import { batchesOf, countsOf, isTicked, pathKey, placesOf, prKey, rangeKey, repoNameOf, toneOf, useGit, viewOf, type FileSource, type GitPlace } from '../state/git.ts';
import { flowOf, liveLink, type GitFlow, type GitStatus, type GitStep } from '../state/git-steps.ts';
import { homeOf } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { gitSummary } from '../state/pending.ts';
import { usePendingLater } from '../state/pending-later.ts';
import { GitCode, PendingComments, useSourceFiles } from './GitCode.tsx';
import { ChoiceMenu, FileCounts, FilePath, Fold, MainAction, MainPair, Notice, StateRow, Tick, toastFailure, type Choice } from './GitParts.tsx';
import { CreatePullRequest, Ended, Feedback, Merge, OtherPullRequest, PullRequestStep, usePullRequest } from './GitPullRequest.tsx';
import { AutopilotSwitch, Foot, GitFootContext, LiveLog, statusWords, Timeline, useAutopilot, type AutopilotControl } from './GitSteps.tsx';
import { BranchIcon, ChevronDownIcon, CommitIcon, DownloadIcon, PlanIcon, RefreshIcon, SparklesIcon, TuneIcon, UndoIcon } from './Icons.tsx';
import { LineCounts } from './LineCounts.tsx';
import { AwayNote, useReach } from './MachineBadge.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Segmented } from './Segmented.tsx';
import { useCan, useCanSet } from './useCan.ts';
import { SureButton } from './Sure.tsx';

const FEW = 6;
const WATCHED: ReadonlySet<GitStatus['kind']> = new Set(['nothing', 'checking', 'waiting', 'elsewhere', 'ready', 'reading']);
const SUGGEST_DELAY_MS = 1200;
/** the changes a message was proposed for: asked once for the same ones */
const suggested = new Set<string>();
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
  const { show, read, readPr } = useGit.getState();
  const places = useMemo(() => placesOf((state ?? EMPTY).repos, session.pullRequests ?? []), [state, session.pullRequests]);
  const [first, setFirst] = useState<string | null>(null);
  const place = places.find((each) => each.key === (view.root ?? view.url ?? first)) ?? places.find((each) => each.repo?.files.some((file) => file.mine)) ?? places[0];
  const canAct = useCan('gitAct', session), reach = useReach(session.machine);
  const shownKey = place?.key ?? null, link = place && liveLink(place);
  useEffect(() => { setFirst(shownKey); }, [shownKey]);
  usePullRequest(session, link);
  const entry = link && prs[prKey(session.id, link.url)];
  const flow = useMemo(() => (state && place ? flowOf(state, place, entry) : null), [state, place, entry]);
  const control = useAutopilot(session, place, link, flow);
  if (!state && reach === null) return <section className="cp-git" aria-label={t.git.title}><AwayNote machine={session.machine} className="cp-git__away" /></section>;
  if (open && !center) return <GitCode session={session} open={open} />;
  const words = t.git, repo = place?.repo, theirs = !!entry?.detail && !entry.detail.mine;
  const refresh = () => { read(session.id); if (link) readPr(session.id, link.url); };
  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey) || event.defaultPrevented) return;
    event.preventDefault();
    event.currentTarget.querySelector<HTMLButtonElement>('[data-git-main]')?.click();
  };
  const select = (key: string) => { const next = places.find((each) => each.key === key); show(session.id, next?.repo ? { root: key, url: null } : { root: null, url: key }); };
  const base = link?.base ?? repo?.base;
  return (
    <section className="cp-git" aria-label={words.title} onKeyDown={onKeyDown}>
      {place && (
        <header className="cp-git__bar">
          <span className="cp-git__repo" title={repo ? shortPath(repo.root) : link?.repo}>{repoNameOf(place)}</span>
          <BranchIcon /><b title={repo?.branch ?? link?.head}>{repo ? repo.branch ?? words.detached : link?.head}</b>
          {base && !repo?.onBase && <span className="cp-git__into">{words.into(base)}</span>}
          <span className="cp-git__end">{canAct && flow && !flow.over && !theirs && link?.state !== 'closed' && (link ? link.forge === 'github' : !!repo?.remote && !repo.remote.forge) && <AutopilotSwitch control={control} />}</span>
        </header>
      )}
      <AwayNote machine={session.machine} className="cp-git__away" />
      {places.length > 1 && place && <div className="cp-git__where"><Places places={places} current={place} session={session} onSelect={select} /></div>}
      {!state ? <div className="cp-git__body"><EmptyState halo="busy" icon={<BranchIcon />} title={words.reading} /></div>
        : !place || !flow ? <div className="cp-git__body"><EmptyState halo="calm" icon={<BranchIcon />} title={words.work.noRepository} text={words.work.noRepositoryText} /><Outside files={state.outside} /></div>
          : theirs ? <OtherPullRequest session={session} detail={entry.detail!} pilot={entry.pilot} />
            : <Flow key={place.key} session={session} state={state} place={place} link={link} flow={flow} control={control} places={places} onRefresh={refresh} />}
    </section>
  );
}

function Flow({ session, state, place, link, flow, control, places, onRefresh }: { session: SessionInfo; state: GitState; place: GitPlace; link: PullRequestLink | undefined; flow: GitFlow; control: AutopilotControl; places: readonly GitPlace[]; onRefresh: () => void }) {
  const words = t.git, { repo } = place;
  const entry = useGit((s) => (link ? s.prs[prKey(session.id, link.url)] : undefined)), detail = entry?.detail;
  const reading = useGit((s) => !!s.open[session.id]);
  const canAct = useCan('gitAct', session);
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  const [opened, setOpened] = useState<{ at: GitStep; step: GitStep | null } | null>(null);
  const open = opened?.at === flow.step ? opened.step : flow.over ? null : flow.step;
  const current = flow.steps.indexOf(flow.step), at = (step: GitStep) => flow.steps.indexOf(step);
  const done = (step: GitStep) => flow.over || at(step) < current || (!!link && at(step) > current && (step === 'review' || step === 'pull'));
  const reachable = (step: GitStep) => (step === 'changes' ? !!repo : step === 'review' ? !!repo && (at(step) <= current || !!link) : at(step) <= current || (!!link && step !== 'merge'));
  const mine = repo?.files.filter((file) => file.mine) ?? [], counts = countsOf(mine);
  const ticks = useGit((s) => s.ticks[session.id]);
  const notes: Partial<Record<GitStep, ReactNode>> = {
    changes: repo && (flow.step === 'changes' && repo.files.length ? words.steps.picked(repo.files.filter((file) => isTicked(ticks, repo.root, file)).length, repo.files.length) : repo.commits.length ? words.steps.sent(repo.commits.length) : undefined),
    review: repo?.reviewed && words.steps.reviewed[repo.reviewed],
    pull: link && `#${link.number}`,
    feedback: flow.step === 'merge' ? words.steps.green : undefined,
  };
  const content: Record<GitStep, () => ReactNode> = {
    changes: () => repo && <Changes session={session} state={state} repo={repo} />,
    review: () => repo && <Review session={session} state={state} repo={repo} current={flow.step === 'review'} />,
    pull: () => (link ? <PullRequestStep link={link} detail={detail} /> : <CreatePullRequest session={session} place={place} />),
    feedback: () => (link && <Feedback session={session} link={link} entry={entry} />),
    merge: () => (link && detail && entry && <Merge session={session} detail={detail} pilot={entry.pilot} places={places} />),
  };
  const [title, text] = statusWords(flow.status);
  const working = session.state === 'work' || session.state === 'perm';
  const status = (
    <div className="cp-git__status" data-tone={flow.tone} role="status">
      <b>{title}</b>{text && <span title={text}>{text}</span>}
      <span className="cp-git__end">{flow.step === 'changes' && counts.added + counts.removed > 0 && <LineCounts added={counts.added} removed={counts.removed} />}<button type="button" className="cp-icon-button" aria-label={words.refresh} title={words.refresh} onClick={onRefresh}><RefreshIcon /></button></span>
    </div>
  );
  return (
    <GitFootContext value={slot}>
      <div className="cp-git__body" data-steps="">
        <Timeline flow={flow} status={status} steps={flow.steps.map((key) => ({ key, note: notes[key], content: content[key] }))} open={open} onOpen={(step) => setOpened({ at: flow.step, step })} reachable={reachable} done={done} live={flow.busy && working && <LiveLog sessionId={session.id} />} />
        {flow.over && detail && <Ended session={session} detail={detail} />}
        <ToFinish session={session} />
      </div>
      {!reading && <PendingComments session={session} />}
      {canAct && flow.driving && <footer className="cp-git__send cp-git__driving"><span>{WATCHED.has(flow.status.kind) ? words.autopilot.watching : words.autopilot.driving}</span><button type="button" className="cp-button" onClick={() => { void control.turn(false); }}>{words.autopilot.takeOver}</button></footer>}
      {canAct && flow.status.kind === 'stopped' && <footer className="cp-git__send">{flow.status.problem?.includes('\n') && <Notice tone="warn" title={title} log={flow.status.problem} />}<MainPair left={words.autopilot.takeOver} onLeft={() => { void control.turn(false); }} label={words.autopilot.again} onClick={() => { void control.turn(true); }} /></footer>}
      <div ref={setSlot} className="cp-git__slot" hidden={flow.driving || flow.status.kind === 'stopped' || !canAct} />
    </GitFootContext>
  );
}

function UpdateFromBase({ session, repo }: { session: SessionInfo; repo: GitRepo }) {
  const words = t.git;
  const [updating, setUpdating] = useState(false);
  const [failure, setFailure] = useState<Extract<GitOutcome, { ok: false }> | null>(null);
  const { act } = useGit.getState();
  if (!repo.behind || !repo.base || repo.operation) return null;
  const update = async () => {
    setUpdating(true);
    const outcome = await act(session.id, { kind: 'update', root: repo.root });
    setUpdating(false);
    setFailure(outcome.ok ? null : outcome);
  };
  if (failure) {
    return (
      <Notice
        tone="warn" title={words.commit.conflict(repo.base)}
        end={<>
          {failure.conflict && <button type="button" className="cp-button" data-size="small" onClick={() => { setFailure(null); void act(session.id, { kind: 'settle', root: repo.root, files: failure.conflict! }).then(toastFailure); }}>{words.commit.settle}</button>}
          <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => setFailure(null)}>{words.close}</button>
        </>}
      >{failure.why}{failure.conflict && ` ${failure.conflict.slice(0, 5).join(', ')}`}</Notice>
    );
  }
  return <StateRow icon={<DownloadIcon />} title={words.pr.behind(repo.base, repo.behind)} end={<button type="button" className="cp-button" data-size="small" disabled={updating} title={words.updateTitle(repo.base, repo.behind)} onClick={() => { void update(); }}>{updating && <span className="cp-git-spin" aria-hidden="true" />}{words.update}</button>} />;
}

function Places({ places, current, session, onSelect }: { places: readonly GitPlace[]; current: GitPlace; session: SessionInfo; onSelect: (key: string) => void }) {
  const prs = useGit((s) => s.prs);
  const label = (place: GitPlace) => { const tone = place.link && toneOf(place.link, prs[prKey(session.id, place.link.url)]); return <>{tone && <i className="cp-git-dot" data-tone={tone} />}{place.name}</>; };
  if (places.length <= 3) return <Segmented label={t.git.places} value={current.key} onChange={onSelect} items={places.map((place) => ({ key: place.key, label: label(place), title: place.repo ? homeRelative(place.repo.root) : place.link?.title }))} />;
  return <ChoiceMenu className="cp-button cp-git__picker" label={t.git.places} trigger={<>{label(current)}<ChevronDownIcon /></>} choices={places.map((place) => ({ key: place.key, label: place.name, text: place.repo ? place.repo.branch ?? '' : place.link?.title, checked: place.key === current.key, run: () => onSelect(place.key) }))} />;
}

function Changes({ session, state, repo }: { session: SessionInfo; state: GitState; repo: GitRepo }) {
  const ticks = useGit((s) => s.ticks[session.id]);
  const batches = useMemo(() => batchesOf(state.repos, ticks), [state.repos, ticks]);
  const canAct = useCan('gitAct', session);
  return (
    <>
      <FilesSection session={session} repo={repo} />
      {canAct && <UpdateFromBase session={session} repo={repo} />}
      <Commits session={session} repo={repo} />
      <Outside files={state.outside} />
      {canAct && <CommitBox key={repo.root} session={session} repo={repo} batches={batches} />}
    </>
  );
}

function Review({ session, state, repo, current }: { session: SessionInfo; state: GitState; repo: GitRepo; current: boolean }) {
  const words = t.git.review;
  const mine = useSessions((s) => s.preferences), preferences = useSessions((s) => homeOf(s, session).preferences) ?? mine, status = useSessions((s) => homeOf(s, session).workerStatus);
  const { act, openFile } = useGit.getState();
  const [busy, setBusy] = useState(false);
  const ready = agentClis(preferences).filter((cli) => status[cli] === 'ready' && cli !== session.provider && agentOn(cli, preferences));
  const run = async (action: GitAction) => { setBusy(true); toastFailure(await act(session.id, action)); setBusy(false); };
  const ask = (by?: string) => { void run({ kind: 'review', ...(by ? { by } : {}) }); };
  const [first, ...others] = ready;
  const choices: Choice[] = first ? [...others.map((cli) => ({ key: cli, label: words.by(agentName(cli, preferences)), run: () => ask(cli) })), { key: 'self', label: words.self, run: () => ask() }] : [];
  const idle = current && !state.reviewing && !state.fixing;
  return (
    <>
      {state.points.length > 0 ? (
        <ul className="cp-git__list">
          {state.points.map((point) => (
            <li key={point.id} className="cp-git-item">
              <div className="cp-git-item__text">
                <button type="button" className="cp-git-item__title" disabled={!point.path || !point.root} onClick={() => openFile(session.id, { root: point.root ?? repo.root, path: point.path, source: { kind: 'branch' }, ...(point.line ? { line: point.line } : {}) })}>{point.text}</button>
                {point.path && <span className="cp-git-item__from"><FilePath path={point.path} />{point.line}</span>}
              </div>
              {idle && <button type="button" className="cp-button" data-size="small" title={t.git.work.seenTitle} onClick={() => { void act(session.id, { kind: 'seen', point: point.id }); }}>{t.git.work.seen}</button>}
            </li>
          ))}
        </ul>
      ) : !state.reviewing && !state.fixing && <p className="cp-git__quiet">{repo.reviewed ? words[repo.reviewed] : words.title}</p>}
      {idle && (
        <Foot>
          {state.points.length ? <MainPair left={words.leave} onLeft={() => { void run({ kind: 'passReview', root: repo.root }); }} label={words.fix(state.points.length)} busy={busy} onClick={() => { void run({ kind: 'fixPoints', root: repo.root }); }} />
            : <MainPair left={words.pass} onLeft={() => { void run({ kind: 'passReview', root: repo.root }); }} label={words.ask} note={first ? words.by(agentName(first, preferences)) : undefined} busy={busy} choices={choices} onClick={() => ask(first)} />}
        </Foot>
      )}
    </>
  );
}

function FilesSection({ session, repo }: { session: SessionInfo; repo: GitRepo }) {
  const view = useGit((s) => viewOf(s.views, session.id));
  const chosen = view.range, sent = !repo.onBase && repo.commits.length > 0 && !repo.files.some((file) => file.mine);
  const range: FileSource = chosen.kind === 'commit' && !repo.commits.some((commit) => commit.sha === chosen.sha) ? { kind: 'work' } : chosen.kind === 'work' && sent ? { kind: 'branch' } : chosen;
  const files = useSourceFiles(session.id, repo.root, range);
  const words = t.git.work;
  const { show } = useGit.getState();
  const label = range.kind === 'commit' ? repo.commits.find((commit) => commit.sha === range.sha)?.subject ?? words.ranges.commit : words.ranges[range.kind as 'work' | 'branch' | 'since'];
  const work = range.kind === 'work';
  const own = work ? repo.files.filter((file) => file.mine) : files ?? [], others = repo.files.filter((file) => !file.mine);
  const ranges: Choice[] = [
    ...(sent ? [] : [{ key: 'work', label: words.ranges.work, checked: work, run: () => show(session.id, { range: { kind: 'work' } }) }]),
    ...(!repo.onBase ? [{ key: 'branch', label: words.ranges.branch, checked: range.kind === 'branch', run: () => show(session.id, { range: { kind: 'branch' } }) }] : []),
    ...repo.commits.slice(0, 12).map((commit): Choice => ({ key: commit.sha, label: commit.subject, icon: <CommitIcon />, checked: range.kind === 'commit' && range.sha === commit.sha, run: () => show(session.id, { range: { kind: 'commit', sha: commit.sha } }) })),
  ];
  return (
    <>
      {repo.commits.length > 0 && ranges.length > 1 && <ChoiceMenu quiet className="cp-button cp-git__range" label={words.ranges.label} trigger={<><span>{label}</span><ChevronDownIcon /></>} choices={ranges} />}
      {!work && !files ? <p className="cp-git__empty">{t.git.reading}</p> : <FileList key={rangeKey(range)} session={session} root={repo.root} files={own} source={range} ticks={work} />}
      {(work || sent) && others.length > 0 && <FileList session={session} root={repo.root} files={others} source={{ kind: 'work' }} ticks />}
      {repo.more > 0 && <p className="cp-git__empty">{words.hidden(repo.more)}</p>}
    </>
  );
}

export function FileList({ session, root, files, source, ticks = false }: { session: SessionInfo; root: string; files: readonly GitFile[]; source: FileSource; ticks?: boolean }) {
  const words = t.git.work;
  const ticked = useGit((s) => s.ticks[session.id]);
  const open = useGit((s) => s.open[session.id]);
  const canAct = useCan('gitAct', session) && ticks;
  const [undone, setUndone] = useState<{ path: string; undo: string } | null>(null);
  const [all, setAll] = useState(false);
  const shown = all || files.length <= FEW + 1 ? files : files.slice(0, FEW);
  const { tick, openFile, act } = useGit.getState();
  const discard = async (file: GitFile) => {
    const outcome = await act(session.id, { kind: 'discard', root, path: file.path });
    if (toastFailure(outcome) && outcome.ok && outcome.undo) setUndone({ path: file.path, undo: outcome.undo });
  };
  return (
    <ul className="cp-git__files">
      {shown.map((file) => (
        <li key={file.path} className="cp-git-file" data-off={canAct && !isTicked(ticked, root, file) ? true : undefined} data-open={open?.path === file.path && open.root === root ? true : undefined}>
          {canAct && <Tick checked={isTicked(ticked, root, file)} disabled={file.status === 'conflict'} label={words.tick(file.path)} onChange={(on) => tick(session.id, pathKey(root, file.path), on)} />}
          <button type="button" className="cp-git-file__open" aria-label={words.openFile(file.path)} onClick={() => openFile(session.id, { root, path: file.path, source })}><FilePath path={file.path} />{file.by && <span className="cp-git__who" title={words.by(file.by)}>{file.by}</span>}</button>
          <FileCounts file={file} />
          {canAct && file.status !== 'conflict' && <SureButton bare small tone="quiet" className="cp-git-file__undo" icon={<UndoIcon />} label={words.discard} ask={{ title: t.common.sure.restore(file.path.split('/').at(-1) ?? file.path), said: t.common.sure.restoreText, yes: t.common.sure.restoreYes, act: () => { void discard(file); } }} />}
        </li>
      ))}
      {files.length > FEW + 1 && <li><button type="button" className="cp-git__see" aria-expanded={all} onClick={() => setAll(!all)}>{all ? words.seeLess : words.seeOthers(files.length - FEW)}</button></li>}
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

function CommitBox({ session, repo, batches }: { session: SessionInfo; repo: GitRepo; batches: ReturnType<typeof batchesOf> }) {
  const words = t.git.commit;
  const draftKey = `commit ${session.id}`;
  const draft = useGit((s) => s.drafts[draftKey]);
  const { act, draft: setDraft } = useGit.getState();
  const suggests = useSessions((s) => (homeOf(s, session).preferences ?? s.preferences).gitSuggest), canTune = useCanSet('gitStyle');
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
  const write = async (asked = true) => {
    const batch = batches[0];
    if (!batch) return;
    setBusy('write');
    const outcome = await act(session.id, { kind: 'suggest', root: batch.repo.root, files: batch.files, for: 'commit' });
    setBusy(null);
    if ((asked ? toastFailure(outcome) : outcome.ok) && outcome.ok && outcome.text) setDraft(draftKey, outcome.text);
  };
  const stamp = batches.map(({ repo: { root, files }, files: ticked }) => `${root} ${ticked.map((path) => { const file = files.find((each) => each.path === path); return `${path}:${file?.added}:${file?.removed}`; }).join()}`).join('\n');
  const wanted = suggests && !working && !merging && !busy && !text && batches.length > 0 && !repo.flight && !suggested.has(`${session.id} ${stamp}`);
  const propose = useEffectEvent(() => { suggested.add(`${session.id} ${stamp}`); void write(false); });
  useEffect(() => {
    if (!wanted) return;
    const later = setTimeout(() => propose(), SUGGEST_DELAY_MS);
    return () => clearTimeout(later);
  }, [wanted]);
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
      ...(onBase.length ? [{ key: 'branch', label: words.branch, text: words.toBranch(onBase[0]!.repo.base ?? '', branch), run: () => { void run(true, branch); } }] : []),
    ];
    const note = working ? words.busy : onBase.length ? words.onBase(onBase[0]!.repo.base ?? '') : batches.length > 1 ? words.from(batches.map((batch) => ({ name: batch.repo.name, count: batch.files.length }))) : undefined;
    content = (
      <>
        <div className="cp-git__message">
          <textarea
            ref={field} rows={1} value={text} aria-label={words.message} placeholder={busy === 'write' ? words.writing : words.placeholder} onChange={(event) => setDraft(draftKey, event.target.value)}
            onKeyDown={(event) => { if (event.key === 'Enter' && !event.shiftKey && !event.metaKey && !event.ctrlKey && !event.nativeEvent.isComposing) event.preventDefault(); }}
          />
          <button type="button" className="cp-icon-button" aria-label={words.write} title={words.write} disabled={busy !== null} aria-busy={busy === 'write'} onClick={() => { void write(); }}>{busy === 'write' ? <span className="cp-git-spin" aria-hidden="true" /> : <SparklesIcon />}</button>
          {canTune && <button type="button" className="cp-icon-button" aria-label={words.tune} title={words.tune} onClick={() => useSessions.getState().openSettings(true, 'git')}><TuneIcon /></button>}
        </div>
        <MainAction label={ready ? words.push : busy === 'write' ? words.writing : words.writeFirst} note={note} busy={busy !== null} choices={ready && !busy ? choices : undefined} onClick={() => { void (ready ? run(true) : write()); }} />
      </>
    );
  } else if (repo.unpushed > 0) {
    content = <MainAction label={words.pushCommits(repo.unpushed)} busy={busy === 'commit'} onClick={() => { void single({ kind: 'push', root: repo.root }); }} />;
  }
  return content || notice ? <Foot>{notice}{content}</Foot> : null;
}
