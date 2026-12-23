import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { agentName } from '../state/agent-name.ts';
import { useSessions } from '../state/sessions.ts';
import { homeOf } from '../state/machines.ts';

/** The agent a session runs on instead of Claude, as a tag whose dot is the agent's colour: nothing while it is on Claude. */
export function ProviderChip({ session }: { session: SessionInfo }) {
  const agents = useSessions((s) => homeOf(s, session).preferences?.agents);
  if (!session.provider) return null;
  const name = agentName(session.provider, { agents });
  return <span className="cp-tag cp-provider" data-provider={session.provider} title={t.composer.composer.onProvider(name)}><span className="cp-provider__name">{name}</span></span>;
}
