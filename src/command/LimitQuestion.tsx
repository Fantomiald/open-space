import { providerName, type LimitChoice } from '../../shared/protocol.ts';
import { PROVIDERS } from '../../shared/providers.ts';
import { t } from '../i18n/index.ts';
import { clockTime } from '../lib/format.ts';
import { preferredAgent, type LimitQuestionLine } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { PauseIcon } from './Icons.tsx';

/**
 * One question for every session Claude's usage limit stopped: go on with Codex or Gemini, or wait; once the limit
 * resets, go back to Claude or stay. The answer moves all of them (server/limit-question.ts).
 */
export function LimitQuestionCard({ line }: { line: LimitQuestionLine }) {
  const send = useSessions((s) => s.send);
  const workerStatus = useSessions((s) => s.workerStatus);
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const order = preferences.providerFallbackOrder;
  const words = t.session.status;
  const { question, sessions } = line;
  const answer = (choice: LimitChoice) => send({ t: 'limitAnswer', questionId: question.id, choice });
  const others = order.filter((cli) => cli !== question.agent);
  const preferred = preferredAgent(others, workerStatus);
  const found = preferred ? [preferred] : others.filter((cli) => workerStatus[cli]).slice(0, 1);
  const onKey = question.agent ? [] : accounts.filter((account) => account.api && account.loggedIn);
  return (
    <li className="cp-status__limit" data-kind="waiting">
      <p className="cp-status__label">
        <PauseIcon />
        <span>{question.direction === 'back' ? words.limitBack(sessions.length) : question.agent ? words.limitAgent(providerName(question.agent, preferences), sessions.length) : words.limitAway(sessions.length)}</span>
      </p>
      <div className="cp-status__actions">
        {question.direction === 'away' ? (
          <>
            {found.map((cli) => (
              <button
                key={cli} type="button" className="cp-button" data-size="small" data-variant={workerStatus[cli] === 'ready' ? 'primary' : undefined}
                disabled={workerStatus[cli] !== 'ready'} title={workerStatus[cli] === 'ready' || !PROVIDERS[cli].signIn ? undefined : words.limitSignIn(PROVIDERS[cli].signIn)}
                onClick={() => answer(cli)}
              >
                {providerName(cli, preferences)}
              </button>
            ))}
            {question.agent && (
              <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => answer('claude')}>{providerName('claude')}</button>
            )}
            {onKey.map((account) => (
              <button key={account.id} type="button" className="cp-button" data-size="small" title={words.limitKeyTitle} onClick={() => answer(`account:${account.id}`)}>
                {words.limitKey(account.name)}
              </button>
            ))}
            <button type="button" className="cp-button" data-size="small" onClick={() => answer('wait')}>
              {question.resetsAt ? words.limitWait(clockTime(new Date(question.resetsAt))) : words.limitWaitPlain}
            </button>
          </>
        ) : (
          <>
            <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => answer('claude')}>{words.limitBackYes}</button>
            <button type="button" className="cp-button" data-size="small" onClick={() => answer('stay')}>{words.limitStay}</button>
          </>
        )}
      </div>
    </li>
  );
}
