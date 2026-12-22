/**
 * The command-line agents a session can hand work to, or run on instead of Claude, over ACP. Adding one: its entry here,
 * its launch and modes in server/workers/agents.ts, its colour (--provider-<cli>) in src/design/tokens.css, its settings rows in the i18n.
 */
export interface ProviderInfo {
  /** its name, shown as is in every language */
  name: string;
  /** what the user runs in a terminal to sign in */
  signIn: string;
  install?: { unix: string; windows: string };
}

export const PROVIDERS = {
  codex: { name: 'Codex', signIn: 'codex login', install: { unix: 'npm install -g @openai/codex', windows: 'npm install -g @openai/codex' } },
  gemini: { name: 'Gemini', signIn: 'agy acp --login', install: { unix: 'curl -fsSL https://antigravity.google/cli/install.sh | bash', windows: 'irm https://antigravity.google/cli/install.ps1 | iex' } },
  kimi: { name: 'Kimi', signIn: 'kimi, /login', install: { unix: 'curl -fsSL https://code.kimi.com/kimi-code/install.sh | bash', windows: 'irm https://code.kimi.com/kimi-code/install.ps1 | iex' } },
  opencode: { name: 'OpenCode', signIn: 'opencode auth login', install: { unix: 'curl -fsSL https://opencode.ai/install | bash', windows: 'npm install -g opencode-ai' } },
  // the one slot for any other ACP agent: its name is the user's (Preferences.customName), its sign-in the command's own
  custom: { name: 'Custom', signIn: '' },
} as const satisfies Record<string, ProviderInfo>;

export type WorkerCli = keyof typeof PROVIDERS;
export const WORKER_CLIS = Object.keys(PROVIDERS) as WorkerCli[];
export type Provider = WorkerCli | 'claude';
/** Everything a session may run on: the order they take over in at a usage limit, before the user changes it. */
export const ALL_PROVIDERS: Provider[] = ['claude', ...WORKER_CLIS];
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
export function newSessionProvider(preferences: { defaultProvider?: WorkerCli | 'claude'; providerFallbackOrder?: readonly Provider[] }, ready: readonly WorkerCli[], claudeFound: boolean): WorkerCli | 'claude' {
  const wanted = preferences.defaultProvider ?? 'claude';
  if (wanted !== 'claude' && ready.includes(wanted)) return wanted;
  return claudeFound ? 'claude' : [...(preferences.providerFallbackOrder ?? []).filter(isWorkerCli), ...WORKER_CLIS].find((cli) => ready.includes(cli)) ?? 'claude';
}

/** The agents that draw pictures (server/workers/agents.ts AgentSpec.images says how): the generate_image tool hands them its work. */
export const IMAGE_AGENTS: readonly WorkerCli[] = ['codex', 'gemini', 'opencode'];

/** Preferences.imageAgent: one agent that draws first, or 'auto' for the order of who takes over (providerFallbackOrder). */
export type ImageAgentChoice = WorkerCli | 'auto' | 'off';

/**
 * The agents an image run tries, first one first, of those `available`: the chosen one, then, when it may hand over
 * (`imageRelay`, always so in automatic), the others that draw in the order of who takes over, then the rest. A chosen agent
 * that is not available counts as automatic.
 */
export function imageOrder(preferences: { imageAgent?: ImageAgentChoice; imageRelay?: boolean; providerFallbackOrder?: readonly Provider[] }, available: readonly WorkerCli[]): WorkerCli[] {
  if (preferences.imageAgent === 'off') return [];
  const order = [...(preferences.providerFallbackOrder ?? []).filter(isWorkerCli), ...IMAGE_AGENTS].filter((cli, index, all) => all.indexOf(cli) === index && IMAGE_AGENTS.includes(cli) && available.includes(cli));
  const chosen = preferences.imageAgent;
  if (!chosen || chosen === 'auto' || !order.includes(chosen)) return order;
  return preferences.imageRelay === false ? [chosen] : [chosen, ...order.filter((cli) => cli !== chosen)];
}

/** Who takes over at a usage limit, first one first: the default agent, then the settings' order. */
export function relayOrder(order: readonly Provider[], preferred: Provider = 'claude'): Provider[] {
  return [preferred, ...order.filter((each) => each !== preferred)];
}

interface LimitedSession { provider?: WorkerCli; pausedUntil?: number; limitOrigin?: { agent: Provider; backAt?: number }; agentLimits?: Partial<Record<WorkerCli, number>> }
/** The agents a usage limit holds now, as the sessions it stopped or drove away tell it. Claude is not one: its accounts have their own usage. */
export function agentsAtLimit(sessions: readonly LimitedSession[], now: number): WorkerCli[] {
  const held = sessions.flatMap(({ provider, pausedUntil, limitOrigin, agentLimits }) => [
    provider && pausedUntil !== undefined && pausedUntil > now ? provider : [],
    limitOrigin && limitOrigin.agent !== 'claude' && (limitOrigin.backAt ?? 0) > now ? limitOrigin.agent : [],
    WORKER_CLIS.filter((cli) => (agentLimits?.[cli] ?? 0) > now),
  ].flat());
  return [...new Set(held)];
}

export const CLAUDE_INSTALL = 'npm install -g @anthropic-ai/claude-code';

export type AskMode = 'manual' | 'acceptEdits' | 'auto';
export const ASK_MODES: Record<WorkerCli | 'claude', readonly AskMode[]> = {
  claude: ['manual', 'acceptEdits', 'auto'],
  codex: ['manual', 'auto'],
  gemini: ['manual', 'acceptEdits', 'auto'],
  kimi: ['manual'],
  opencode: ['manual', 'acceptEdits'],
  custom: ['manual', 'acceptEdits', 'auto'],
};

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
