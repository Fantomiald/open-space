import type { SessionInfo, WorkerCli } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { agentName } from '../state/agent-name.ts';
import { useSessions } from '../state/sessions.ts';
import { AgentLogoIcon, GeminiIcon, KimiIcon, OpenAIIcon, OpenCodeIcon } from './Icons.tsx';

/** An agent's logo: its maker's mark, the robot for the custom agent, which has none. */
export function AgentLogo({ cli }: { cli: WorkerCli }) {
  return cli === 'gemini' ? <GeminiIcon /> : cli === 'codex' ? <OpenAIIcon /> : cli === 'kimi' ? <KimiIcon /> : cli === 'opencode' ? <OpenCodeIcon /> : <AgentLogoIcon />;
}

/** The agent a session runs on instead of Claude, as a tag whose dot is the agent's colour: nothing while it is on Claude. */
export function ProviderChip({ session }: { session: SessionInfo }) {
  const customName = useSessions((s) => s.preferences.customName);
  if (!session.provider) return null;
  const name = agentName(session.provider, { customName });
  return <span className="cp-tag cp-provider" data-provider={session.provider} title={t.composer.composer.onProvider(name)}><span className="cp-provider__name">{name}</span></span>;
}
