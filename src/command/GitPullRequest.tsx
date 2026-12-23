import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import {
  boardOf, fixable, PILOT_OPTIONS, stageOf, tickedFirst, type MergeMethod, type PrAction, type PrBoard, type PrCheck, type PrDetail, type PrPilot, type PrPoint, type PrStage, type PrThread,
} from '../../shared/git.ts';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { language, t } from '../i18n/index.ts';
import { IS_WINDOWS } from '../lib/platform.ts';
import { checksCount, firstWords, prKey, repliesOf, replyKey, useGit, type GitPlace } from '../state/git.ts';
import { useSessions } from '../state/sessions.ts';
import { Copyable } from './Copyable.tsx';
import { useSourceFiles } from './GitCode.tsx';
import { FileList, toastFailure } from './GitPanel.tsx';
import { ConfirmButton, Face, FilePath, Fold, MainAction, Notice, Section, Tick, type Choice } from './GitParts.tsx';
import { AgentIcon, CheckIcon, CommitIcon, ExternalLinkIcon, FailedIcon, PendingIcon, PlusIcon, PullRequestIcon, QuestionIcon, RefreshIcon, StartingIcon, SparklesIcon, TuneIcon } from './Icons.tsx';
import { useReach } from './MachineBadge.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Prose } from './Prose.tsx';
import { Segmented } from './Segmented.tsx';
import { Switch } from './Switch.tsx';
import { useCan } from './useCan.ts';

const READ_EVERY_MS = 30_000;
const dollars = (amount: number) => new Intl.NumberFormat(language, { style: 'currency', currency: 'USD', currencyDisplay: 'narrowSymbol', maximumFractionDigits: 2 }).format(amount);

export function GitPullRequest({ session, place, places }: { session: SessionInfo; place: GitPlace | undefined; places: readonly GitPlace[] }) {
  const on = useSessions((s) => s.preferences.forges?.github === true);
  const status = useSessions((s) => s.forges?.find((forge) => forge.forge === 'github'));
  // a machine keeps its own GitHub: turned on there, never from here
  const limited = !useCan('forges', session);
  if (!limited && (!on || !status?.version || !status.accounts.length)) return <ConnectGithub on={on} found={!!status?.version} checked={!!status} />;
  const { link, repo } = place ?? {};
  if (link) return <PullRequest key={link.url} session={session} link={link} places={places} />;
  return <CreatePullRequest session={session} place={place} canCreate={!limited || !!repo} />;
}

function ConnectGithub({ on, found, checked }: { on: boolean; found: boolean; checked: boolean }) {
  const words = t.git.connect;
  const { send, setPreferences } = useSessions.getState();
  const forges = useSessions((s) => s.preferences.forges);
  return (
    <div className="cp-git__body">
      <EmptyState halo="calm" icon={<PullRequestIcon />} title={words.title} text={words.text}>
        {checked && !found ? <div className="cp-agent-step"><span>{words.missing}</span><Copyable text={IS_WINDOWS ? 'winget install --id GitHub.cli' : 'brew install gh'} /></div>
          : on && checked && <div className="cp-agent-step"><span>{words.signIn}</span><Copyable text="gh auth login" /></div>}
        {!on && (found || !checked) ? <button type="button" className="cp-button" data-variant="primary" data-git-main onClick={() => setPreferences({ forges: { ...forges, github: true } })}>{words.on}</button>
          : <button type="button" className="cp-button" data-git-main disabled={!checked} onClick={() => send({ t: 'forges' })}>{checked ? <RefreshIcon /> : <StartingIcon />}{checked ? words.recheck : words.checking}</button>}
      </EmptyState>
    </div>
  );
}

function CreatePullRequest({ session, place, canCreate }: { session: SessionInfo; place: GitPlace | undefined; canCreate: boolean }) {
  const words = t.git.create, repo = place?.repo;
  const key = `create ${repo?.root}`;
  const drafts = useGit((s) => s.drafts);
  const { draft, act, show } = useGit.getState();
  const [asDraft, setAsDraft] = useState(false);
  const [busy, setBusy] = useState<'open' | 'write' | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const allowed = useCan('gitAct', session) && canCreate;
  const toChanges = <button type="button" className="cp-button" onClick={() => show(session.id, { tab: 'changes' })}>{words.toChanges}</button>;
  const empty = (title: string, text: string, end: ReactNode = toChanges) => <div className="cp-git__body"><EmptyState halo="calm" icon={<PullRequestIcon />} title={title} text={text}>{end}</EmptyState></div>;
  if (!repo) return empty(t.git.work.noRepository, t.git.work.noRepositoryText, null);
  if (!repo.remote) return empty(words.noRemote, words.noRemoteText, null);
  if (repo.onBase || !repo.branch) return empty(words.onBase(repo.base ?? ''), words.onBaseText);
  if (!repo.commits.length) return empty(words.nothing, words.nothingText);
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
      <div className="cp-git__body">
        <header className="cp-git__lead"><div><h2>{words.title(1)}</h2><p>{words.lead(repo.branch, repo.base ?? '')}</p></div><button type="button" className="cp-button" data-size="small" disabled={busy !== null} onClick={() => { void write(); }}>{busy === 'write' ? <span className="cp-git-spin" aria-hidden="true" /> : <SparklesIcon />}{words.write}</button></header>
        <label className="cp-git__field"><span>{words.name}</span><input value={title} maxLength={256} onChange={(event) => draft(`${key} title`, event.target.value)} autoComplete="off" /></label>
        <label className="cp-git__field"><span>{words.body}</span><textarea rows={8} value={body} placeholder={words.bodyPlaceholder} onChange={(event) => draft(`${key} body`, event.target.value)} /></label>
        <div className="cp-git__option"><span>{words.draft}</span><Switch label={words.draft} checked={asDraft} onChange={setAsDraft} /></div>
        {mine > 0 && <p className="cp-git__quiet">{words.left(mine)}</p>}
      </div>
      {allowed && (
        <footer className="cp-git__send">
          {failure && <Notice tone="bad" title={t.git.commit.refusedPush} log={failure} />}
          <MainAction label={words.go} note={words.pushes(repo.unpushed)} busy={busy === 'open'} disabled={!title.trim() || busy !== null} onClick={() => { void open(); }} />
        </footer>
      )}
    </>
  );
}

function PullRequest({ session, link, places }: { session: SessionInfo; link: PullRequestLink; places: readonly GitPlace[] }) {
  const entry = useGit((s) => s.prs[prKey(session.id, link.url)]);
  const live = useSessions((s) => s.connection === 'live'), reach = useReach(session.machine);
  const words = t.git.pr;
  useEffect(() => {
    if (!live || reach === null || link.forge !== 'github') return;
    const read = () => { if (document.visibilityState === 'visible') useGit.getState().readPr(session.id, link.url, true); };
    read();
    const again = setInterval(read, READ_EVERY_MS);
    return () => clearInterval(again);
  }, [live, reach, link.forge, link.url, session.id]);
  if (link.forge !== 'github') return <div className="cp-git__body"><EmptyState icon={<PullRequestIcon />} title={`#${link.number} ${link.title}`} text={words.noGitea}><a className="cp-button" href={link.url} target="_blank" rel="noreferrer"><ExternalLinkIcon />{t.git.pullRequest}</a></EmptyState></div>;
  if (!entry?.detail) {
    return (
      <div className="cp-git__body">
        {entry?.error ? <Notice tone="bad" title={words.failed} end={<button type="button" className="cp-button" data-size="small" onClick={() => useGit.getState().readPr(session.id, link.url)}>{t.git.refresh}</button>}>{entry.error}</Notice>
          : <header className="cp-git__lead"><div><h2>{link.title}</h2><p>{words.reading}</p></div></header>}
      </div>
    );
  }
  const { detail, pilot } = entry;
  return detail.mine ? <OwnPullRequest session={session} detail={detail} pilot={pilot} link={link} places={places} /> : <OtherPullRequest session={session} detail={detail} pilot={pilot} />;
}

function stageText(stage: PrStage, detail: PrDetail, board: PrBoard): string {
  const words = t.git.pr;
  const parts = [board.ask.length ? words.decide(board.ask.length) : '', board.blocks.length ? words.blocks(board.blocks.length) : '', board.fix.length + board.unsorted.length ? words.comments(board.fix.length + board.unsorted.length) : ''].filter(Boolean);
  switch (stage) {
    case 'decide': case 'broken': case 'comments': return parts.join(', ').replace(/^./, (letter) => letter.toUpperCase());
    case 'waiting': {
      const asking = detail.reviewers.filter((reviewer) => reviewer.state === 'changes_requested').map((reviewer) => reviewer.login);
      return asking.length ? words.asked(asking) : detail.needsReview ? words.waitingFor(detail.reviewers.filter((reviewer) => reviewer.state === 'pending').map((reviewer) => reviewer.login)) : words.held;
    }
    default: return words.stages[stage];
  }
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

function OwnPullRequest({ session, detail, pilot, link, places }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; link: PullRequestLink; places: readonly GitPlace[] }) {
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
  const row = { session, detail, pilot, run, busy, canAct: canAct && !ended, canFix: canAct && !locked && !!detail.root && !working };
  const ticks = row.canFix && pilot.mode === 'manual';
  const list = (group: readonly PrPoint[], tick: boolean) => (
    <ul className="cp-git__list">
      {group.map((point) => <Point key={point.id} point={point} {...row} {...(tick && ticks ? { ticked: ticked.includes(point.id), onTick: (on: boolean) => setChanged((before) => ({ ...before, [point.id]: on })) } : {})} />)}
    </ul>
  );
  const answers = board.leave.filter((point) => point.verdict?.reply).length;
  return (
    <>
      <div className="cp-git__body">
        <header className="cp-git__lead"><div><h2>{detail.title}</h2><p aria-live="polite">{stageText(stage, detail, board)}</p></div></header>
        {!ended && canAct && <PilotRow session={session} detail={detail} pilot={pilot} run={run} watched={link.watched} />}
        {pilot.problem && !pilot.stopped && <Notice tone="warn" title={pilot.problem} />}
        {pilot.fix && pilot.fix.status !== 'working' && detail.root && <FixCard session={session} detail={detail} pilot={pilot} root={detail.root} />}
        {pilot.fix?.status === 'working' && <div className="cp-git__now" role="status"><span className="cp-git-spin" aria-hidden="true" /><span>{words.working(pilot.fix.items.length)}</span><button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().send({ t: 'interrupt', sessionId: session.id })}>{words.stop}</button></div>}
        {board.ask.length > 0 && <Section title={words.ask}>{list(board.ask, false)}</Section>}
        {board.blocks.length + board.elsewhere.length > 0 && !ended && <Section title={words.blocking}>{list(board.blocks, true)}{board.elsewhere.length > 0 && list(board.elsewhere, false)}</Section>}
        {board.fix.length > 0 && <Section title={words.fix}>{list(board.fix, true)}</Section>}
        {board.unsorted.length > 0 && (
          <Section
            title={words.unsorted} note={String(board.unsorted.length)}
            end={pilot.busy === 'triage' ? <span className="cp-git__quiet cp-git__busy"><span className="cp-git-spin" aria-hidden="true" />{words.triaging}</span>
              : row.canFix && pilot.mode === 'manual' && <button type="button" className="cp-button" data-size="small" title={words.triageTitle} disabled={busy !== null} onClick={() => { void run({ kind: 'triage' }); }}>{words.triage(board.unsorted.length)}</button>}
          >{list(board.unsorted, true)}</Section>
        )}
        {board.leave.length > 0 && <Fold title={words.leave} note={[String(board.leave.length), answers ? words.ready(answers) : ''].filter(Boolean).join(', ')}>{list(board.leave, false)}</Fold>}
        {board.done.length > 0 && <Fold title={words.done} note={words.points(board.done.length)}><ul className="cp-git__list">{board.done.map((point) => <li key={point.id} className="cp-git-done"><CheckIcon /><span>{titleOf(point, detail)}</span></li>)}</ul></Fold>}
        <Checks detail={detail} run={run} canAct={row.canAct} />
        <Reviewers detail={detail} run={run} canAct={row.canAct && detail.canWrite} />
        {detail.body.trim() && <Fold title={words.description}><Prose text={detail.body} className="cp-git__description" /></Fold>}
      </div>
      {canAct && <Footer session={session} detail={detail} pilot={pilot} stage={stage} ticked={ticks ? ticked : []} run={run} busy={busy} places={places} drafts={drafts} hasWork={points.length > 0} working={working} />}
    </>
  );
}

function Footer({ session, detail, pilot, stage, ticked, run, busy, places, drafts, hasWork, working }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; stage: PrStage; ticked: readonly string[]; run: Run; busy: PrAction['kind'] | null; places: readonly GitPlace[]; drafts: Readonly<Record<string, string>>; hasWork: boolean; working: boolean }) {
  const words = t.git.pr, fixWords = t.git.fix;
  const prs = useGit((s) => s.prs);
  if (detail.state === 'closed') return null;
  if (detail.state === 'merged') return session.state === 'wait' ? <footer className="cp-git__send"><MainAction label={words.rest} note={words.merged} onClick={() => useSessions.getState().send({ t: 'rest', sessionId: session.id })} /></footer> : null;
  if (pilot.fix?.status === 'working') return null;
  if (pilot.fix) {
    const replies = repliesOf(detail, pilot, drafts).filter((reply) => reply.text.trim()), code = (pilot.fix.commits?.length ?? 0) + (pilot.fix.files ?? 0) > 0;
    return (
      <footer className="cp-git__send">
        <MainAction
          label={code ? replies.length ? fixWords.push : fixWords.pushOnly : fixWords.replyOnly} note={fixWords.summary(pilot.fix.commits?.length ?? 0, replies.length, detail.viewer)} busy={busy === 'push' || pilot.fix.status === 'pushing'} disabled={working || busy !== null}
          end={<ConfirmButton label={fixWords.undo} confirm={fixWords.undoAgain} disabled={busy !== null || working} onConfirm={() => { void run({ kind: 'cancelFix' }); }} />}
          onClick={() => { void run({ kind: 'push', replies: Object.fromEntries(replies.map(({ thread, text }) => [thread.id, text.trim()])) }).then((done) => { if (done) for (const { thread } of replies) useGit.getState().draft(replyKey(detail.url, thread.id), null); }); }}
        />
      </footer>
    );
  }
  if (hasWork && pilot.mode === 'manual' && (stage !== 'decide' || ticked.length)) {
    if (!detail.root) return <footer className="cp-git__send"><p className="cp-git__note">{words.notHere(detail.head)}</p></footer>;
    return <footer className="cp-git__send"><MainAction label={words.fixAll(ticked.length)} note={working ? t.git.commit.busy : words.fixNote} busy={busy === 'fix'} disabled={!ticked.length || busy !== null || working} onClick={() => { void run({ kind: 'fix', items: [...ticked] }); }} /></footer>;
  }
  if (stage === 'draft') return <footer className="cp-git__send"><MainAction label={words.markReady} busy={busy === 'ready'} onClick={() => { void run({ kind: 'ready' }); }} /></footer>;
  if (stage !== 'mergeable') return null;
  if (!detail.canWrite || !detail.methods.length) return <footer className="cp-git__send"><p className="cp-git__note">{words.cannotMerge}</p></footer>;
  const method = pilot.method && detail.methods.includes(pilot.method) ? pilot.method : detail.methods[0]!;
  const others = places.flatMap(({ link }) => { const entry = link && link.url !== detail.url ? prs[prKey(session.id, link.url)] : undefined; return link && link.url !== detail.url && link.state === 'open' && (!entry?.detail || entry.detail.mine) ? [`${link.repo.split('/')[1]} #${link.number}`] : []; });
  return <footer className="cp-git__send"><MergeAction key={detail.headSha} detail={detail} method={method} others={others} busy={busy === 'merge'} run={run} /></footer>;
}

function MergeAction({ detail, method, others, busy, run }: { detail: PrDetail; method: MergeMethod; others: readonly string[]; busy: boolean; run: Run }) {
  const words = t.git.pr;
  const [sure, setSure] = useState(false);
  useEffect(() => {
    if (!sure) return;
    const later = setTimeout(() => setSure(false), 5000);
    return () => clearTimeout(later);
  }, [sure]);
  const choices = detail.methods.map((each): Choice => ({ key: each, label: words.methods[each], text: words.methodTexts[each], checked: each === method, run: () => { void run({ kind: 'method', method: each }); } }));
  return (
    <MainAction
      label={sure ? words.mergeAgain : words.merge} note={others.length ? words.also(others) : words.mergeNote(words.methods[method], detail.base)} busy={busy} choices={choices.length > 1 ? choices : undefined}
      onClick={() => { if (sure) { setSure(false); void run({ kind: 'merge', method, headSha: detail.headSha }); } else setSure(true); }}
    />
  );
}

function PilotRow({ session, detail, pilot, run, watched }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot; run: Run; watched: boolean }) {
  const words = t.git.pilot;
  const [settings, setSettings] = useState(false);
  const auto = pilot.mode === 'auto';
  const stopped = pilot.stopped ? words.stopped[pilot.stopped] : null;
  return (
    <section className="cp-git-pilot" aria-label={words.name} data-session={session.id}>
      <header>
        <AgentIcon /><b>{words.name}</b>
        <span className="cp-git__end">
          <button type="button" className="cp-icon-button" aria-expanded={settings} aria-label={words.settings} title={words.settings} onClick={() => setSettings(!settings)}><TuneIcon /></button>
          <Segmented label={words.label} value={pilot.mode} onChange={(mode) => { if (mode !== pilot.mode) void run({ kind: 'mode', mode }); }} items={[{ key: 'manual', label: words.manual }, { key: 'auto', label: words.auto, ...(detail.root ? {} : { title: t.git.pr.notHere(detail.head) }) }]} />
        </span>
      </header>
      <p>{auto ? words.autoText : watched ? words.watched : words.manualText}{auto && pilot.attempts > 0 && ` ${words.spent(pilot.attempts, dollars(pilot.costUsd))}`}</p>
      {settings && (
        <div className="cp-git-pilot__options">
          {PILOT_OPTIONS.map((option) => <div key={option} className="cp-git__option"><span>{words.options[option]}</span><Switch label={words.options[option]} checked={pilot.options[option]} onChange={(on) => { void run({ kind: 'option', option, on }); }} /></div>)}
          <p>{words.limits}</p>
        </div>
      )}
      {stopped && !pilot.fix && (
        <Notice tone="warn" title={stopped[0]} end={auto && <button type="button" className="cp-button" data-size="small" onClick={() => { void run({ kind: 'mode', mode: 'auto' }); }}>{words.again}</button>}>{pilot.problem ?? stopped[1]}</Notice>
      )}
    </section>
  );
}

function titleOf(point: PrPoint, detail: PrDetail): string {
  if (point.kind === 'conflict') return t.git.pr.conflict(detail.base);
  if (point.check) return point.check.name;
  return point.verdict?.title ?? (firstWords(point.thread?.comments[0]?.body ?? '') || point.id);
}

const From = ({ thread }: { thread: PrThread }) => {
  const words = t.git.pr, first = thread.comments[0];
  if (!first) return null;
  return <span className="cp-git-item__from">{first.bot ? <AgentIcon /> : <Face login={first.author} />}<span>{first.author}, {thread.path ? words.line(thread.path.split('/').at(-1) ?? '', thread.line) : words.general}{thread.outdated && ` (${words.outdated})`}</span>{!thread.trusted && <em>{words.stranger}</em>}</span>;
};

interface PointProps { point: PrPoint; session: SessionInfo; detail: PrDetail; pilot: PrPilot; run: Run; busy: PrAction['kind'] | null; canAct: boolean; canFix: boolean; ticked?: boolean; onTick?: (on: boolean) => void }

function Point({ point, session, detail, pilot, run, canAct, canFix, ticked, onTick }: PointProps) {
  const words = t.git.pr;
  const [open, setOpen] = useState(false);
  const [rerun, setRerun] = useState(false);
  const { thread, check, verdict } = point;
  const title = titleOf(point, detail);
  const openCode = () => {
    if (!thread?.path) return;
    useGit.getState().openFile(session.id, { root: detail.root ?? '', path: thread.path, source: detail.root ? { kind: 'branch' } : { kind: 'pr', url: detail.url }, ...(thread.line && thread.side === 'new' ? { line: thread.line } : {}) });
  };
  const press = () => { if (thread) { setOpen(!open); if (!open) openCode(); } else if (check?.url) window.open(check.url, '_blank', 'noopener'); };
  const asks = verdict?.verdict === 'ask' && !point.choice;
  return (
    <li className="cp-git-item" data-off={onTick && !ticked ? true : undefined}>
      {onTick ? <Tick checked={!!ticked} label={title} onChange={onTick} /> : <span className="cp-git-item__mark" data-tone={asks ? 'warn' : point.check?.redOnBase ? 'idle' : undefined}>{asks ? <QuestionIcon /> : point.check?.redOnBase ? <PendingIcon /> : null}</span>}
      <div className="cp-git-item__text">
        <button type="button" className="cp-git-item__title" aria-expanded={thread ? open : undefined} onClick={press}>{title}</button>
        {thread ? <From thread={thread} /> : check && <span className="cp-git-item__from"><FailedIcon /><span>{check.redOnBase ? words.redOnBase(detail.base) : words.checkStates[check.state]}</span></span>}
        {point.kind === 'conflict' && <p>{words.conflictText}</p>}
        {check?.redOnBase && <p>{words.redOnBaseText}</p>}
        {thread && open && <div className="cp-git-item__said">{thread.comments.map((comment, index) => <div key={comment.id}>{index > 0 && <b>{comment.author}</b>}<Prose text={comment.body} className="cp-git-thread__text" /></div>)}</div>}
        {verdict?.reason && <p>{verdict.reason}</p>}
        {point.choice && <p><b>{words.chosen(point.choice)}</b></p>}
        {asks && canAct && <Choose point={point} run={run} />}
        {thread && canAct && (open || verdict?.verdict === 'leave') && !pilot.fix && <Reply detail={detail} thread={thread} ready={verdict?.reply} run={run} />}
      </div>
      {check && canAct && (check.redOnBase || !canFix) && check.run && <button type="button" className="cp-button" data-size="small" disabled={rerun} onClick={() => { setRerun(true); void run({ kind: 'rerun', check: check.name }).then((done) => { if (!done) setRerun(false); }); }}>{rerun ? words.rerunning : words.rerun}</button>}
      {onTick && <button type="button" className="cp-git-item__only" disabled={!canFix} onClick={() => { void run({ kind: 'fix', items: [point.id] }); }}>{words.only}</button>}
    </li>
  );
}

function Choose({ point, run }: { point: PrPoint; run: Run }) {
  const words = t.git.pr;
  const [other, setOther] = useState(!point.verdict?.options);
  const choose = (choice: string) => { if (choice.trim()) void run({ kind: 'choose', item: point.id, choice: choice.trim() }); };
  return (
    <div className="cp-git-item__choices">
      {point.verdict?.options?.map((option) => <button key={option} type="button" className="cp-button" data-size="small" onClick={() => choose(option)}>{option}</button>)}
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

function Checks({ detail, run, canAct }: { detail: PrDetail; run: Run; canAct: boolean }) {
  const words = t.git.pr, { state, total, failed, passed } = checksCount(detail);
  const [again, setAgain] = useState<readonly string[]>([]);
  if (!detail.checks.length) return null;
  return (
    <Fold title={words.checks} note={state === 'failure' ? words.redOf(failed, total) : words.greenOf(passed, total)}>
      <ul className="cp-git__list">
        {detail.checks.map((check) => (
          <li key={check.name} className="cp-git-check" data-state={check.state}>
            {CHECK_ICONS[check.state]}
            {check.url ? <a href={check.url} target="_blank" rel="noreferrer">{check.name}</a> : <span>{check.name}</span>}
            {check.state === 'failure' && check.run && canAct
              ? <button type="button" className="cp-button" data-variant="quiet" data-size="small" disabled={again.includes(check.name)} onClick={() => { setAgain([...again, check.name]); void run({ kind: 'rerun', check: check.name }); }}>{again.includes(check.name) ? words.rerunning : words.rerun}</button>
              : <span className="cp-git__quiet">{words.checkStates[check.state]}</span>}
          </li>
        ))}
      </ul>
    </Fold>
  );
}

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
    <Section title={words.reviewers} end={canAct && <button type="button" className="cp-icon-button" aria-expanded={adding} aria-label={words.addReviewer} title={words.addReviewer} onClick={() => setAdding(!adding)}><PlusIcon /></button>}>
      {adding && <form className="cp-git__inline cp-git__inline--spaced" onSubmit={submit}><input name="login" autoFocus maxLength={60} placeholder={words.addReviewerPlaceholder} aria-label={words.addReviewer} autoComplete="off" spellCheck={false} /><button type="submit" className="cp-button" data-size="small">{words.send}</button></form>}
      <ul className="cp-git__list">
        {detail.reviewers.map((reviewer) => <li key={reviewer.login} className="cp-git-reviewer"><Face login={reviewer.login} /><span>{reviewer.login}</span><small data-state={reviewer.state}>{words.reviewStates[reviewer.state]}</small></li>)}
      </ul>
    </Section>
  );
}

function OtherPullRequest({ session, detail, pilot }: { session: SessionInfo; detail: PrDetail; pilot: PrPilot }) {
  const words = t.git.review;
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
        <header className="cp-git__lead"><div><h2>{detail.title}</h2><p>{words.by(detail.author)}. {ended ? t.git.pr.stages[detail.state as 'merged' | 'closed'] : words.lead}</p></div></header>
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
