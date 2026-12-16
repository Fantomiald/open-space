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
} as const satisfies Record<string, ProviderInfo>;

export type WorkerCli = keyof typeof PROVIDERS;
export const WORKER_CLIS = Object.keys(PROVIDERS) as WorkerCli[];
export const isWorkerCli = (value: unknown): value is WorkerCli => WORKER_CLIS.some((cli) => cli === value);
/** The name of each provider a session may run on, Claude included. */
export const PROVIDER_NAMES: Record<WorkerCli | 'claude', string> = { claude: 'Claude', ...Object.fromEntries(WORKER_CLIS.map((cli) => [cli, PROVIDERS[cli].name])) } as Record<WorkerCli | 'claude', string>;
