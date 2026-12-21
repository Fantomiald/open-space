import { useMemo, useState, type ReactNode } from 'react';
import type { PermissionDecision, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatClock, liveQuota, quotaWindowName } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { permissionTitle } from '../state/labels.ts';
import { displayName } from '../state/queue.ts';
import { RECAP_PERIODS, recapMarkdown, recapOf, type Recap, type RecapEntry, type RecapPeriod, type RecapWait } from '../state/recap.ts';
import { useSessions } from '../state/sessions.ts';
import { notHidden } from '../state/teams.ts';
import { AlertIcon, CopyIcon, PendingIcon, PermissionIcon, QuestionIcon, ReadyIcon } from './Icons.tsx';
import { Ring } from './QuotaMeter.tsx';
import { Segmented } from './Segmented.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';

/**
 * The recap, opened by the Atrium logo: what waits for the user across every session, what each one did in the period
 * (today, yesterday, the last seven days), the open pull requests, the automatons' runs and the usage. A session's name
 * opens it; a permission is answered here.
 */
export function RecapView() {
  const sessions = useSessions((s) => s.sessions);
  const triggers = useSessions((s) => s.triggers);
  const quota = useSessions((s) => s.quota);
  const teams = useSessions((s) => s.teams);
  const seen = useSessions((s) => s.seen);
  const now = useNow(60_000);
  const [period, setPeriod] = useState<RecapPeriod>('today');
  const [copied, setCopied] = useState(false);
  const words = t.recap;
  const recap = useMemo(() => recapOf({
    sessions: Object.values(sessions).filter(notHidden),
    triggers: triggers.triggers, runs: triggers.runs, period, now, teams, seen,
  }), [sessions, triggers, period, now, teams, seen]);
  const copy = () => {
    void navigator.clipboard.writeText(recapMarkdown(recap, { ...words, title: `${words.title} · ${words.periods[period]}`, status: (status) => t.automata.triggers.outcome[status] }));
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };
  return (
    <section className="cp-recap" aria-labelledby="recap-title">
      <header className="cp-recap__head">
        <div>
          <h1 id="recap-title">{words.title}</h1>
          <p>{words.subtitle(recap.counts.sessions, recap.runs.length)}</p>
        </div>
        <div className="cp-recap__actions">
          <Segmented label={words.periodLabel} value={period} items={RECAP_PERIODS.map((key) => ({ key, label: words.periods[key] }))} onChange={setPeriod} />
          <button type="button" className="cp-button" onClick={copy}><CopyIcon />{copied ? words.copied : words.copy}</button>
        </div>
      </header>
      <Tiles recap={recap} quota={quota && liveQuota(quota, now)} />
      <div className="cp-recap__grid">
        <div className="cp-recap__column" data-wide>
          <Part title={words.waiting}>
            {recap.waiting.length ? <ul className="cp-recap__card">{recap.waiting.map((wait) => <WaitRow key={wait.id} wait={wait} />)}</ul> : <p className="cp-recap__empty">{words.waitingNone}</p>}
          </Part>
          <Part title={words.done} hint={words.doneHint}>
            {recap.groups.length ? (
              <div className="cp-recap__card">
                {recap.groups.map((group) => (
                  <section key={group.name} className="cp-recap__group" aria-label={group.name}>
                    <h3>{group.name}</h3>
                    <ul>{group.entries.map((entry) => <EntryRow key={entry.session.id} entry={entry} />)}</ul>
                  </section>
                ))}
              </div>
            ) : <p className="cp-recap__empty">{words.doneNone}</p>}
          </Part>
        </div>
        <div className="cp-recap__column">
          <Part title={words.pullRequests}>
            {recap.pullRequests.length ? (
              <ul className="cp-recap__card">
                {recap.pullRequests.map(({ pullRequest }) => (
                  <li key={pullRequest.url} className="cp-recap__row">
                    <a className="cp-recap__pr" href={pullRequest.url} target="_blank" rel="noopener noreferrer">
                      <span className="cp-recap__number">#{pullRequest.number}</span>
                      <span className="cp-recap__text">{pullRequest.title}{pullRequest.state === 'draft' ? ` · ${words.draft}` : ''}</span>
                      <span className="cp-recap__status" data-tone={pullRequest.checks}>{words.checks[pullRequest.checks]}</span>
                    </a>
                  </li>
                ))}
              </ul>
            ) : <p className="cp-recap__empty">{words.pullRequestsNone}</p>}
          </Part>
          <Part title={words.runs}>
            {recap.runs.length ? (
              <ul className="cp-recap__card">
                {recap.runs.map(({ run, name, status, bad }) => (
                  <li key={run.id} className="cp-recap__row">
                    <span className="cp-recap__dot" data-tone={bad ? 'failure' : 'success'} aria-hidden="true" />
                    <span className="cp-recap__lines">
                      <span className="cp-recap__name">{name || run.triggerId}</span>
                      <span className="cp-recap__text" data-tone={bad ? 'failure' : undefined}>{t.automata.triggers.outcome[status]}{run.error ? ` · ${run.error}` : ''}</span>
                    </span>
                    <time className="cp-recap__time">{formatClock(run.at)}</time>
                  </li>
                ))}
              </ul>
            ) : <p className="cp-recap__empty">{words.runsNone}</p>}
          </Part>
        </div>
      </div>
    </section>
  );
}

function Part({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <section className="cp-recap__part" aria-label={title}>
      <h2>{title}{hint && <small>{hint}</small>}</h2>
      {children}
    </section>
  );
}

function Tiles({ recap, quota }: { recap: Recap; quota: ReturnType<typeof liveQuota> | null }) {
  const words = t.recap.tiles;
  const count = (kind: RecapWait['kind']) => recap.waiting.filter((wait) => wait.kind === kind).length;
  const checks = (state: string) => recap.pullRequests.filter(({ pullRequest }) => pullRequest.checks === state).length;
  return (
    <div className="cp-recap__tiles">
      <div className="cp-recap__tile">
        <span>{words.waiting}</span>
        <strong data-tone={recap.waiting.length ? 'waiting' : undefined}>{recap.waiting.length}</strong>
        <small>{words.waitingText(count('permission') + count('question'), count('error'), count('pending'), count('finished'))}</small>
      </div>
      <div className="cp-recap__tile">
        <span>{words.done}</span>
        <strong>{recap.counts.done} <em>{words.doneOf(recap.counts.sessions)}</em></strong>
        <small>{words.doneText(recap.counts.working)}</small>
      </div>
      <div className="cp-recap__tile">
        <span>{words.pullRequests}</span>
        <strong>{recap.pullRequests.length} <em>{words.pullRequestsOpen}</em></strong>
        <small>{words.pullRequestsText(checks('success'), checks('pending'), checks('failure'))}</small>
      </div>
      <div className="cp-recap__tile">
        <span>{words.usage}</span>
        {quota?.windows.length ? (
          <div className="cp-recap__rings">
            {quota.windows.map((window) => (
              <span key={window.name} className="cp-recap__ring"><Ring name={window.name} utilization={window.utilization} /><small>{quotaWindowName(window.name)}</small></span>
            ))}
          </div>
        ) : <small>{words.usageNone}</small>}
      </div>
    </div>
  );
}

const WAIT_ICONS = { permission: <PermissionIcon />, question: <QuestionIcon />, error: <AlertIcon />, pending: <PendingIcon />, finished: <ReadyIcon /> };
const WAIT_TONES: Partial<Record<RecapWait['kind'], string>> = { error: 'failure', finished: 'success' };

/** One thing that waits for the user. Mount with `key={wait.id}`: its answer buttons belong to one request. */
function WaitRow({ wait }: { wait: RecapWait }) {
  const words = t.recap;
  const answerPermission = useSessions((s) => s.answerPermission);
  const buttons = useAnswerButtons();
  const answer = (decision: PermissionDecision) => { if (wait.prompt) buttons.sent(answerPermission(wait.session.id, wait.prompt.requestId, decision)); };
  return (
    <li className="cp-recap__row" data-kind={wait.kind}>
      <span className="cp-recap__icon" data-tone={WAIT_TONES[wait.kind] ?? 'waiting'} role="img" aria-label={words.kinds[wait.kind]}>{WAIT_ICONS[wait.kind]}</span>
      <span className="cp-recap__lines">
        <SessionLink session={wait.session} />
        {wait.kind === 'permission' && wait.prompt ? <code className="cp-recap__text" data-whole>{permissionTitle(wait.prompt.tool)} · {wait.text}</code> : <span className="cp-recap__text">{wait.text}</span>}
        {wait.kind === 'permission' && wait.prompt?.reason && <span className="cp-recap__text" data-whole>{wait.prompt.reason}</span>}
        {wait.kind === 'permission' && wait.prompt?.cause && <span className="cp-recap__text" data-whole>{wait.prompt.cause}</span>}
      </span>
      <time className="cp-recap__time">{formatClock(wait.at)}</time>
      {wait.quick && wait.prompt ? (
        <span className="cp-recap__buttons">
          <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => answer('deny')}>{words.deny}</button>
          <button type="button" className="cp-button" data-variant="primary" disabled={buttons.disabled} onClick={() => answer('allow')}>{words.allow}</button>
        </span>
      ) : (
        <button type="button" className="cp-button" onClick={() => openSession(wait.session.id)}>{wait.kind === 'question' ? words.answer : words.openSession}</button>
      )}
    </li>
  );
}

function EntryRow({ entry }: { entry: RecapEntry }) {
  const tone = entry.working ? 'working' : entry.waiting ? 'waiting' : entry.failed ? 'failure' : entry.session.resting ? 'idle' : 'success';
  return (
    <li className="cp-recap__row">
      <span className="cp-recap__dot" data-tone={tone} aria-hidden="true" />
      <span className="cp-recap__lines">
        <SessionLink session={entry.session} />
        {entry.text && <span className="cp-recap__text">{entry.text}</span>}
      </span>
      {(entry.session.pullRequests ?? []).filter((pullRequest) => pullRequest.state === 'open' || pullRequest.state === 'draft').slice(0, 2).map((pullRequest) => (
        <a key={pullRequest.url} className="cp-recap__chip" href={pullRequest.url} target="_blank" rel="noopener noreferrer">#{pullRequest.number}</a>
      ))}
      <time className="cp-recap__time" data-tone={entry.working ? 'working' : undefined}>{entry.working ? t.recap.working : formatClock(entry.at)}</time>
    </li>
  );
}

function SessionLink({ session }: { session: SessionInfo }) {
  return <button type="button" className="cp-recap__name" onClick={() => openSession(session.id)}>{displayName(session)}</button>;
}

/** Goes to the Sessions view with this session open. */
function openSession(sessionId: string) {
  const state = useSessions.getState();
  state.setView('focus');
  state.show(sessionId);
}
