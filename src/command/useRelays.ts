import { accountRelay, agentsAtLimit, type Provider } from '../../shared/providers.ts';
import { MAIN_ACCOUNT, type SessionInfo } from '../../shared/protocol.ts';
import { homeOf, onComputer } from '../state/machines.ts';
import { claudeCanResume, relaysAtLimit } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { useNow } from '../lib/useNow.ts';

/** Who can take over sessions a usage limit stopped on the same agent, first one first (server/src/sessions/ relaysFor). */
export function useRelays(stopped: readonly SessionInfo[]): Provider[] {
  // the agents, the limits and Claude Code of the computer the sessions are on
  const machine = stopped[0]?.machine;
  const sessions = useSessions((s) => s.sessions);
  const status = useSessions((s) => homeOf(s, { machine }).workerStatus);
  const preferences = useSessions((s) => homeOf(s, { machine }).preferences ?? s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const mainQuota = useSessions((s) => homeOf(s, { machine }).quota);
  const found = useSessions((s) => homeOf(s, { machine }).claude?.found !== false);
  const now = useNow(60_000);
  const quotaOf = (session: SessionInfo) => (machine ? undefined : accounts.find((account) => account.id === (session.account ?? MAIN_ACCOUNT))?.quota) ?? mainQuota;
  const claude = stopped.some((session) => !preferences.relaysOff?.includes(accountRelay(session.account ?? MAIN_ACCOUNT)) && claudeCanResume(found, quotaOf(session), session.limitOrigin?.agent === 'claude' ? session.limitOrigin.backAt : undefined, now));
  const relays = relaysAtLimit({ preferences, status, limited: agentsAtLimit(onComputer(Object.values(sessions), machine), now), claude, from: stopped[0]?.provider ?? 'claude' });
  return stopped.every((session) => session.untrusted) ? relays.filter((each) => each === 'claude') : relays;
}
