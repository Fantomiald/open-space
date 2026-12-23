import { useEffect, useMemo, useState, type FormEvent, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { capitalized, formatClock, formatDuration } from '../lib/format.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { useNow } from '../lib/useNow.ts';
import { permissionTitle } from '../state/labels.ts';
import { lastDay, recapEmpty, recapOf, runKey, type RecapAsk, type RecapFailure, type RecapFinished } from '../state/recap.ts';
import { useSessions } from '../state/sessions.ts';
import { dayLabel, TriggerIcon } from './AutomataDialog.tsx';
import { AutomatonIcon, CheckIcon, CloseIcon, FailedIcon, HandIcon, PermissionIcon, QuestionIcon, RefreshIcon, SendUpIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { PullRequestMark } from './PullRequestBadge.tsx';
import { useAnswerButtons } from './useAnswerButtons.ts';
import { useCan } from './useCan.ts';

const DISMISSED = 'automata-dismissed';
const RECOMMENDED = /\s*\((?:recommended|recommandé|conseillé)\)\s*$/i;

const openSession = (id: string) => { const state = useSessions.getState(); state.setView('focus'); state.show(id); };
const clockOf = (at: number, now: number) => (new Date(at).toDateString() === new Date(now).toDateString() ? formatClock(at) : dayLabel(at, now));

export function RecapPage() {
  const now = useNow();
  const sessions = useSessions((s) => s.sessions);
  const teamRuns = useSessions((s) => s.teams.runs);
  const seen = useSessions((s) => s.seen);
  const triggers = useSessions((s) => s.triggers);
  const known = useSessions((s) => s.absence);
  const [opened] = useState(() => lastDay(Date.now()));
  const absence = known ?? opened;
  const [dismissed, setDismissed] = useState(() => readPreference<string[]>(DISMISSED, []));
  const recap = useMemo(() => recapOf({ sessions, teamRuns, seen, triggers: triggers.triggers, runs: triggers.runs, dismissed, absence }), [sessions, teamRuns, seen, triggers, dismissed, absence]);
  const words = t.recap;
  const { asks, failures, finished, quietTriggers } = recap;

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || event.isComposing || document.querySelector('dialog[open], .cp-detail__menu:popover-open')) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.target instanceof HTMLInputElement) { event.target.blur(); return; }
      useSessions.getState().openRecap(false);
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, []);

  const dismiss = (failure: RecapFailure) => {
    if (failure.kind === 'session') { useSessions.getState().markSeen(failure.session.id, true); return; }
    const next = [...dismissed, runKey(failure.run)];
    setDismissed(next);
    writePreference(DISMISSED, next);
  };
  const failed = failures.length > 0 && (
    <Card title={words.failed(failures.length)} kind="failed">
      {failures.map((failure) => <Failure key={failure.kind === 'run' ? runKey(failure.run) : failure.session.id} failure={failure} now={now} onDismiss={() => dismiss(failure)} />)}
    </Card>
  );
  const quiet = quietTriggers > 0 ? words.quiet(quietTriggers) : '';

  return (
    <section className="cp-autos cp-recap" aria-label={words.title}>
      <header className="cp-autos__top">
        <h2>{words.title}</h2>
        <span className="cp-recap__span">{known ? words.span(clockOf(known.from, now), clockOf(known.to, now)) : words.lastDay}</span>
        <span className="cp-recap__grow" />
        <button type="button" className="cp-icon-button" aria-label={words.close} title={words.close} onClick={() => useSessions.getState().openRecap(false)}><CloseIcon /></button>
      </header>
      {recapEmpty(recap) ? (
        <div className="cp-recap__card cp-recap__blank"><EmptyState halo="calm" icon={<CheckIcon />} title={words.empty} text={quiet ? `${words.emptyText} ${quiet}.` : words.emptyText} /></div>
      ) : (
        <div className="cp-recap__board" data-layout={asks.length > 0 && finished.length > 0 ? 'columns' : 'stacked'}>
          {(asks.length > 0 || failures.length > 0) && (
            <div className="cp-recap__column">
              {asks.length > 0 && <Card title={words.waiting(asks.length)} kind="asks">{asks.map((ask) => <Ask key={askKey(ask)} ask={ask} now={now} />)}</Card>}
              {failed}
            </div>
          )}
          {finished.length > 0 && (
            <div className="cp-recap__column">
              <Card
                title={words.finished(finished.length)} kind="finished"
                action={<button type="button" className="cp-button" data-variant="quiet" onClick={() => { for (const { session } of finished) useSessions.getState().markSeen(session.id, true); }}><CheckIcon />{words.markAllRead}</button>}
                foot={quiet && <><AutomatonIcon /><span>{quiet}</span></>}
              >
                {finished.map((each) => <Finished key={each.session.id} finished={each} now={now} />)}
              </Card>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

const askKey = (ask: RecapAsk) => `${ask.session.id}:${'prompt' in ask ? ask.prompt.requestId : ask.kind}`;

function Card({ title, kind, action, foot, children }: { title: string; kind: 'asks' | 'failed' | 'finished'; action?: ReactNode; foot?: ReactNode; children: ReactNode }) {
  return (
    <section className="cp-recap__card" data-kind={kind}>
      <div className="cp-recap__head"><h3>{title}</h3><span className="cp-recap__grow" />{action}</div>
      <ul className="cp-recap__list">{children}</ul>
      {foot && <div className="cp-recap__foot">{foot}</div>}
    </section>
  );
}

const Tile = ({ status, children }: { status: 'question' | 'permission' | 'error'; children: ReactNode }) => (
  <span className="cp-pin" data-status={status} data-resting={false} data-tile aria-hidden="true"><span className="cp-pin__icon">{children}</span></span>
);

function Ask({ ask, now }: { ask: RecapAsk; now: number }) {
  const words = t.recap;
  const permission = ask.kind === 'permission' || (ask.kind === 'elsewhere' && ask.reason === 'permission');
  return (
    <li className="cp-recap__ask">
      <Tile status={permission ? 'permission' : 'question'}>{ask.kind === 'pending' ? <HandIcon /> : permission ? <PermissionIcon /> : <QuestionIcon />}</Tile>
      <div className="cp-recap__body">
        <div className="cp-recap__from">
          <button type="button" className="cp-recap__link" onClick={() => openSession(ask.session.id)}>{ask.name}</button>
          <time dateTime={new Date(ask.at).toISOString()}>{ask.kind === 'pending' ? clockOf(ask.at, now) : words.blocked(formatDuration(now - ask.at))}</time>
        </div>
        {ask.kind === 'question' ? <QuestionAsk ask={ask} /> : ask.kind === 'permission' ? <PermissionAsk ask={ask} /> : ask.kind === 'pending' ? <PendingAsk ask={ask} /> : (
          <>
            <p className="cp-recap__question">{ask.text || (permission ? words.waitsPermission : words.waitsAnswer)}</p>
            <div className="cp-recap__actions"><button type="button" className="cp-button" onClick={() => openSession(ask.session.id)}>{words.open}</button></div>
          </>
        )}
      </div>
    </li>
  );
}

function QuestionAsk({ ask }: { ask: Extract<RecapAsk, { kind: 'question' }> }) {
  const buttons = useAnswerButtons();
  const words = t.recap;
  const { question, options, hint } = ask.question;
  const answer = (text: string) => {
    const sent = useSessions.getState().answerQuestions(ask.session.id, ask.prompt.requestId, { [question]: text });
    buttons.sent(sent);
    return sent;
  };
  return (
    <>
      <p className="cp-recap__question">{question}</p>
      {hint && <p className="cp-recap__hint">{hint}</p>}
      <div className="cp-recap__options" data-count={options.length}>
        {options.map(({ label, description }) => (
          <button key={label} type="button" className="cp-recap__option" disabled={buttons.disabled} onClick={() => answer(label)}>
            <b>{label.replace(RECOMMENDED, '')}{RECOMMENDED.test(label) && <small>{words.recommended}</small>}</b>
            {description && <span>{description}</span>}
          </button>
        ))}
      </div>
      <Reply label={words.otherAnswer} disabled={buttons.disabled} onSend={answer} />
    </>
  );
}

function PermissionAsk({ ask: { session, prompt } }: { ask: Extract<RecapAsk, { kind: 'permission' }> }) {
  const buttons = useAnswerButtons();
  const words = t.composer.permission;
  const answer = (decision: 'allow' | 'deny') => buttons.sent(useSessions.getState().answerPermission(session.id, prompt.requestId, decision));
  return (
    <>
      <p className="cp-recap__question">{prompt.reason || permissionTitle(prompt.tool)}</p>
      {prompt.cause && <p className="cp-recap__hint">{prompt.cause}</p>}
      <div className="cp-recap__actions">
        <code className="cp-recap__command">{prompt.reason && <b>{permissionTitle(prompt.tool)}</b>}{prompt.detail}</code>
        <button type="button" className="cp-button" data-variant="primary" disabled={buttons.disabled} onClick={() => answer('allow')}>{words.yes}</button>
        <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => answer('deny')}>{words.no}</button>
      </div>
    </>
  );
}

function PendingAsk({ ask: { session, name, items } }: { ask: Extract<RecapAsk, { kind: 'pending' }> }) {
  const buttons = useAnswerButtons();
  const words = t.recap;
  const reply = (text: string) => {
    const sent = useSessions.getState().sendText(session.id, text);
    buttons.sent(sent);
    return sent;
  };
  return (
    <>
      {items.map((item) => <p key={item} className="cp-recap__question">{item}</p>)}
      <Reply label={words.reply} name={words.replyTo(name)} disabled={buttons.disabled} onSend={reply}>
        <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => reply(words.doneMessage)}>{words.done}</button>
      </Reply>
    </>
  );
}

function Reply({ label, name = label, disabled, onSend, children }: { label: string; name?: string; disabled: boolean; onSend: (text: string) => boolean; children?: ReactNode }) {
  const [text, setText] = useState('');
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!disabled && text.trim() && onSend(text.trim())) setText('');
  };
  return (
    <form className="cp-recap__actions" onSubmit={submit}>
      <input className="cp-recap__reply" value={text} placeholder={label} aria-label={name} onChange={(event) => setText(event.target.value)} />
      {text.trim() ? <button type="submit" className="cp-button" data-variant="primary" disabled={disabled}><SendUpIcon />{t.recap.send}</button> : children}
    </form>
  );
}

function Failure({ failure, now, onDismiss }: { failure: RecapFailure; now: number; onDismiss: () => void }) {
  const words = t.recap;
  const buttons = useAnswerButtons();
  const runs = useCan('runTrigger');
  const { sendText, runTrigger, openAutomata } = useSessions.getState();
  const reason = failure.kind === 'run' ? capitalized(t.automata.triggers.outcome[failure.status]) : failure.session.error || failure.session.lastMessage || words.stopped;
  const session = failure.kind === 'session' ? failure.session.id : failure.sessionId;
  return (
    <li className="cp-recap__failure">
      <Tile status="error">{failure.kind === 'run' ? <TriggerIcon trigger={failure.trigger} /> : <FailedIcon />}</Tile>
      <div className="cp-recap__body">
        <button type="button" className="cp-recap__title" onClick={() => { if (session) openSession(session); else openAutomata(true); }}>{failure.name}</button>
        <span className="cp-recap__reason"><span title={reason}>{reason}</span><time>{clockOf(failure.at, now)}</time></span>
      </div>
      {failure.kind === 'run'
        ? runs && <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => { runTrigger(failure.trigger.id); buttons.sent(true); }}><RefreshIcon />{words.retry}</button>
        : failure.session.team
          ? <button type="button" className="cp-button" onClick={() => openSession(failure.session.id)}>{words.open}</button>
          : <button type="button" className="cp-button" disabled={buttons.disabled} onClick={() => buttons.sent(sendText(failure.session.id, words.resumeMessage))}><RefreshIcon />{words.resume}</button>}
      <button type="button" className="cp-icon-button" data-size="small" aria-label={words.dismiss(failure.name)} title={words.dismiss(failure.name)} onClick={onDismiss}><CloseIcon /></button>
    </li>
  );
}

function Finished({ finished: { session, name, at, result }, now }: { finished: RecapFinished; now: number }) {
  return (
    <li className="cp-recap__finished" onClick={() => openSession(session.id)}>
      <div className="cp-recap__line">
        <button type="button" className="cp-recap__title">{name}</button>
        <PullRequestMark pullRequests={session.pullRequests} />
        <time>{clockOf(at, now)}</time>
      </div>
      {result && <p>{result}</p>}
    </li>
  );
}
