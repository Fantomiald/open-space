/**
 * The command-line agents a session can hand work to, or run on instead of Claude, over ACP. Adding one: its entry here,
 * its launch and modes in server/coding/src/agents/specs/agents.rs, its colour (--provider-<cli>) in src/design/tokens.css, its settings rows in the i18n.
 * Any other ACP agent is added by the user, from the catalog (shared/agent-catalog.ts) or by its command (Preferences.agents).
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
} as const satisfies Record<string, ProviderInfo>;

export type BuiltInCli = keyof typeof PROVIDERS;
export const BUILT_IN_CLIS = Object.keys(PROVIDERS) as BuiltInCli[];
/** An agent the user added (Preferences.agents): `acp-<id of the catalog>`, `acp-own-…` for a command of theirs, `custom` for the one from before there could be several. */
export type AddedCli = 'custom' | `acp-${string}`;
export type WorkerCli = BuiltInCli | AddedCli;
export type Provider = WorkerCli | 'claude';
export const isBuiltIn = (value: unknown): value is BuiltInCli => BUILT_IN_CLIS.some((cli) => cli === value);
export const isAddedCli = (value: unknown): value is AddedCli => value === 'custom' || (typeof value === 'string' && /^acp-[a-z0-9][a-z0-9-]{0,59}$/.test(value));
export const isWorkerCli = (value: unknown): value is WorkerCli => isBuiltIn(value) || isAddedCli(value);

/** How the accounts of an agent are added: signed in apart, or each with a key. */
export type AccountKind = 'signIn' | 'key';
/** None for an agent whose accounts cannot be told apart: OpenCode has one active account for the whole computer, and nothing is known of the others. */
const ACCOUNT_KINDS: Partial<Record<string, AccountKind>> = { codex: 'signIn', kimi: 'signIn', 'acp-grok-build': 'signIn', gemini: 'key', 'acp-github-copilot-cli': 'key' };
export const accountKind = (cli: string): AccountKind | null => ACCOUNT_KINDS[cli] ?? null;
/** The agents that say what is left of their limits (server/coding/src/agents/specs/agents.rs, `usage`; Codex by its own files). */
export const tellsUsage = (cli: WorkerCli): boolean => ['codex', 'gemini', 'acp-grok-build'].includes(baseOf(cli));
/** The agent another account of it runs (`acp-<agent>--<account>`); null for an agent that is not such an account. */
export function accountBase(cli: string): WorkerCli | null {
  const found = isAddedCli(cli) && /^acp-(.+?)--(.+)$/.exec(cli);
  if (!found) return null;
  const base: WorkerCli = isBuiltIn(found[1]) ? found[1] : `acp-${found[1]}`;
  return accountKind(base) ? base : null;
}
/** The agent whose program, modes and colours `cli` has: itself, unless it is another account of one. */
export const baseOf = (cli: WorkerCli): WorkerCli => accountBase(cli) ?? cli;
/** An id for one more account of `base`, free in the list. */
export function newAccountId(base: WorkerCli, agents: readonly AddedAgent[]): AddedCli {
  let number = 2;
  const id = (): AddedCli => `acp-${base.replace(/^acp-/, '')}--${number}`;
  while (agents.some((agent) => agent.id === id())) number++;
  return id();
}

export interface AddedAgent {
  id: AddedCli;
  name: string;
  /** its launch line (shared/custom-command.ts); absent on a linked device, which never sees it, and for another account of an agent */
  command?: string;
  on: boolean;
  /** what it runs on when the session names none ('' for its own) */
  model: string;
}
type WithAgents = { agents?: readonly AddedAgent[] };
/** Every agent a session may run on besides Claude: the built-in ones, then those the user added. */
export const agentClis = (preferences: WithAgents): WorkerCli[] => [...BUILT_IN_CLIS, ...(preferences.agents ?? []).map((agent) => agent.id)];
export const addedAgent = (preferences: WithAgents | undefined, cli: Provider): AddedAgent | undefined => preferences?.agents?.find((agent) => agent.id === cli);
/** Everything a session may run on, once, in the order they take over at a usage limit: the saved order first, the others after it. */
export function providerOrder(preferences: WithAgents & { providerFallbackOrder?: readonly Relay[] }): Provider[] {
  return savedRelays(preferences).filter(isProvider);
}

/** Who may take over at a usage limit: an agent, the main Claude account ('claude'), or another account ('account:<id>'). */
export type Relay = Provider | `account:${string}`;
export const isProvider = (relay: Relay): relay is Provider => !relay.startsWith('account:');
export const accountRelay = (id: string): Relay => (id ? `account:${id}` : 'claude');
export const relayAccount = (relay: Relay): string | null => (relay === 'claude' ? '' : isProvider(relay) ? null : relay.slice('account:'.length));

export function savedRelays(preferences: WithAgents & { providerFallbackOrder?: readonly Relay[] }): Relay[] {
  const known: Relay[] = ['claude', ...agentClis(preferences)];
  return [...new Set([...(preferences.providerFallbackOrder ?? []).filter((each) => !isProvider(each) || known.includes(each)), ...known])];
}

/**
 * Everyone who takes over at a usage limit, first one first: the default one, then the saved order. A subscription the
 * order does not name yet comes after the other Claude accounts; an account paid per use is there only once the user put it in.
 */
export function relayList(order: readonly Relay[], accounts: readonly { id: string; paid: boolean }[], preferred: Relay = 'claude'): Relay[] {
  const paid = new Set(accounts.filter((account) => account.paid).map((account) => accountRelay(account.id)));
  const own = accounts.map((account) => accountRelay(account.id));
  const list = [...new Set([preferred, ...order])].filter((each) => isProvider(each) || own.includes(each));
  const missing = own.filter((each) => !paid.has(each) && !list.includes(each) && each !== 'claude');
  const last = list.findLastIndex((each) => relayAccount(each) !== null && !paid.has(each));
  list.splice(last < 0 ? list.length : last + 1, 0, ...missing);
  return list;
}
/** Where a built-in agent signs in; an added one says it itself. */
export const signInCommand = (cli: WorkerCli): string => (isBuiltIn(cli) ? PROVIDERS[cli].signIn : '');

/** What a provider is called: an added agent by the name it was given, else `unnamed`, the reader's words for one without a name. */
export const providerName = (cli: Provider, preferences: WithAgents | undefined, unnamed: string): string =>
  (cli === 'claude' ? 'Claude' : isBuiltIn(cli) ? PROVIDERS[cli].name : addedAgent(preferences, cli)?.name || unnamed);

/**
 * What a session the page starts without naming an agent runs on: the default agent when it is ready; without Claude Code,
 * the first ready agent of the fallback order (nothing else could start); else Claude.
 */
export function newSessionProvider(preferences: WithAgents & { defaultProvider?: WorkerCli | 'claude'; providerFallbackOrder?: readonly Relay[] }, ready: readonly WorkerCli[], claudeFound: boolean): WorkerCli | 'claude' {
  const wanted = preferences.defaultProvider ?? 'claude';
  if (wanted !== 'claude' && ready.includes(wanted)) return wanted;
  return claudeFound ? 'claude' : providerOrder(preferences).filter(isWorkerCli).find((cli) => ready.includes(cli)) ?? 'claude';
}

/** The agents that draw pictures (server/coding/src/agents/specs/agents.rs AgentSpec.images says how): the generate_image tool hands them its work. */
export const IMAGE_AGENTS: readonly BuiltInCli[] = ['codex', 'gemini', 'opencode'];

/** Preferences.imageAgent: one agent that draws first, or 'auto' for the order of who takes over (providerFallbackOrder). */
export type ImageAgentChoice = BuiltInCli | 'auto' | 'off';

/**
 * The agents an image run tries, first one first, of those `available`: the chosen one, then, when it may hand over
 * (`imageRelay`, always so in automatic), the others that draw in the order of who takes over, then the rest. A chosen agent
 * that is not available counts as automatic.
 */
export function imageOrder(preferences: { imageAgent?: ImageAgentChoice; imageRelay?: boolean; providerFallbackOrder?: readonly Relay[] }, available: readonly WorkerCli[]): WorkerCli[] {
  if (preferences.imageAgent === 'off') return [];
  const order = [...(preferences.providerFallbackOrder ?? []).filter(isBuiltIn), ...IMAGE_AGENTS].filter((cli, index, all) => all.indexOf(cli) === index && IMAGE_AGENTS.includes(cli) && available.includes(cli));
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
    Object.keys(agentLimits ?? {}).filter(isWorkerCli).filter((cli) => (agentLimits?.[cli] ?? 0) > now),
  ].flat());
  return [...new Set(held)];
}

export const CLAUDE_INSTALL = 'npm install -g @anthropic-ai/claude-code';

export type AskMode = 'manual' | 'acceptEdits' | 'auto';
const ALL_MODES: readonly AskMode[] = ['manual', 'acceptEdits', 'auto'];
export const ASK_MODES: Record<BuiltInCli | 'claude', readonly AskMode[]> = {
  claude: ['manual', 'acceptEdits', 'auto'],
  codex: ['manual', 'auto'],
  gemini: ['manual', 'acceptEdits', 'auto'],
  kimi: ['manual'],
  opencode: ['manual', 'acceptEdits'],
};
export function askModes(cli: Provider): readonly AskMode[] {
  const base = cli === 'claude' ? cli : baseOf(cli);
  return base === 'claude' || isBuiltIn(base) ? ASK_MODES[base] : ALL_MODES;
}

/** What not every provider does: the page hides these controls for any other provider and the server refuses them. */
export type ProviderCapability = 'effort' | 'fastMode' | 'ultracode' | 'account' | 'remote' | 'duplicate' | 'aside' | 'views' | 'suggestions' | 'cacheTimer' | 'compact' | 'chrome' | 'testers' | 'resumeList' | 'roles' | 'restrict' | 'slashCommands';

/** `roles` is the role file applied natively (tools, model, skills); an agent still gets the role's text (server/common/src/settings/agent_roles.rs), so the role field is shown for every agent. */
/** For each capability, the providers that have it. Going back and copies are every provider's: Snowkite keeps the thread. */
const CAPABILITIES: Record<Exclude<ProviderCapability, 'duplicate'>, readonly string[]> = {
  effort: ['claude'], fastMode: ['claude'], ultracode: ['claude'], account: ['claude'], remote: ['claude'], aside: ['claude'], views: ['claude'],
  suggestions: ['claude'], cacheTimer: ['claude'], compact: ['claude'], chrome: ['claude'], testers: ['claude'], resumeList: ['claude', 'codex'], roles: ['claude'], restrict: ['claude'], slashCommands: ['claude'],
};

/** Whether the session's provider (none: Claude) offers `capability`. */
export const providerCan = (provider: string | undefined, capability: ProviderCapability): boolean => capability === 'duplicate' || CAPABILITIES[capability].includes(provider ?? 'claude');
