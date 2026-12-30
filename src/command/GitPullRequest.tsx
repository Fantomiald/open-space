import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import { boardOf, fixable, stageOf, tickedFirst, type GitOutcome, type MergeMethod, type PrAction, type PrBoard, type PrCheck, type PrDetail, type PrPilot, type PrPoint, type PrStage, type PrThread } from '../../shared/git.ts';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { checksCount, firstWords, prKey, repliesOf, replyKey, useGit, type GitPlace, type PrEntry } from '../state/git.ts';
import { useSessions } from '../state/sessions.ts';
import { askSure } from '../state/sure.ts';
import { Copyable } from './Copyable.tsx';
import { useSourceFiles } from './GitCode.tsx';
import { FileList } from './GitPanel.tsx';
import { Face, FilePath, Fold, MainAction, Notice, Section, StateRow, Tick, toastFailure, type Choice } from './GitParts.tsx';
import { Foot } from './GitSteps.tsx';
import { AgentIcon, AlertIcon, CheckIcon, CommitIcon, ExternalLinkIcon, FailedIcon, PendingIcon, PlusIcon, QuestionIcon, RefreshIcon, StartingIcon, SparklesIcon } from './Icons.tsx';
import { useReach } from './MachineBadge.tsx';
import { Prose } from './Prose.tsx';
import { Switch } from './Switch.tsx';
import { useCan } from './useCan.ts';
import { SureButton } from './Sure.tsx';

const READ_EVERY_MS = 30_000;

export function usePullRequest(session: SessionInfo, link: PullRequestLink | undefined) {
  const live = useSessions((s) => s.connection === 'live'), reach = useReach(session.machine), url = link?.forge === 'github' ? link.url : undefined;
  useEffect(() => {
    if (!live || reach === null || !url) return;
    const read = () => { if (document.visibilityState === 'visible') useGit.getState().readPr(session.id, url, true); };
    read();
    const again = setInterval(read, READ_EVERY_MS);
    return () => clearInterval(again);
  }, [live, reach, url, session.id]);
}

function ConnectForge({ forge, on, found, checked }: { forge: 'github' | 'gitlab'; on: boolean; found: boolean; checked: boolean }) {
  const words = { ...t.git.connect, ...(forge === 'gitlab' ? t.git.connect.gitlab : {}) };
  const cli = forge === 'gitlab' ? 'glab' : 'gh';
  const { send, setPreferences } = useSessions.getState();
  const forges = useSessions((s) => s.preferences.forges);
  return (
    <div className="cp-git-connect">
      <b>{words.title}</b><p>{words.text}</p>
      {checked && !found ? <div className="cp-agent-step"><span>{words.missing}</span><Copyable text={IS_WINDOWS ? `winget install --id ${forge === 'gitlab' ? 'GLab.GLab' : 'GitHub.cli'}` : `brew install ${cli}`} /></div>
        : on && checked && <div className="cp-agent-step"><span>{words.signIn}</span><Copyable text={`${cli} auth login`} /></div>}
      {!on && (found || !checked) ? <button type="button" className="cp-button" data-variant="primary" data-git-main onClick={() => setPreferences({ forges: { ...forges, [forge]: true } })}>{words.on}</button>
        : <button type="button" className="cp-button" data-git-main disabled={!checked} onClick={() => send({ t: 'forges' })}>{checked ? <RefreshIcon /> : <StartingIcon />}{checked ? words.recheck : words.checking}</button>}
    </div>
  );
}

export function CreatePullRequest({ session, place }: { session: SessionInfo; place: GitPlace }) {
  const words = t.git.create, repo = place.repo;
  const key = `create ${repo?.root}`;
  const forge = repo?.remote?.forge ?? 'github';
  const on = useSessions((s) => s.preferences.forges?.[forge] === true), status = useSessions((s) => s.forges?.find((each) => each.forge === forge));
  const limited = !useCan('forges', session), allowed = useCan('gitAct', session);
  const drafts = useGit((s) => s.drafts);
  const { draft, act } = useGit.getState();
  const draftFirst = useSessions((s) => s.preferences.gitDraft);
  const [asDraft, setAsDraft] = useState(draftFirst);
  const [busy, setBusy] = useState<'open' | 'write' | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  if (!limited && (!on || !status?.version || !status.accounts.length)) return <ConnectForge forge={forge} on={on} found={!!status?.version} checked={!!status} />;
  if (!repo?.commits.length) return null;
  const title = drafts[`${key} title`] ?? (repo.commits.length === 1 ? repo.commits[0]!.subject : session.title ?? repo.commits.at(-1)!.subject), body = drafts[`${key} body`] ?? '';
  const mine = repo.files.filter((file) => file.mine).length;
  const write = async () => {
    setBusy('write');
    const outcome = await act(session.id, { kind: 'suggest', root: repo.root, files: [], for: 'pullRequest' });
    setBusy(null);
    if (!toastFailure(outcome) || !outcome.ok) return;
    if (outcome.title) draft(`${key} title`, outcome.title);
    if (outcome.text) draft(`${key} body`, outcome.text);
  };
  const open = async () => {
    setBusy('open');
    setFailure(null);
    const outcome = await act(session.id, { kind: 'open', root: repo.root, title: title.trim(), body, draft: asDraft });
    setBusy(null);
    if (!outcome.ok) { setFailure(outcome.why); return; }
    draft(`${key} title`, null);
    draft(`${key} body`, null);
  };
  return (
    <>
      <div className="cp-git__title"><input className="cp-git__input" value={title} maxLength={256} aria-label={words.name} placeholder={words.name} onChange={(event) => draft(`${key} title`, event.target.value)} autoComplete="off" /><button type="button" className="cp-icon-button" disabled={busy !== null} aria-label={words.write} title={words.write} onClick={() => { void write(); }}>{busy === 'write' ? <span className="cp-git-spin" aria-hidden="true" /> : <SparklesIcon />}</button></div>
      <textarea className="cp-git__input" rows={4} value={body} aria-label={words.body} placeholder={words.bodyPlaceholder} onChange={(event) => draft(`${key} body`, event.target.value)} />
      <div className="cp-git__option"><span>{words.draft}</span><Switch label={words.draft} checked={asDraft} onChange={setAsDraft} /></div>
      {mine > 0 && <p className="cp-git__quiet">{words.left(mine)}</p>}
      {allowed && (
        <Foot>
          {failure && <Notice tone="bad" title={words.refused} log={failure} />}
          <MainAction label={words.go} busy={busy === 'open'} disabled={!title.trim() || busy !== null} onClick={() => { void open(); }} />
        </Foot>
      )}
    </>
  );
}

export function PullRequestStep({ link, detail }: { link: PullRequestLink; detail: PrDetail | undefined }) {
  return (
    <>
      <p className="cp-git__name">{detail?.title ?? link.title}</p>
      {link.forge !== 'github' && <p className="cp-git__quiet">{t.git.pr.noGitea}</p>}
      {detail?.body.trim() && <Prose text={detail.body} className="cp-git__description" />}
      <a className="cp-git__see" href={link.url} target="_blank" rel="noreferrer">{t.git.open}<ExternalLinkIcon /></a>
    </>
  );
}

export function Ended({ session, detail }: { session: SessionInfo; detail: PrDetail }) {
  if (detail.state !== 'merged' || session.state !== 'wait') return null;
  return <Foot><MainAction label={t.git.pr.rest} onClick={() => useSessions.getState().send({ t: 'rest', sessionId: session.id })} /></Foot>;
}

function useActions(session: SessionInfo, detail: PrDetail) {
  const [busy, setBusy] = useState<PrAction['kind'] | null>(null);
  const run = async (action: PrAction) => {
    setBusy(action.kind);
    const outcome = await useGit.getState().actPr(session.id, detail.url, action);
    setBusy(null);
    return toastFailure(outcome);
  };
  return { busy, run };
}
type Run = ReturnType<typeof useActions>['run'];

export function Feedback({ session, link, entry }: { session: SessionInfo; link: PullRequestLink; entry: PrEntry | undefined }) {
  if (entry?.detail) return <OwnPullRequest session={session} detail={entry.detail} pilot={entry.pilot} />;
  if (entry?.error) return <Notice tone="bad" title={t.git.pr.failed} end={<button type="button" className="cp-button" data-size="small" onClick={() => useGit.getState().readPr(session.id, link.url)}>{t.git.refresh}</button>}>{entry.error}</Notice>;
  return <p className="cp-git__quiet">{t.git.pr.reading}</p>;
}

function OwnPullRequest({ session, detail, pilot }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot }) {
  const words = t.git.pr;
  const whole = boardOf(detail, pilot), stage = stageOf(detail, pilot, whole);
  const waiting = (group: readonly PrPoint[]) => group.filter((point) => !pilot.fix?.items.includes(point.id));
  const board: PrBoard = { ...whole, blocks: waiting(whole.blocks), fix: waiting(whole.fix), unsorted: waiting(whole.unsorted), leave: pilot.fix ? [] : whole.leave }, points = fixable(board);
  const { busy, run } = useActions(session, detail);
  const canAct = useCan('prAct', session);
  const [changed, setChanged] = useState<Readonly<Record<string, boolean>>>({});
  const first = new Set(tickedFirst(points)), ticked = points.filter((point) => changed[point.id] ?? first.has(point.id)).map((point) => point.id);
  const drafts = useGit((s) => s.drafts);
  const ended = detail.state === 'merged' || detail.state === 'closed', locked = !!pilot.fix || ended;
  const working = session.state === 'work' || session.state === 'perm';
  const canFix = canAct && !locked && !!detail.root && !working;
  const row = { session, detail, pilot, run, busy, canAct: canAct && !ended, canFix };
  const ticks = canFix && pilot.mode === 'manual', asked = board.ask.length === 1 ? board.ask[0] : undefined;
  const list = (group: readonly PrPoint[], tick: boolean) => group.length > 0 && (
    <ul className="cp-git__list">
      {group.map((point) => <Point key={point.id} point={point} {...row} asked={point === asked} {...(tick && ticks && points.length > 1 ? { ticked: ticked.includes(point.id), onTick: (on: boolean) => setChanged((before) => ({ ...before, [point.id]: on })) } : {})} />)}
    </ul>
  );
  const answers = board.leave.filter((point) => point.verdict?.reply).length;
  const threads = (group: readonly PrPoint[]) => group.filter((point) => point.thread), conflicts = [...board.ask, ...board.blocks].filter((point) => point.kind === 'conflict');
  const failing = board.blocks.filter((point) => point.check);
  return (
    <>
      {pilot.problem && !pilot.stopped && <Notice tone="warn" title={pilot.problem} />}
      {pilot.fix && pilot.fix.status !== 'working' && !(pilot.mode === 'auto' && pilot.fix.auto) && detail.root && <FixCard session={session} detail={detail} pilot={pilot} root={detail.root} />}
      <Checks detail={detail} run={run} canAct={row.canAct && pilot.mode === 'manual'}>{list(failing, true)}</Checks>
      <Reviewers detail={detail} run={run} canAct={row.canAct && detail.canWrite} />
      {list(threads(board.ask), false)}
      {list(threads(board.fix), true)}
      {pilot.busy === 'triage' ? <p className="cp-git__quiet cp-git__busy"><span className="cp-git-spin" aria-hidden="true" />{words.triaging}</p>
        : board.unsorted.length > 1 && ticks && <button type="button" className="cp-git__see" title={words.triageTitle} disabled={busy !== null} onClick={() => { void run({ kind: 'triage' }); }}>{words.triage(board.unsorted.length)}</button>}
      {list(board.unsorted, true)}
      {board.leave.length > 0 && <Fold title={words.leave} note={[String(board.leave.length), answers ? words.ready(answers) : ''].filter(Boolean).join(', ')}>{list(board.leave, false)}</Fold>}
      {board.done.length > 0 && <Fold title={words.done} note={words.points(board.done.length)}><ul className="cp-git__list">{board.done.map((point) => <li key={point.id} className="cp-git-done"><CheckIcon /><span>{titleOf(point)}</span></li>)}</ul></Fold>}
      {!ended && (detail.conflicts ? <StateRow icon={<AlertIcon />} tone="warn" title={words.conflict(detail.base)} open>{list(conflicts, true)}</StateRow> : !detail.computing && <StateRow icon={<CheckIcon />} tone="good" title={words.noConflict(detail.base)} />)}
      {canAct && (asked && row.canAct && stage === 'decide' ? <Foot><Choose point={asked} run={run} canFix={canFix} auto={pilot.mode === 'auto'} wide /></Foot>
        : <Footer session={session} detail={detail} pilot={pilot} stage={stage} ticked={ticks ? ticked : []} points={points} run={run} busy={busy} drafts={drafts} working={working} />)}
    </>
  );
}

function Footer({ session, detail, pilot, stage, ticked, points, run, busy, drafts, working }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; stage: PrStage; ticked: readonly string[]; points: readonly PrPoint[]; run: Run; busy: PrAction['kind'] | null; drafts: Readonly<Record<string, string>>; working: boolean }) {
  const words = t.git.pr, fixWords = t.git.fix;
  if (detail.state === 'merged') return null;
  if (detail.state === 'closed') return <Foot><MainAction label={words.reopen} busy={busy === 'reopen'} onClick={() => { void run({ kind: 'reopen' }); }} /></Foot>;
  if (detail.moved && detail.root) return <Foot><CatchUp session={session} detail={detail} root={detail.root} working={working} /></Foot>;
  if (pilot.fix?.status === 'working') return <Foot><button type="button" className="cp-button" onClick={() => useSessions.getState().send({ t: 'interrupt', sessionId: session.id })}>{words.stop}</button></Foot>;
  if (pilot.fix) {
    const replies = repliesOf(detail, pilot, drafts).filter((reply) => reply.text.trim()), code = (pilot.fix.commits?.length ?? 0) + (pilot.fix.files ?? 0) > 0;
    return (
      <Foot>
        <MainAction
          label={code ? replies.length ? fixWords.push : fixWords.pushOnly : fixWords.replyOnly} note={fixWords.summary(pilot.fix.commits?.length ?? 0, replies.length, detail.viewer)} busy={busy === 'push' || pilot.fix.status === 'pushing'} disabled={working || busy !== null}
          end={<SureButton small tone="quiet" icon={null} label={fixWords.undo} disabled={busy !== null || working} ask={{ title: t.common.sure.fix, said: t.common.sure.fixText, yes: t.common.sure.fixYes, act: () => { void run({ kind: 'cancelFix' }); } }} />}
          onClick={() => { void run({ kind: 'push', replies: Object.fromEntries(replies.map(({ thread, text }) => [thread.id, text.trim()])) }).then((done) => { if (done) for (const { thread } of replies) useGit.getState().draft(replyKey(detail.url, thread.id), null); }); }}
        />
      </Foot>
    );
  }
  if (points.length && pilot.mode === 'manual') {
    if (!detail.root) return <Foot><p className="cp-git__note">{words.notHere(detail.head)}</p></Foot>;
    const chosen = points.filter((point) => ticked.includes(point.id));
    return <Foot><MainAction label={chosen.length === 1 && chosen[0]!.kind === 'conflict' ? words.settleConflict : words.fixAll(ticked.length)} note={working ? t.git.commit.busy : words.fixNote} busy={busy === 'fix'} disabled={!ticked.length || busy !== null || working} onClick={() => { void run({ kind: 'fix', items: [...ticked] }); }} /></Foot>;
  }
  if (stage === 'draft') return <Foot><MainAction label={words.markReady} busy={busy === 'ready'} onClick={() => { void run({ kind: 'ready' }); }} /></Foot>;
  return null;
}

function CatchUp({ session, detail, root, working }: { session: SessionInfo; detail: PrDetail; root: string; working: boolean }) {
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<Extract<GitOutcome, { ok: false }> | null>(null);
  const { act, actPr, readPr } = useGit.getState(), words = t.git;
  const update = async () => {
    setBusy(true);
    const outcome = await act(session.id, { kind: 'update', root, own: true });
    if (outcome.ok && useGit.getState().prs[prKey(session.id, detail.url)]?.pilot.mode === 'auto') toastFailure(await actPr(session.id, detail.url, { kind: 'mode', mode: 'auto' }));
    if (outcome.ok) readPr(session.id, detail.url);
    setBusy(false);
    setFailure(outcome.ok ? null : outcome);
  };
  const { conflict } = failure ?? {};
  if (conflict) return <><Notice tone="warn" title={words.pr.conflict(detail.head)}>{failure?.why}</Notice><MainAction label={words.pr.settleConflict} disabled={working} onClick={() => { void act(session.id, { kind: 'settle', root, files: conflict, own: true }).then((outcome) => { if (toastFailure(outcome)) setFailure(null); }); }} /></>;
  return <>{failure && <Notice tone="warn" title={failure.why} />}<MainAction label={words.pr.catchUp} busy={busy} disabled={working} onClick={() => { void update(); }} /></>;
}

export function Merge({ session, detail, pilot, places }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; places: readonly GitPlace[] }) {
  const words = t.git.pr;
  const { busy, run } = useActions(session, detail);
  const prs = useGit((s) => s.prs), drafts = useGit((s) => s.drafts), { draft } = useGit.getState();
  const preferred = useSessions((s) => s.preferences.gitMerge);
  const canAct = useCan('prAct', session);
  if (detail.state === 'merged') return null;
  const method = [pilot.method, preferred].find((each): each is MergeMethod => !!each && detail.methods.includes(each)) ?? detail.methods[0];
  if (!detail.canWrite || !method) return <p className="cp-git__quiet">{words.cannotMerge}</p>;
  const key = `merge ${detail.url} ${method}`, [firstTitle, firstBody] = method === 'merge' ? [`Merge pull request #${detail.number} from ${detail.head}`, detail.title] : [`${detail.title} (#${detail.number})`, detail.body];
  const title = drafts[`${key} title`] ?? firstTitle, body = drafts[`${key} body`] ?? firstBody;
  const others = places.flatMap(({ link }) => { const entry = link && link.url !== detail.url ? prs[prKey(session.id, link.url)] : undefined; return link && link.url !== detail.url && link.state === 'open' && (!entry?.detail || entry.detail.mine) ? [`${link.repo.split('/')[1]} #${link.number}`] : []; });
  const choices = detail.methods.map((each): Choice => ({ key: each, label: words.methods[each], text: words.methodTexts[each], checked: each === method, run: () => { void run({ kind: 'method', method: each }); } }));
  const note = others.length ? words.also(others) : words.mergeNote(words.methods[method], detail.base);
  const merge = () => {
    void run({ kind: 'merge', method, headSha: detail.headSha, ...(method === 'rebase' ? {} : { title: title.trim(), body }) }).then((done) => { if (done) { draft(`${key} title`, null); draft(`${key} body`, null); } });
  };
  return (
    <>
      {method === 'rebase' ? <p className="cp-git__quiet">{words.keepsMessages}</p> : (
        <>
          <input className="cp-git__input" value={title} maxLength={256} aria-label={words.subject} placeholder={words.subject} autoComplete="off" onChange={(event) => draft(`${key} title`, event.target.value)} />
          <textarea className="cp-git__input" rows={3} value={body} aria-label={words.message} placeholder={words.message} onChange={(event) => draft(`${key} body`, event.target.value)} />
        </>
      )}
      {canAct && <Foot><MainAction label={words.merge} note={note} busy={busy === 'merge'} disabled={method !== 'rebase' && !title.trim()} choices={choices.length > 1 ? choices : undefined} onClick={() => askSure({ title: words.mergeQuestion(detail.number), said: note, yes: words.merge, harmless: true, act: merge })} /></Foot>}
    </>
  );
}

function titleOf(point: PrPoint): string {
  if (point.kind === 'conflict') return point.verdict?.title ?? t.git.pr.conflictText;
  if (point.check) return point.check.name;
  return point.verdict?.title ?? (firstWords(point.thread?.comments[0]?.body ?? '') || point.id);
}

const From = ({ thread }: { thread: PrThread }) => {
  const words = t.git.pr, first = thread.comments[0];
  if (!first) return null;
  return <span className="cp-git-item__from">{first.bot ? <AgentIcon /> : <Face login={first.author} />}<span>{first.author}, {thread.path ? words.line(thread.path.split('/').at(-1) ?? '', thread.line) : words.general}{thread.outdated && ` (${words.outdated})`}</span>{!thread.trusted && <em>{words.stranger}</em>}</span>;
};

interface PointProps { point: PrPoint; session: SessionInfo; detail: PrDetail; pilot: PrPilot; run: Run; busy: PrAction['kind'] | null; canAct: boolean; canFix: boolean; asked?: boolean; ticked?: boolean; onTick?: (on: boolean) => void }

function Point({ point, session, detail, pilot, run, canAct, canFix, asked, ticked, onTick }: PointProps) {
  const words = t.git.pr;
  const [open, setOpen] = useState(false);
  const [rerun, setRerun] = useState(false);
  const { thread, check, verdict } = point;
  const title = titleOf(point);
  const openCode = () => {
    if (!thread?.path) return;
    useGit.getState().openFile(session.id, { root: detail.root ?? '', path: thread.path, source: detail.root ? { kind: 'branch' } : { kind: 'pr', url: detail.url }, ...(thread.line && thread.side === 'new' ? { line: thread.line } : {}) });
  };
  const press = () => { if (thread) { setOpen(!open); if (!open) openCode(); } else if (check?.url) window.open(check.url, '_blank', 'noopener'); };
  const asks = verdict?.verdict === 'ask' && !point.choice;
  return (
    <li className="cp-git-item" data-off={onTick && !ticked ? true : undefined}>
      {onTick ? <Tick checked={!!ticked} label={title} onChange={onTick} /> : asks ? <span className="cp-git-item__mark" data-tone="warn"><QuestionIcon /></span> : check ? <span className="cp-git-item__mark" data-tone="bad"><FailedIcon /></span> : null}
      <div className="cp-git-item__text">
        {thread || check?.url ? <button type="button" className="cp-git-item__title" aria-expanded={thread ? open : undefined} onClick={press}>{title}</button> : <span className="cp-git-item__title" data-plain={(!check && !asks) || undefined}>{title}</span>}
        {thread && <From thread={thread} />}
        {thread && open && (thread.comments.length > 1 || thread.comments[0]?.body.trim() !== title) && <div className="cp-git-item__said">{thread.comments.map((comment, index) => <div key={comment.id}>{index > 0 && <b>{comment.author}</b>}<Prose text={comment.body} className="cp-git-thread__text" /></div>)}</div>}
        {verdict?.reason && <p>{verdict.reason}</p>}
        {point.choice && <p><b>{words.chosen(point.choice)}</b></p>}
        {asks && canAct && !asked && <Choose point={point} run={run} canFix={canFix} auto={pilot.mode === 'auto'} />}
        {thread && canAct && (open || verdict?.verdict === 'leave') && !pilot.fix && <Reply detail={detail} thread={thread} ready={verdict?.reply} run={run} />}
      </div>
      {check && canAct && check.run && pilot.mode === 'manual' && <button type="button" className="cp-button" data-variant="quiet" data-size="small" disabled={rerun} onClick={() => { setRerun(true); void run({ kind: 'rerun', check: check.name }).then((done) => { if (!done) setRerun(false); }); }}>{rerun ? words.rerunning : words.rerun}</button>}
      {onTick && !check && <button type="button" className="cp-git-item__only" disabled={!canFix} onClick={() => { void run({ kind: 'fix', items: [point.id] }); }}>{words.only}</button>}
    </li>
  );
}

function Choose({ point, run, canFix, auto, wide = false }: { point: PrPoint; run: Run; canFix: boolean; auto: boolean; wide?: boolean }) {
  const words = t.git.pr;
  const [other, setOther] = useState(wide || !point.verdict?.options);
  const choose = (choice: string) => { if (choice.trim()) void run({ kind: 'choose', item: point.id, choice: choice.trim() }).then((done) => { if (done && !auto && canFix) void run({ kind: 'fix', items: [point.id] }); }); };
  return (
    <div className="cp-git-item__choices" data-wide={wide || undefined}>
      {point.verdict?.options?.map((option) => <button key={option} type="button" className="cp-button" data-size={wide ? undefined : 'small'} onClick={() => choose(option)}>{option}</button>)}
      {other ? (
        <form className="cp-git__inline" onSubmit={(event) => { event.preventDefault(); choose(String(new FormData(event.currentTarget).get('choice') ?? '')); }}>
          <input name="choice" maxLength={1000} placeholder={words.choice} aria-label={words.choice} autoComplete="off" /><button type="submit" className="cp-button" data-size="small">{words.send}</button>
        </form>
      ) : <button type="button" className="cp-button" data-variant="quiet" data-size="small" onClick={() => setOther(true)}>{words.choice}</button>}
    </div>
  );
}

function Reply({ detail, thread, ready, run }: { detail: PrDetail; thread: PrThread; ready?: string; run: Run }) {
  const words = t.git.pr, key = replyKey(detail.url, thread.id);
  const text = useGit((s) => s.drafts[key]) ?? ready ?? '';
  const [busy, setBusy] = useState(false);
  const send = async (resolve: boolean) => {
    setBusy(true);
    if (await run({ kind: 'reply', thread: thread.id, text, resolve })) useGit.getState().draft(key, null);
    setBusy(false);
  };
  return (
    <form className="cp-git__inline" onSubmit={(event) => { event.preventDefault(); void send(false); }}>
      <input value={text} maxLength={5000} placeholder={words.replyPlaceholder} aria-label={words.reply} autoComplete="off" onChange={(event) => useGit.getState().draft(key, event.target.value)} />
      <button type="submit" className="cp-button" data-size="small" disabled={busy || !text.trim()}>{words.send}</button>
      {thread.path && <button type="button" className="cp-icon-button" data-size="small" disabled={busy} aria-label={words.settle} title={words.settle} onClick={() => { void send(true); }}><CheckIcon /></button>}
    </form>
  );
}

function FixCard({ session, detail, pilot, root }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; root: string }) {
  const words = t.git.fix, fix = pilot.fix!;
  const source = { kind: 'since' as const, sha: fix.from };
  const files = useSourceFiles(session.id, root, source);
  const drafts = useGit((s) => s.drafts);
  const pushing = fix.status === 'pushing';
  const replies = repliesOf(detail, pilot, drafts);
  return (
    <section className="cp-git-fix" aria-label={words.title}>
      <h3>{words.title}</h3>
      <p>{words.text}{fix.files ? ` ${words.left(fix.files)}` : ''}</p>
      {files && <FileList session={session} root={root} files={files} source={source} />}
      {!!fix.commits?.length && <ul className="cp-git__list cp-git__commits">{[...new Set(fix.commits)].map((commit) => <li key={commit}><span><CommitIcon /><span>{commit}</span></span></li>)}</ul>}
      {replies.map(({ thread, text }) => (
        <label key={thread.id} className="cp-git-fix__reply">
          <span>{words.to(thread.comments[0]?.author ?? '', pilot.verdicts[thread.id]?.title ?? firstWords(thread.comments[0]?.body ?? '', 70))}</span>
          <input value={text} maxLength={5000} placeholder={words.noReply} disabled={pushing} autoComplete="off" onChange={(event) => useGit.getState().draft(replyKey(detail.url, thread.id), event.target.value)} />
        </label>
      ))}
    </section>
  );
}

const CHECK_ICONS: Record<PrCheck['state'], ReactNode> = { success: <CheckIcon />, failure: <FailedIcon />, pending: <PendingIcon />, skipped: <PendingIcon /> };
const CHECK_TONES = { success: 'good', failure: 'bad', pending: 'work' } as const;

function Checks({ detail, run, canAct, children }: { detail: PrDetail; run: Run; canAct: boolean; children?: ReactNode }) {
  const words = t.git.pr, { state, total, failed, passed } = checksCount(detail);
  const [again, setAgain] = useState<readonly string[]>([]);
  if (!detail.checks.length || state === 'none') return <StateRow icon={<PendingIcon />} title={words.checks} note={words.noChecks} />;
  const elsewhere = state === 'failure' && detail.checks.every((check) => check.state !== 'failure' || check.redOnBase);
  const shown = detail.checks.filter((check) => !children || check.state !== 'failure' || check.redOnBase);
  return (
    <StateRow icon={state === 'pending' ? <span className="cp-git-spin" /> : CHECK_ICONS[state]} tone={elsewhere ? 'warn' : CHECK_TONES[state]} title={words.checks} note={state === 'failure' ? words.redOf(failed, total) : state === 'pending' ? words.greenOf(passed, total) : words.allGreen(total)} open={state !== 'success'}>
      <div className="cp-git-row__more">
        {children}
        <ul className="cp-git__list">
          {shown.map((check) => (
            <li key={check.name} className="cp-git-check" data-state={check.redOnBase ? 'elsewhere' : check.state}>
              {CHECK_ICONS[check.state]}
              {check.url ? <a href={check.url} target="_blank" rel="noreferrer">{check.name}</a> : <span>{check.name}</span>}
              <span className="cp-git__quiet">{check.redOnBase ? words.redOnBase(detail.base) : words.checkStates[check.state]}</span>
              {check.state === 'failure' && check.run && canAct && <button type="button" className="cp-button" data-variant="quiet" data-size="small" disabled={again.includes(check.name)} onClick={() => { setAgain([...again, check.name]); void run({ kind: 'rerun', check: check.name }); }}>{again.includes(check.name) ? words.rerunning : words.rerun}</button>}
            </li>
          ))}
        </ul>
      </div>
    </StateRow>
  );
}

const REVIEW_TONES = { approved: 'good', changes_requested: 'warn', commented: undefined, pending: undefined } as const;

function Reviewers({ detail, run, canAct }: { detail: PrDetail; run: Run; canAct: boolean }) {
  const words = t.git.pr;
  const [adding, setAdding] = useState(false);
  if (!detail.reviewers.length && !canAct) return null;
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const login = String(new FormData(event.currentTarget).get('login') ?? '').trim().replace(/^@/, '');
    if (login) void run({ kind: 'askReview', login }).then((done) => { if (done) setAdding(false); });
  };
  return (
    <>
      {detail.reviewers.map((reviewer) => <StateRow key={reviewer.login} icon={reviewer.state === 'approved' ? <CheckIcon /> : reviewer.state === 'changes_requested' ? <AlertIcon /> : <PendingIcon />} tone={REVIEW_TONES[reviewer.state]} title={words.reviewOf(reviewer.login)} note={words.reviewStates[reviewer.state]} />)}
      {canAct && !adding && <button type="button" className="cp-git__see" onClick={() => setAdding(true)}><PlusIcon />{words.addReviewer}</button>}
      {adding && <form className="cp-git__inline cp-git__inline--spaced" onSubmit={submit}><input name="login" autoFocus maxLength={60} placeholder={words.addReviewerPlaceholder} aria-label={words.addReviewer} autoComplete="off" spellCheck={false} onKeyDown={(event) => { if (event.key === 'Escape') { event.stopPropagation(); setAdding(false); } }} /><button type="submit" className="cp-button" data-size="small">{words.send}</button></form>}
    </>
  );
}

export function OtherPullRequest({ session, detail, pilot }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot }) {
  const words = t.git.theirs;
  const { busy, run } = useActions(session, detail);
  const canAct = useCan('prAct', session);
  const [off, setOff] = useState<readonly string[]>([]);
  const drafts = useGit((s) => s.drafts), { draft } = useGit.getState();
  const bodyKey = `review ${detail.url}`, textKey = (id: string) => `point ${detail.url} ${id}`;
  const source = { kind: 'pr' as const, url: detail.url };
  const files = useSourceFiles(session.id, '', source);
  const ended = detail.state === 'merged' || detail.state === 'closed', body = drafts[bodyKey] ?? '';
  const points = (pilot.points ?? []).map((point) => ({ ...point, text: drafts[textKey(point.id)] ?? point.text })), kept = points.filter((point) => !off.includes(point.id) && point.text.trim());
  const submit = (event: Extract<PrAction, { kind: 'submitReview' }>['event']) => {
    void run({ kind: 'submitReview', event, body, points: kept.map(({ path, line, text }) => ({ path, line, text })), headSha: detail.headSha }).then((done) => { if (done) { draft(bodyKey, null); for (const point of points) draft(textKey(point.id), null); useSessions.getState().toast('success', words.sent); } });
  };
  const empty = !kept.length && !body.trim();
  const choices: Choice[] = [
    { key: 'approve', label: words.approve, text: words.approveText, run: () => submit('APPROVE') },
    ...(!empty ? [{ key: 'comment', label: words.comment, text: words.commentText, run: () => submit('COMMENT') }, { key: 'request', label: words.request, text: words.requestText, run: () => submit('REQUEST_CHANGES') }] : []),
  ];
  const main = kept.length ? choices.find((choice) => choice.key === 'comment')! : choices[0]!;
  return (
    <>
      <div className="cp-git__body">
        <header className="cp-git__lead"><div><h2>{detail.title}</h2><p>{words.by(detail.author)}. {ended ? t.git.status[detail.state as 'merged' | 'closed'][0] : words.lead}</p></div><a className="cp-icon-button" href={detail.url} target="_blank" rel="noreferrer" aria-label={t.git.open} title={t.git.open}><ExternalLinkIcon /></a></header>
        {!ended && canAct && !pilot.points && (pilot.busy === 'review' ? <div className="cp-git__now" role="status"><span className="cp-git-spin" aria-hidden="true" /><span>{words.asking}</span></div>
          : <button type="button" className="cp-button cp-git__ask" title={words.askTitle} disabled={busy !== null || session.state === 'work'} onClick={() => { void run({ kind: 'review' }); }}><SparklesIcon />{words.ask}</button>)}
        {pilot.points && !ended && (
          <Section title={words.points} note={points.length ? String(points.length) : undefined}>
            {!points.length && <p className="cp-git__empty">{words.none}</p>}
            <ul className="cp-git__list">
              {points.map((point) => (
                <li key={point.id} className="cp-git-item" data-off={off.includes(point.id) || undefined}>
                  <Tick checked={!off.includes(point.id)} label={point.text} onChange={(on) => setOff(on ? off.filter((id) => id !== point.id) : [...off, point.id])} />
                  <div className="cp-git-item__text">
                    {point.path && <button type="button" className="cp-git-item__title" onClick={() => useGit.getState().openFile(session.id, { root: '', path: point.path, source, ...(point.line ? { line: point.line } : {}) })}><FilePath path={point.path} />{point.line && <span className="cp-git__quiet">{point.line}</span>}</button>}
                    <textarea className="cp-git__area" rows={2} value={point.text} aria-label={t.git.pr.replyPlaceholder} onChange={(event) => draft(textKey(point.id), event.target.value)} />
                  </div>
                </li>
              ))}
            </ul>
          </Section>
        )}
        <Section title={t.git.work.list} note={t.git.work.count(files?.length ?? detail.files)}>{files ? <FileList session={session} root="" files={files} source={source} /> : <p className="cp-git__empty">{t.git.pr.reading}</p>}</Section>
        <Checks detail={detail} run={run} canAct={canAct && !ended && detail.canWrite} />
        <Reviewers detail={detail} run={run} canAct={false} />
        {detail.body.trim() && <Fold title={t.git.pr.description} open><Prose text={detail.body} className="cp-git__description" /></Fold>}
      </div>
      {canAct && !ended && (
        <footer className="cp-git__send">
          <div className="cp-git__message"><textarea rows={2} value={body} placeholder={words.bodyPlaceholder} aria-label={words.body} onChange={(event) => draft(bodyKey, event.target.value)} /></div>
          <MainAction label={main.label} note={words.count(kept.length, detail.viewer)} busy={busy === 'submitReview'} onClick={main.run} choices={choices.filter((choice) => choice !== main)} />
        </footer>
      )}
    </>
  );
}
