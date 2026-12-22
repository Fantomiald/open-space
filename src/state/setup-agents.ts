import { agentClis, CLAUDE_INSTALL, isBuiltIn, PROVIDERS, signInCommand, type AskMode, newSessionProvider, type WorkerCli } from '../../shared/providers.ts';
import { agentOn, type ClaudeAccount, type ClaudeInfo, type Preferences, type WorkerSignIn } from '../../shared/protocol.ts';
import { catalogAgent } from './agent-catalog.ts';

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
  const others = agentClis(preferences).filter((cli) => agentOn(cli, preferences) && (isBuiltIn(cli) || status[cli]));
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
  const install: { unix: string; windows?: string } | undefined = isBuiltIn(cli) ? PROVIDERS[cli].install : catalogAgent(cli)?.install;
  return install?.[windows ? 'windows' : 'unix'] ?? '';
};

/** What to run in a terminal to sign in; Kimi's own is a command typed in it. */
export const signInLine = (cli: WorkerCli): string => (cli === 'kimi' ? 'kimi' : signInCommand(cli));

export function askModeFor(modes: readonly AskMode[], wanted: AskMode): AskMode {
  const order: AskMode[] = ['manual', 'acceptEdits', 'auto'];
  return modes.find((mode) => order.indexOf(mode) >= order.indexOf(wanted)) ?? modes[modes.length - 1]!;
}
