import type { CSSProperties } from 'react';
import type { WorkerCli } from '../../shared/protocol.ts';
import { baseOf, type Provider } from '../../shared/providers.ts';
import { catalogAgent } from '../state/agent-catalog.ts';
import { AgentLogoIcon, ClaudeIcon, GeminiIcon, KimiIcon, OpenAIIcon, OpenCodeIcon } from './Icons.tsx';

const BUILT_IN_LOGOS: Partial<Record<WorkerCli, () => React.JSX.Element>> = { codex: OpenAIIcon, gemini: GeminiIcon, kimi: KimiIcon, opencode: OpenCodeIcon };

/** An agent's logo: its maker's mark, the robot for one that has none. */
export function AgentLogo({ cli: account }: { cli: WorkerCli }) {
  const cli = baseOf(account);
  const BuiltIn = BUILT_IN_LOGOS[cli];
  if (BuiltIn) return <BuiltIn />;
  const entry = catalogAgent(cli);
  return entry?.logo ? <span className="cp-icon cp-agent-logo" style={{ '--mark': `url("/agents/${entry.id}.svg")` } as CSSProperties} aria-hidden="true" /> : <AgentLogoIcon />;
}

export const ProviderLogo = ({ provider }: { provider: Provider }) => (provider === 'claude' ? <ClaudeIcon /> : <AgentLogo cli={provider} />);

export function AgentBadge({ cli, missing }: { cli: WorkerCli; missing: boolean }) {
  return <span className="cp-account__badge" data-agent={cli} data-provider={baseOf(cli)} data-missing={missing || undefined} aria-hidden="true"><AgentLogo cli={cli} /></span>;
}
