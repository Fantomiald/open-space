import { language } from '../i18n/index.ts';
import { fold, foldQuery } from '../../shared/search.ts';
import type { AccountInfo, ForgeStatus, Preferences } from '../../shared/protocol.ts';
import { logoOf, type ToolLogos } from '../../shared/tool-logos.ts';
import { connectionFor, hiddenOn, TOOLS, type CatalogTool, type ConnectedTool, type HiddenServers, type ToolRunner, type ToolServer, type ToolsState, type ToolUses } from '../../shared/tools.ts';

export type GithubProblem = 'off' | 'checking' | 'missing' | 'signedOut';
export interface GithubState { problem: GithubProblem | null; account: string | null }

const GITHUB_HOST = 'github.com';

export function githubState(forges: readonly ForgeStatus[] | null, preferences: Pick<Preferences, 'forges'>): GithubState {
  const stopped = (problem: GithubProblem): GithubState => ({ problem, account: null });
  if (!preferences.forges?.github) return stopped('off');
  const status = forges?.find((each) => each.forge === 'github');
  if (!status) return stopped('checking');
  if (!status.version) return stopped('missing');
  const account = status.accounts.find((each) => each.host === GITHUB_HOST)?.user;
  return account ? { problem: null, account } : stopped('signedOut');
}

export const isGithub = (tool: CatalogTool | null) => !!tool && !tool.url;

export interface ShownTool { key: string; tool: CatalogTool | null; server: ToolServer | null; connected: ConnectedTool | null }

export function shownTools(state: ToolsState | null, github: GithubState): { installed: ShownTool[]; offered: CatalogTool[] } {
  const servers = state?.servers ?? [], connected = state?.connected ?? [];
  const installed: ShownTool[] = [], offered: CatalogTool[] = [];
  const placed = new Set<string>();
  for (const tool of TOOLS) {
    const server = servers.find((each) => each.tool === tool.id) ?? null;
    const signed = connected.find((each) => each.tool === tool.id) ?? null;
    if (server) placed.add(server.name);
    if (server || signed || (!tool.url && github.problem !== 'off')) installed.push({ key: tool.id, tool, server: signed ? null : server, connected: signed });
    else offered.push(tool);
  }
  const ownKey = (name: string) => `server:${name}`;
  const own = [
    ...connected.filter((each) => !each.tool).map((each): ShownTool => ({ key: ownKey(each.name), tool: null, server: null, connected: each })),
    ...servers.filter((server) => !placed.has(server.name) && !connected.some((each) => each.name === server.name)).map((server): ShownTool => ({ key: ownKey(server.name), tool: null, server, connected: null })),
  ];
  return { installed: [...installed, ...own], offered };
}

export function matchesTool(query: string, words: readonly string[]): boolean {
  const wanted = foldQuery(query);
  return !wanted || fold(words.join(' ')).folded.includes(wanted);
}

export const toolName = ({ tool, server, connected }: Pick<ShownTool, 'tool' | 'server' | 'connected'>) => tool?.name[language] ?? connected?.name ?? server?.name ?? '';

export const shownLogo = ({ tool, server, connected }: ShownTool, chosen: ToolLogos | undefined) => tool?.id ?? logoOf(connected ?? server ?? { name: '', tool: null }, chosen);

export const opensFor = (tool: ConnectedTool, uses: ToolUses | undefined, runner: ToolRunner) => connectionFor(tool, uses, runner)?.status === 'connected';

export const accountsWith = (server: ToolServer, accounts: readonly AccountInfo[], hidden: HiddenServers | undefined) =>
  accounts.filter((account) => server.accounts[account.id]?.status === 'connected' && !hiddenOn(hidden, account.id).includes(server.name));
