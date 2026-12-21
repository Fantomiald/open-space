import { useId } from 'react';
import { MAIN_ACCOUNT, type LimitChoice, type WorkerCli } from '../../shared/protocol.ts';
import { PROVIDERS } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { clockTime } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { agentName } from '../state/agent-name.ts';
import { agentOn, claudeCanResume, preferredAgent, type LimitQuestionLine } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { PauseIcon, RefreshIcon } from './Icons.tsx';
import { NoticeCard } from './NoticeCard.tsx';

/**
 * One question for every session a usage limit stopped, in a notice card: go on with another agent or a key, or wait;
 * once Claude's limit resets, go back to Claude or stay. The answer moves all of them (server/limit-question.ts).
 * An agent that is off is never offered, nor the one that hit the limit, nor Claude while it cannot take them.
 */
export function LimitQuestionCard({ line }: { line: LimitQuestionLine }) {
  const send = useSessions((s) => s.send);
  const workerStatus = useSessions((s) => s.workerStatus);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const claudeFound = useSessions((s) => s.claude?.found !== false);
  const now = useNow(60_000);
  const noteId = useId();
  const words = t.session.status;
  const { question, sessions } = line;
  const answer = (choice: LimitChoice) => send({ t: 'limitAnswer', questionId: question.id, choice });
  const quota = accounts.find((account) => account.id === (question.account || MAIN_ACCOUNT))?.quota ?? null;
  const claudeHere = claudeFound && claudeCanResume(true, quota, undefined, now);
  const others = preferences.providerFallbackOrder.filter((cli) => cli !== question.agent && agentOn(cli, preferences));
  const preferred = preferredAgent(others, workerStatus, preferences);
  const offered: WorkerCli[] = preferred ? [preferred] : others.filter((cli) => workerStatus[cli]).slice(0, 1);
  const signedOut = offered.find((cli) => workerStatus[cli] !== 'ready' && PROVIDERS[cli].signIn);
  const onKey = question.agent ? [] : accounts.filter((account) => account.api && account.loggedIn);
  const away = question.direction === 'away';
  const title = !away ? words.limitBackTitle : question.agent ? words.limitAgentTitle(agentName(question.agent, preferences)) : words.limitAwayTitle;
  const note = signedOut ? <p className="cp-notice-card__note" id={noteId}>{words.limitSignIn(PROVIDERS[signedOut].signIn)}</p> : undefined;
  return (
    <NoticeCard icon={away ? <PauseIcon /> : <RefreshIcon />} title={title} text={away ? words.limitStopped(sessions.length) : words.limitBackText(sessions.length)} note={note}>
      {away ? (
        <>
          {offered.map((cli) => {
            const ready = workerStatus[cli] === 'ready';
            return (
              <button
                key={cli} type="button" className="cp-button" data-variant={ready ? 'primary' : undefined}
                aria-disabled={!ready || undefined} aria-describedby={!ready && note ? noteId : undefined}
                onClick={() => { if (ready) answer(cli); }}
              >
                {agentName(cli, preferences)}
              </button>
            );
          })}
          {question.agent && claudeHere && (
            <button type="button" className="cp-button" data-variant={offered.some((cli) => workerStatus[cli] === 'ready') ? undefined : 'primary'} onClick={() => answer('claude')}>{agentName('claude')}</button>
          )}
          {onKey.map((account) => (
            <button key={account.id} type="button" className="cp-button" title={words.limitKeyTitle} onClick={() => answer(`account:${account.id}`)}>
              {words.limitKey(account.name)}
            </button>
          ))}
          <button type="button" className="cp-button" onClick={() => answer('wait')}>
            {question.resetsAt ? words.limitWait(clockTime(new Date(question.resetsAt))) : words.limitWaitPlain}
          </button>
        </>
      ) : (
        <>
          <button type="button" className="cp-button" data-variant="primary" onClick={() => answer('claude')}>{words.limitBackYes}</button>
          <button type="button" className="cp-button" onClick={() => answer('stay')}>{words.limitStay}</button>
        </>
      )}
    </NoticeCard>
  );
}
