import { CLAUDE_INSTALL, PROVIDERS, type AskMode, newSessionProvider, type WorkerCli, WORKER_CLIS } from '../../shared/providers.ts';
import type { ClaudeAccount, ClaudeInfo, Preferences, WorkerSignIn } from '../../shared/protocol.ts';
import { agentOn } from './queue.ts';

export type SetupCli = WorkerCli | 'claude';
export type SetupState = 'ready' | 'signedOut' | 'missing';
export interface SetupAgent { cli: SetupCli; state: SetupState }

interface Found {
  claude: ClaudeInfo | null;
  account: ClaudeAccount | null;
  status: Partial<Record<WorkerCli, WorkerSignIn>>;
  preferences: Partial<Preferences>;
}

export function setupAgents({ claude, account, status, preferences }: Found): SetupAgent[] {
  const others = WORKER_CLIS.filter((cli) => agentOn(cli, preferences) && (cli !== 'custom' || status.custom));
  return [
    { cli: 'claude', state: !claude?.found ? 'missing' : account?.loggedIn ? 'ready' : 'signedOut' },
    ...others.map((cli) => ({ cli, state: status[cli] ?? ('missing' as const) })),
  ];
}

export function setupDefault(agents: readonly SetupAgent[], picked: SetupCli | null, saved: Partial<Preferences>): SetupCli | null {
  const ready = agents.filter((agent) => agent.state === 'ready').map((agent) => agent.cli);
  if (!ready.length) return null;
  if (picked && ready.includes(picked)) return picked;
  return newSessionProvider(saved, ready.filter((cli) => cli !== 'claude'), ready.includes('claude'));
}

export const installCommand = (cli: SetupCli, windows: boolean): string => {
  if (cli === 'claude') return CLAUDE_INSTALL;
  const { install } = PROVIDERS[cli] as { install?: { unix: string; windows: string } };
  return install?.[windows ? 'windows' : 'unix'] ?? '';
};

export function askModeFor(modes: readonly AskMode[], wanted: AskMode): AskMode {
  const order: AskMode[] = ['manual', 'acceptEdits', 'auto'];
  return modes.find((mode) => order.indexOf(mode) >= order.indexOf(wanted)) ?? modes[modes.length - 1]!;
}
