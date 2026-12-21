import { agentsAtLimit, type Provider } from '../../shared/providers.ts';
import { MAIN_ACCOUNT, type SessionInfo } from '../../shared/protocol.ts';
import { claudeCanResume, relaysAtLimit } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { useNow } from '../lib/useNow.ts';

/** Who can take over sessions a usage limit stopped on the same agent, first one first (server/sessions.ts relaysFor). */
export function useRelays(stopped: readonly SessionInfo[]): Provider[] {
  const sessions = useSessions((s) => s.sessions);
  const status = useSessions((s) => s.workerStatus);
  const preferences = useSessions((s) => s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const mainQuota = useSessions((s) => s.quota);
  const found = useSessions((s) => s.claude?.found !== false);
  const now = useNow(60_000);
  const quotaOf = (session: SessionInfo) => accounts.find((account) => account.id === (session.account ?? MAIN_ACCOUNT))?.quota ?? mainQuota;
  const claude = stopped.some((session) => claudeCanResume(found, quotaOf(session), session.limitOrigin?.agent === 'claude' ? session.limitOrigin.backAt : undefined, now));
  const relays = relaysAtLimit({ preferences, status, limited: agentsAtLimit(Object.values(sessions), now), claude, from: stopped[0]?.provider ?? 'claude' });
  return stopped.every((session) => session.untrusted) ? relays.filter((each) => each === 'claude') : relays;
}
