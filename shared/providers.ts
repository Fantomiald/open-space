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

/** What only Claude Code does: the page hides these controls for any other provider and the server refuses them. */
export type ProviderCapability = 'effort' | 'fastMode' | 'ultracode' | 'account' | 'remote' | 'duplicate' | 'aside' | 'views' | 'suggestions' | 'cacheTimer' | 'compact' | 'chrome' | 'testers' | 'resumeList' | 'roles' | 'restrict' | 'slashCommands';

/** For each capability, the providers that have it: none of the agents has any of them today (the bridge speaks ACP, not Claude Code's own protocol). */
const CAPABILITIES: Record<ProviderCapability, readonly string[]> = {
  effort: ['claude'], fastMode: ['claude'], ultracode: ['claude'], account: ['claude'], remote: ['claude'], duplicate: ['claude'], aside: ['claude'], views: ['claude'],
  suggestions: ['claude'], cacheTimer: ['claude'], compact: ['claude'], chrome: ['claude'], testers: ['claude'], resumeList: ['claude'], roles: ['claude'], restrict: ['claude'], slashCommands: ['claude'],
};

/** Whether the session's provider (none: Claude) offers `capability`. */
export const providerCan = (provider: string | undefined, capability: ProviderCapability): boolean => CAPABILITIES[capability].includes(provider ?? 'claude');
