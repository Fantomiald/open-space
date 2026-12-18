/**
 * The command-line agents a session can hand work to, or run on instead of Claude, over ACP. Adding one: its entry here,
 * its launch and modes in server/workers/agents.ts, its ring in src/design/room-palette.ts, its settings rows in the i18n.
 */
export interface ProviderInfo {
  /** its name, shown as is in every language */
  name: string;
  /** what the user runs in a terminal to sign in */
  signIn: string;
}

export const PROVIDERS = {
  codex: { name: 'Codex', signIn: 'codex login' },
  gemini: { name: 'Gemini', signIn: 'agy acp --login' },
  kimi: { name: 'Kimi', signIn: 'kimi, /login' },
  opencode: { name: 'OpenCode', signIn: 'opencode auth login' },
  // the one slot for any other ACP agent: its name is the user's (Preferences.customName), its sign-in the command's own
  custom: { name: 'Custom', signIn: '' },
} as const satisfies Record<string, ProviderInfo>;

export type WorkerCli = keyof typeof PROVIDERS;
export const WORKER_CLIS = Object.keys(PROVIDERS) as WorkerCli[];
export const isWorkerCli = (value: unknown): value is WorkerCli => WORKER_CLIS.some((cli) => cli === value);
/** The name of each provider a session may run on, Claude included. */
export const PROVIDER_NAMES: Record<WorkerCli | 'claude', string> = { claude: 'Claude', ...Object.fromEntries(WORKER_CLIS.map((cli) => [cli, PROVIDERS[cli].name])) } as Record<WorkerCli | 'claude', string>;

/** What a provider is called in a person's words: the custom agent by the name its owner gave it. */
export const providerName = (cli: WorkerCli | 'claude', preferences?: { customName?: string }): string => (cli === 'custom' ? preferences?.customName?.trim() || PROVIDERS.custom.name : PROVIDER_NAMES[cli]);

/**
 * What a session the page starts without naming an agent runs on: the default agent when it is ready; without Claude Code,
 * the first ready agent of the fallback order (nothing else could start); else Claude.
 */
export function newSessionProvider(preferences: { defaultProvider?: WorkerCli | 'claude'; providerFallbackOrder?: readonly WorkerCli[] }, ready: readonly WorkerCli[], claudeFound: boolean): WorkerCli | 'claude' {
  const wanted = preferences.defaultProvider ?? 'claude';
  if (wanted !== 'claude' && ready.includes(wanted)) return wanted;
  return claudeFound ? 'claude' : [...(preferences.providerFallbackOrder ?? []), ...WORKER_CLIS].find((cli) => ready.includes(cli)) ?? 'claude';
}
