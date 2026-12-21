/**
 * The command-line agents a session can hand work to, or run on instead of Claude, over ACP. Adding one: its entry here,
 * its launch and modes in server/workers/agents.ts, its colour (--provider-<cli>) in src/design/tokens.css, its settings rows in the i18n.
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

/**
 * What a provider is called in a person's words: the custom agent by the name its owner gave it, else `unnamed`, the
 * words of the reader's language for it (the page passes its own; "Custom" is only a last resort).
 */
export const providerName = (cli: WorkerCli | 'claude', preferences?: { customName?: string }, unnamed: string = PROVIDERS.custom.name): string => (cli === 'custom' ? preferences?.customName?.trim() || unnamed : PROVIDER_NAMES[cli]);

/**
 * What a session the page starts without naming an agent runs on: the default agent when it is ready; without Claude Code,
 * the first ready agent of the fallback order (nothing else could start); else Claude.
 */
export function newSessionProvider(preferences: { defaultProvider?: WorkerCli | 'claude'; providerFallbackOrder?: readonly WorkerCli[] }, ready: readonly WorkerCli[], claudeFound: boolean): WorkerCli | 'claude' {
  const wanted = preferences.defaultProvider ?? 'claude';
  if (wanted !== 'claude' && ready.includes(wanted)) return wanted;
  return claudeFound ? 'claude' : [...(preferences.providerFallbackOrder ?? []), ...WORKER_CLIS].find((cli) => ready.includes(cli)) ?? 'claude';
}

/** The agents that draw pictures (server/workers/agents.ts AgentSpec.images says how): the generate_image tool hands them its work. */
export const IMAGE_AGENTS: readonly WorkerCli[] = ['codex', 'gemini', 'opencode'];

/** Preferences.imageAgent: one agent that draws first, or 'auto' for the order of the accounts. */
export type ImageAgentChoice = WorkerCli | 'auto';

/**
 * The agents an image run tries, first one first, of those `available`: the chosen one, then, when it may hand over
 * (`imageRelay`, always so in automatic), the others that draw in the accounts' order, then the rest. A chosen agent
 * that is not available counts as automatic.
 */
export function imageOrder(preferences: { imageAgent?: ImageAgentChoice; imageRelay?: boolean; providerFallbackOrder?: readonly WorkerCli[] }, available: readonly WorkerCli[]): WorkerCli[] {
  const order = [...(preferences.providerFallbackOrder ?? []), ...IMAGE_AGENTS].filter((cli, index, all) => all.indexOf(cli) === index && IMAGE_AGENTS.includes(cli) && available.includes(cli));
  const chosen = preferences.imageAgent;
  if (!chosen || chosen === 'auto' || !order.includes(chosen)) return order;
  return preferences.imageRelay === false ? [chosen] : [chosen, ...order.filter((cli) => cli !== chosen)];
}

/** What only Claude Code does: the page hides these controls for any other provider and the server refuses them. */
export type ProviderCapability = 'effort' | 'fastMode' | 'ultracode' | 'account' | 'remote' | 'duplicate' | 'aside' | 'views' | 'suggestions' | 'cacheTimer' | 'compact' | 'chrome' | 'testers' | 'resumeList' | 'roles' | 'restrict' | 'slashCommands';

/** `roles` is the role file applied natively (tools, model, skills); an agent still gets the role's text (server/agent-roles.ts), so the role field is shown for every agent. */
/** For each capability, the providers that have it: none of the agents has any of them today (the bridge speaks ACP, not Claude Code's own protocol). */
const CAPABILITIES: Record<ProviderCapability, readonly string[]> = {
  effort: ['claude'], fastMode: ['claude'], ultracode: ['claude'], account: ['claude'], remote: ['claude'], duplicate: ['claude'], aside: ['claude'], views: ['claude'],
  suggestions: ['claude'], cacheTimer: ['claude'], compact: ['claude'], chrome: ['claude'], testers: ['claude'], resumeList: ['claude'], roles: ['claude'], restrict: ['claude'], slashCommands: ['claude'],
};

/** Whether the session's provider (none: Claude) offers `capability`. */
export const providerCan = (provider: string | undefined, capability: ProviderCapability): boolean => CAPABILITIES[capability].includes(provider ?? 'claude');
