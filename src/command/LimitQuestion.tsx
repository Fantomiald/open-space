import { useState } from 'react';
import { needsSignIn, type LimitChoice } from '../../shared/protocol.ts';
import { accountRelay } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { agentName } from '../state/agent-name.ts';
import { pauseTime } from '../state/labels.ts';
import { claudeCanResume, displayName, type LimitQuestionLine } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { homeOf } from '../state/machines.ts';
import { CostIcon, PauseIcon, RefreshIcon } from './Icons.tsx';
import { useNow } from '../lib/useNow.ts';
import { accountName } from './Accounts.tsx';
import { NoticeCard } from './NoticeCard.tsx';
import { ProviderLogo } from './AgentBadge.tsx';
import { useRelays } from './useRelays.ts';

const MANY = 5;

/**
 * One question for every session a usage limit stopped, in a notice card (server/coding/src/agents/specs/limit_question.rs): which ones go on,
 * and with whom, a button per agent that can take over. Once the limit resets: back to the agent they left, or stay.
 */
export function LimitQuestionCard({ line }: { line: LimitQuestionLine }) {
  return line.question.direction === 'back' ? <BackCard line={line} /> : <AwayCard line={line} />;
}

function AwayCard({ line: { question, sessions } }: { line: LimitQuestionLine }) {
  const send = useSessions((s) => s.send);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => homeOf(s, sessions[0]).preferences ?? s.preferences);
  const relays = useRelays(sessions);
  const now = useNow(60_000);
  const [waiting, setWaiting] = useState<readonly string[]>([]);
  const words = t.session.status;
  const name = (agent: (typeof relays)[number]) => agentName(agent, preferences);
  const keys = question.agent ? [] : accounts.filter((account) => !needsSignIn(account) && !preferences.relaysOff?.includes(accountRelay(account.id)) && (account.api || (account.id !== question.account && claudeCanResume(true, account.quota, undefined, now))));
  if (!relays.length && !keys.length) return null;
  const alone = sessions.length === 1;
  const going = sessions.filter((session) => alone || !waiting.includes(session.id));
  const held = sessions.length - going.length;
  const until = question.resetsAt === null ? null : pauseTime(question.resetsAt, new Date());
  const answer = (choice: LimitChoice) => send({ t: 'limitAnswer', questionId: question.id, choice, ...(held && choice !== 'wait' ? { sessions: going.map((session) => session.id) } : {}) });
  const toggle = (id: string) => setWaiting((ids) => (ids.includes(id) ? ids.filter((each) => each !== id) : [...ids, id]));
  const text = alone ? words.limitStoppedOne(displayName(sessions[0]!)) : held ? words.limitHeld(held, until) : words.limitStopped(sessions.length);
  return (
    <NoticeCard icon={<PauseIcon />} title={words.limitTitle(name(question.agent ?? 'claude'))} text={text}>
      {!alone && (
        <div className="cp-notice-card__sessions" data-many={sessions.length > MANY || undefined}>
          {sessions.map((session) => (
            <button key={session.id} type="button" role="checkbox" aria-checked={!waiting.includes(session.id)} className="cp-notice-card__session" onClick={() => toggle(session.id)}>
              <span className="cp-tag-picker__check" aria-hidden="true" />
              <span>{displayName(session)}</span>
            </button>
          ))}
        </div>
      )}
      {relays.map((agent, index) => (
        <button key={agent} type="button" className="cp-button" data-variant={index === 0 ? 'primary' : undefined} disabled={!going.length} onClick={() => answer(agent)}>
          <ProviderLogo provider={agent} />{relays.length === 1 ? words.limitGoOn(name(agent)) : name(agent)}
        </button>
      ))}
      {keys.map((account) => (
        <button key={account.id} type="button" className="cp-button" title={account.api ? words.limitKeyTitle : undefined} disabled={!going.length} onClick={() => answer(`account:${account.id}`)}>
          {account.api ? <CostIcon /> : <ProviderLogo provider="claude" />}{accountName(account)}
        </button>
      ))}
      <button type="button" className="cp-button" onClick={() => answer('wait')}>{until ? words.limitWait(until) : words.limitWaitPlain}</button>
    </NoticeCard>
  );
}

function BackCard({ line: { question, sessions } }: { line: LimitQuestionLine }) {
  const send = useSessions((s) => s.send);
  const preferences = useSessions((s) => homeOf(s, sessions[0]).preferences ?? s.preferences);
  const words = t.session.status;
  const home = question.agent ?? 'claude';
  const running = [...new Set(sessions.map((session) => agentName(session.provider ?? 'claude', preferences)))];
  const answer = (choice: LimitChoice) => send({ t: 'limitAnswer', questionId: question.id, choice });
  return (
    <NoticeCard icon={<RefreshIcon />} title={words.limitBackTitle(agentName(home, preferences))} text={words.limitBackText(running, sessions.length, sessions.length === 1 ? displayName(sessions[0]!) : undefined)}>
      <button type="button" className="cp-button" data-variant="primary" onClick={() => answer(home)}><ProviderLogo provider={home} />{words.limitBackYes(agentName(home, preferences))}</button>
      <button type="button" className="cp-button" onClick={() => answer('stay')}>{running.length === 1 ? words.limitStayOn(running[0]!) : words.limitStay}</button>
    </NoticeCard>
  );
}
