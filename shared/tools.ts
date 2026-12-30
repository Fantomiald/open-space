// The tools of the Tools page: MCP servers Snowkite signs in to itself (server/connections.ts) and hands to every agent
// through its relay (server/tool-relay.ts), and the ones the user's Claude Code already has (server/tools.ts), for Claude alone.
// Only official remote servers are offered: each address was read in the service's own docs, and each but the `claudeOnly`
// ones registered an app it did not know (checked 23/12/2026).
import type { Language } from './i18n.ts';
import type { WorkerCli } from './providers.ts';

export const TOOL_CATEGORIES = ['code', 'project', 'knowledge', 'product'] as const;
export type ToolCategory = (typeof TOOL_CATEGORIES)[number];
type Words = Record<Language, string>;

export interface CatalogTool {
  id: string;
  name: Words;
  /** what "@" calls it, when it is not its name */
  mentions?: readonly { name: string; line: Words }[];
  /** what it holds, in a few words */
  line: Words;
  /** what an agent does with it */
  about: Words;
  category: ToolCategory;
  /** its MCP server; null for GitHub, reached through `gh` (server/forges.ts) */
  url: string | null;
  /** it only takes the apps it knows: Claude Code signs in to it, for Claude alone */
  claudeOnly?: true;
  site: string;
  /** requests that open the launcher ready to send */
  asks: Record<Language, readonly string[]>;
}

const same = (name: string): Words => ({ fr: name, en: name });

export const TOOLS: readonly CatalogTool[] = [
  {
    id: 'github', name: same('GitHub'), category: 'code', url: null, site: 'https://github.com',
    line: { fr: 'PR, issues et checks', en: 'PRs, issues and checks' },
    about: { fr: 'Snowkite suit tes pull requests et prévient l’agent quand un check casse ou qu’un avis tombe.', en: 'Snowkite follows your pull requests and tells the agent when a check fails or a review comes in.' },
    asks: { fr: ['Relis les pull requests qui m’attendent', 'Répare les checks de ma dernière pull request', 'Trie les nouvelles issues'], en: ['Review the pull requests waiting for me', 'Fix the checks of my last pull request', 'Sort the new issues'] },
  },
  {
    id: 'sentry', name: same('Sentry'), category: 'code', url: 'https://mcp.sentry.dev/mcp', site: 'https://sentry.io',
    line: { fr: 'Les erreurs de tes apps', en: 'Your apps’ errors' },
    about: { fr: 'Ton agent lit l’erreur, trouve la cause et prépare le correctif.', en: 'Your agent reads the error, finds the cause and prepares the fix.' },
    asks: { fr: ['Corrige l’erreur Sentry la plus fréquente', 'Qu’est-ce qui casse sur Sentry depuis hier ?', 'Regroupe les erreurs Sentry qui ont la même cause'], en: ['Fix the most frequent Sentry error', 'What has been breaking in Sentry since yesterday?', 'Group the Sentry errors that share a cause'] },
  },
  {
    id: 'vercel', name: same('Vercel'), category: 'code', url: 'https://mcp.vercel.com', site: 'https://vercel.com',
    line: { fr: 'Déploiements et logs', en: 'Deployments and logs' },
    about: { fr: 'Ton agent suit tes déploiements et lit les logs quand ça casse.', en: 'Your agent follows your deployments and reads the logs when one breaks.' },
    asks: { fr: ['Pourquoi mon dernier déploiement Vercel a échoué ?', 'Lis les logs Vercel et dis-moi ce qui cloche'], en: ['Why did my last Vercel deployment fail?', 'Read the Vercel logs and tell me what is wrong'] },
  },
  {
    id: 'supabase', name: same('Supabase'), category: 'code', url: 'https://mcp.supabase.com/mcp', site: 'https://supabase.com',
    line: { fr: 'Base et migrations', en: 'Database and migrations' },
    about: { fr: 'Ton agent lit le schéma de ta base avant d’écrire une requête.', en: 'Your agent reads your database’s schema before writing a query.' },
    asks: { fr: ['Explique-moi le schéma de ma base Supabase', 'Trouve les requêtes lentes de ma base Supabase'], en: ['Explain the schema of my Supabase database', 'Find the slow queries of my Supabase database'] },
  },
  {
    id: 'cloudflare', name: same('Cloudflare'), category: 'code', url: 'https://mcp.cloudflare.com/mcp', site: 'https://www.cloudflare.com',
    line: { fr: 'Workers, DNS et cache', en: 'Workers, DNS and cache' },
    about: { fr: 'Ton agent gère tes Workers, tes domaines et leur cache.', en: 'Your agent handles your Workers, your domains and their cache.' },
    asks: { fr: ['Quel Worker Cloudflare renvoie des erreurs ?', 'Vérifie les DNS de mon domaine sur Cloudflare'], en: ['Which Cloudflare Worker returns errors?', 'Check my domain’s DNS on Cloudflare'] },
  },
  {
    id: 'gitlab', name: same('GitLab'), category: 'code', url: 'https://gitlab.com/api/v4/mcp', site: 'https://gitlab.com',
    line: { fr: 'MR et pipelines', en: 'MRs and pipelines' },
    about: { fr: 'Ton agent lit tes merge requests et suit leurs pipelines, sur gitlab.com.', en: 'Your agent reads your merge requests and follows their pipelines, on gitlab.com.' },
    asks: { fr: ['Relis les merge requests GitLab qui m’attendent', 'Pourquoi mon pipeline GitLab a échoué ?'], en: ['Review the GitLab merge requests waiting for me', 'Why did my GitLab pipeline fail?'] },
  },
  {
    id: 'linear', name: same('Linear'), category: 'project', url: 'https://mcp.linear.app/mcp', site: 'https://linear.app',
    line: { fr: 'Tickets et cycles', en: 'Issues and cycles' },
    about: { fr: 'Donne un ticket à ton agent: il le lit, le code, et met Linear à jour.', en: 'Give your agent an issue: it reads it, codes it and updates Linear.' },
    asks: { fr: ['Prends mon ticket Linear le plus urgent', 'Résume le cycle Linear en cours', 'Crée un ticket Linear pour ce bug: '], en: ['Take my most urgent Linear issue', 'Sum up the current Linear cycle', 'Create a Linear issue for this bug: '] },
  },
  {
    id: 'atlassian', name: { fr: 'Jira et Confluence', en: 'Jira and Confluence' }, mentions: [{ name: 'Jira', line: { fr: 'Tickets et sprints', en: 'Issues and sprints' } }, { name: 'Confluence', line: { fr: 'Pages', en: 'Pages' } }], category: 'project', url: 'https://mcp.atlassian.com/v2/mcp', site: 'https://www.atlassian.com',
    line: { fr: 'Tickets et pages', en: 'Issues and pages' },
    about: { fr: 'Donne un ticket à ton agent: il le lit, le code, et le fait avancer dans le sprint.', en: 'Give your agent an issue: it reads it, codes it and moves it along the sprint.' },
    asks: { fr: ['Prends mon prochain ticket Jira', 'Où en est le sprint Jira ?', 'Trouve la page Confluence sur '], en: ['Take my next Jira issue', 'Where does the Jira sprint stand?', 'Find the Confluence page about '] },
  },
  {
    id: 'notion', name: same('Notion'), category: 'knowledge', url: 'https://mcp.notion.com/mcp', site: 'https://www.notion.com',
    line: { fr: 'Pages et bases', en: 'Pages and databases' },
    about: { fr: 'Tes specs et tes notes deviennent le contexte de tes sessions.', en: 'Your specs and notes become the context of your sessions.' },
    asks: { fr: ['Code la feature décrite dans cette page Notion: ', 'Cherche dans Notion ce qu’on a décidé sur '], en: ['Code the feature described in this Notion page: ', 'Search Notion for what we decided about '] },
  },
  {
    id: 'figma', name: same('Figma'), category: 'knowledge', url: 'https://mcp.figma.com/mcp', claudeOnly: true, site: 'https://www.figma.com',
    line: { fr: 'Maquettes et variables', en: 'Designs and variables' },
    about: { fr: 'Ton agent lit la maquette elle-même: tailles, couleurs et textes exacts.', en: 'Your agent reads the design itself: exact sizes, colors and texts.' },
    asks: { fr: ['Code cet écran Figma: ', 'Compare la page à sa maquette Figma: '], en: ['Code this Figma screen: ', 'Compare the page with its Figma design: '] },
  },
  {
    id: 'airtable', name: same('Airtable'), category: 'knowledge', url: 'https://mcp.airtable.com/mcp', site: 'https://airtable.com',
    line: { fr: 'Bases, tables et fiches', en: 'Bases, tables and records' },
    about: { fr: 'Ton agent lit tes bases et y range ce qu’il trouve.', en: 'Your agent reads your bases and files what it finds in them.' },
    asks: { fr: ['Résume ma base Airtable ', 'Ajoute une fiche dans Airtable pour '], en: ['Sum up my Airtable base ', 'Add an Airtable record for '] },
  },
  {
    id: 'posthog', name: same('PostHog'), category: 'product', url: 'https://mcp.posthog.com/mcp', site: 'https://posthog.com',
    line: { fr: 'Usage, tunnels et tests A/B', en: 'Usage, funnels and A/B tests' },
    about: { fr: 'Ton agent vérifie si ce qu’il a codé sert vraiment.', en: 'Your agent checks whether what it coded is really used.' },
    asks: { fr: ['Où est-ce qu’on perd les gens, d’après PostHog ?', 'Cette feature est utilisée, d’après PostHog ?'], en: ['Where do we lose people, according to PostHog?', 'Is this feature used, according to PostHog?'] },
  },
  {
    id: 'stripe', name: same('Stripe'), category: 'product', url: 'https://mcp.stripe.com', site: 'https://stripe.com',
    line: { fr: 'Paiements et abonnements', en: 'Payments and subscriptions' },
    about: { fr: 'Paiements, clients et abonnements, sans quitter ta session. Stripe redemande une connexion tous les 14 jours.', en: 'Payments, customers and subscriptions, without leaving your session. Stripe asks you to sign in again every 14 days.' },
    asks: { fr: ['Pourquoi ce paiement Stripe a échoué ? ', 'Compte mes abonnements Stripe actifs'], en: ['Why did this Stripe payment fail? ', 'Count my active Stripe subscriptions'] },
  },
];

/** What names an MCP server, as Claude Code takes it. */
export const isServerName = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9_-]{1,64}$/.test(value);
export const MAX_SERVER_URL = 500;

/** The address of a server the user adds: http(s), without a user name, a password nor a fragment; null for any other. */
export function serverUrl(value: unknown): string | null {
  if (typeof value !== 'string' || value.length > MAX_SERVER_URL || /\s/.test(value.trim())) return null;
  let url: URL;
  try { url = new URL(value.trim()); } catch { return null; }
  if ((url.protocol !== 'https:' && url.protocol !== 'http:') || !url.hostname || url.username || url.password || url.hash) return null;
  return url.href;
}

const hostOf = (url: string) => { try { return new URL(url).host.toLowerCase(); } catch { return ''; } };
/** The tool of the catalogue a server's address belongs to: its host is enough (a project in its path, an older version). */
export const toolOfUrl = (url: string): string | null => TOOLS.find((tool) => tool.url && hostOf(tool.url) === hostOf(url))?.id ?? null;

/** What `claude mcp get` says of a server on one account; null for a command of this computer, which nothing starts to look at it. */
export type ToolStatus = 'checking' | 'connected' | 'signedOut' | 'failed';
/** `noTerminal`: Claude Code only signs in from a terminal, and this computer gives none (node-pty did not load) */
export type ToolProblem = 'timedOut' | 'refused' | 'noSignIn' | 'noTerminal';
export interface ToolOnAccount { status: ToolStatus | null; busy?: 'login' | 'logout'; problem?: ToolProblem }

/** An MCP server as the page knows it: never its address, headers, arguments nor variables, which may hold keys. */
export interface ToolServer {
  name: string;
  kind: 'remote' | 'local';
  /** the tool of the catalogue it is, null for one of the user's own */
  tool: string | null;
  /** the shipped logo it was recognised by (shared/tool-logos.ts) */
  logo?: string;
  /** it carries a key of its own: there is nothing to sign in to */
  keyed?: true;
  /** by account id (MAIN_ACCOUNT included) */
  accounts: Record<string, ToolOnAccount>;
}

export const MAX_LABEL = 40;
/** The name of a header a key may go in. */
export const isHeaderName = (value: string) => /^[A-Za-z0-9!#$%&'*+.^_`|~-]{1,100}$/.test(value);
export const isConnectionId = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{16}$/.test(value);
export const cleanLabel = (value: string) => value.replace(/\s+/g, ' ').trim().slice(0, MAX_LABEL);
/** `elsewhere`: it signs its users in on another site, `place`, which the user has to agree to; `unknownApp`: the service only takes the apps it knows; `keyNeeded`: it wants a key and has no sign-in */
export type ConnectionProblem = 'timedOut' | 'refused' | 'elsewhere' | 'unknownApp' | 'keyNeeded' | 'unreachable';
/** One sign-in to a tool: two companies' Jira are two connections. */
export interface ToolConnection {
  id: string;
  /** the name the user gave it, '' until then */
  label: string;
  status: ToolStatus;
  problem?: ConnectionProblem;
  place?: string;
  /** left out: signed in to in the browser */
  way?: 'key' | 'command';
  /** the browser is open on the sign-in; `link` is its address, once known */
  waiting?: { link: string | null };
}
/** A tool Snowkite holds the sign-ins of, every agent's. */
export interface ConnectedTool { name: string; tool: string | null; logo?: string; connections: ToolConnection[] }

/** `working`: the names Claude Code is adding or removing right now. */
export interface ToolsState { servers: ToolServer[]; connected: ConnectedTool[]; working: string[]; found?: FoundServer[] }
/** A server an agent of this computer has in its own settings, that every agent could have. */
export interface FoundServer { from: 'claude' | WorkerCli; name: string; kind: 'remote' | 'local'; tool: string | null; logo?: string }

/** Who uses the tools: a Claude account, by its id, or another agent (agentRunner). */
export type ToolRunner = string;
export const agentRunner = (cli: string): ToolRunner => `agent:${cli}`;
export const NO_CONNECTION = 'off';
/** The connection each runner uses of each tool, by runner then tool name, or NO_CONNECTION (Preferences.toolUses); left out: the first one. */
export type ToolUses = Record<ToolRunner, Record<string, string>>;

const pickedOf = (uses: ToolUses | undefined, runner: ToolRunner, name: string) => {
  const own = uses && Object.hasOwn(uses, runner) ? uses[runner] : undefined;
  return own && Object.hasOwn(own, name) ? own[name] : undefined;
};

/** The connection `runner` uses of a tool: the one chosen while it exists, else the first; null when it is turned off. */
export function connectionFor<T extends { id: string }>(tool: { name: string; connections: readonly T[] }, uses: ToolUses | undefined, runner: ToolRunner): T | null {
  const use = pickedOf(uses, runner, tool.name);
  if (use === NO_CONNECTION) return null;
  return tool.connections.find((each) => each.id === use) ?? tool.connections[0] ?? null;
}

export function chooseConnection(uses: ToolUses | undefined, runner: ToolRunner, name: string, use: string | null): ToolUses {
  const { [name]: _was, ...others } = uses && Object.hasOwn(uses, runner) ? uses[runner] : {};
  const { [runner]: _runner, ...rest } = uses ?? {};
  const next = use === null ? others : { ...others, [name]: use };
  return Object.keys(next).length ? { ...rest, [runner]: next } : rest;
}

/** Those of `runners` that used a connection now gone lose the tool, rather than write to another company's without a word. */
export function leaveConnection(uses: ToolUses | undefined, runners: readonly ToolRunner[], gone: { connection: string; name: string; first: boolean }): ToolUses {
  return [...new Set([...runners, ...Object.keys(uses ?? {})])].reduce<ToolUses>((left, runner) => {
    const use = pickedOf(left, runner, gone.name);
    return use === gone.connection || (use === undefined && gone.first) ? chooseConnection(left, runner, gone.name, NO_CONNECTION) : left;
  }, uses ?? {});
}

/** The same without a tool that is gone, or without a runner that is. */
export function forgetUses(uses: ToolUses | undefined, gone: { name?: string; runner?: ToolRunner }): ToolUses {
  return Object.fromEntries(Object.entries(uses ?? {}).flatMap(([runner, own]) => {
    const kept = Object.entries(own).filter(([name]) => name !== gone.name);
    return runner === gone.runner || !kept.length ? [] : [[runner, Object.fromEntries(kept)]];
  }));
}

/** Whether Claude Code's own server gives way to a tool Snowkite is signed in to. */
const replaced = (server: Pick<ToolServer, 'name' | 'tool'>, connected: readonly ConnectedTool[]) =>
  connected.some((each) => each.connections.length > 0 && (each.name === server.name || (each.tool !== null && each.tool === server.tool)));

/** The servers a session of `runner` has: the tools Snowkite hands it, then Claude Code's own for a Claude account. */
export function serversOf({ servers, connected }: Pick<ToolsState, 'servers' | 'connected'>, runner: ToolRunner, claude: boolean, { uses, hidden }: { uses?: ToolUses; hidden?: HiddenServers }): Pick<ToolServer, 'name' | 'tool' | 'logo'>[] {
  return [
    ...connected.filter((each) => connectionFor(each, uses, runner)),
    ...(claude ? servers.filter((server) => !replaced(server, connected) && !hiddenOn(hidden, runner).includes(server.name)) : []),
  ].map(({ name, tool, logo }) => ({ name, tool, ...(logo ? { logo } : {}) }));
}

/** Claude Code's servers a Claude account starts without: those turned off for it, and those Snowkite takes the place of. */
export const deniedServers = ({ servers, connected }: Pick<ToolsState, 'servers' | 'connected'>, account: string, hidden: HiddenServers | undefined): string[] =>
  [...new Set([...hiddenOn(hidden, account), ...servers.filter((server) => replaced(server, connected)).map((server) => server.name)])];

/** The servers each account does not see (Preferences.hiddenServers), by account id; an account left out sees them all. */
export type HiddenServers = Record<string, string[]>;

export const hiddenOn = (hidden: HiddenServers | undefined, account: string): readonly string[] => (hidden && Object.hasOwn(hidden, account) ? hidden[account] : []);

export function hideServer(hidden: HiddenServers | undefined, account: string, server: string, hide: boolean): HiddenServers {
  const names = hiddenOn(hidden, account).filter((name) => name !== server);
  const { [account]: _was, ...others } = hidden ?? {};
  return hide ? { ...others, [account]: [...names, server] } : names.length ? { ...others, [account]: names } : others;
}

/** The same without a server that is gone, or without an account that is. */
export function forgetHidden(hidden: HiddenServers | undefined, gone: { server?: string; account?: string }): HiddenServers {
  return Object.fromEntries(Object.entries(hidden ?? {}).flatMap(([account, names]) => {
    const kept = names.filter((name) => name !== gone.server);
    return account === gone.account || !kept.length ? [] : [[account, kept]];
  }));
}

/** A tool "@" can name in a message: `tool` in the catalogue, null for the user's own server; `server` null for GitHub (`gh`). */
export interface NamedTool { name: string; tool: string | null; server: string | null; logo?: string }

/** The tools "@" can name: GitHub when it is on, then the servers (serversOf), each by a name of its own. */
export function namedTools(servers: readonly Pick<ToolServer, 'name' | 'tool' | 'logo'>[], github: boolean): NamedTool[] {
  const named: NamedTool[] = github ? [{ name: 'GitHub', tool: 'github', server: null }] : [];
  for (const { name: server, tool: id, logo } of servers) {
    const tool = TOOLS.find((each) => each.id === id);
    const free = (tool ? tool.mentions?.map((each) => each.name) ?? [tool.name.en] : []).filter((name) => !named.some((each) => each.name === name));
    for (const name of free.length ? free : [server]) named.push({ name, tool: id, server, ...(logo ? { logo } : {}) });
  }
  return named;
}

/** Those a session's name does not hide: "@Linear" is the session called Linear when there is one, but not one only tagged so. */
export function toolsNotSessions<T extends NamedTool>(tools: readonly T[], sessions: Iterable<{ name: string; title?: string }>): T[] {
  if (!tools.length) return [];
  const taken = new Set([...sessions].flatMap((session) => [session.name.toLowerCase(), session.title?.toLowerCase()]));
  return tools.filter((tool) => !taken.has(tool.name.toLowerCase()));
}

export type ToolSummary =
  | { is: 'local' | 'off' | 'busy' | 'checking' | 'signedOut' | 'failed' | 'on' }
  /** some accounts have it: `waiting` when another one could still sign in */
  | { is: 'some'; on: number; of: number; waiting: boolean }
  /** several connections, all signed in */
  | { is: 'connections'; count: number };

/** A tool at a glance, over the accounts the user has. */
export function summaryOf(server: ToolServer, accounts: readonly string[], hidden: HiddenServers | undefined): ToolSummary {
  const seen = accounts.filter((id) => !hiddenOn(hidden, id).includes(server.name));
  if (!seen.length) return { is: 'off' };
  if (server.kind === 'local') return { is: 'local' };
  const states = seen.map((id) => server.accounts[id] ?? { status: 'checking' as const });
  if (states.some((each) => each.busy)) return { is: 'busy' };
  if (states.some((each) => each.status === 'checking')) return { is: 'checking' };
  const on = states.filter((each) => each.status === 'connected').length;
  if (on === accounts.length) return { is: 'on' };
  if (on) return { is: 'some', on, of: accounts.length, waiting: on < seen.length };
  return { is: states.some((each) => each.status === 'signedOut') ? 'signedOut' : 'failed' };
}

/** A tool Snowkite is signed in to, at a glance, over its connections. */
export function connectedSummary({ connections }: ConnectedTool): ToolSummary {
  const all = (status: ToolStatus) => connections.every((each) => each.status === status);
  const some = (status: ToolStatus) => connections.some((each) => each.status === status);
  if (connections.some((each) => each.waiting)) return { is: 'busy' };
  if (some('checking')) return { is: 'checking' };
  if (all('connected')) return connections.length > 1 ? { is: 'connections', count: connections.length } : { is: 'on' };
  return { is: some('signedOut') ? 'signedOut' : 'failed' };
}
