// The agents the add dialog and the onboarding offer: the built-in ones, then the catalog's (shared/agent-catalog-data.ts).
import { AGENT_CATALOG } from '../../shared/agent-catalog-data.ts';
import type { CatalogAgent } from '../../shared/agent-catalog.ts';
import { type AddedAgent, type AddedCli, addedAgent, BUILT_IN_CLIS, isBuiltIn, PROVIDERS, type WorkerCli } from '../../shared/providers.ts';
import type { Preferences, WorkerSignIn } from '../../shared/protocol.ts';
import { fold, foldQuery } from '../../shared/search.ts';

/** `here`: its program is on this computer, not added yet. */
export type OfferState = 'added' | 'here' | 'missing';
export interface AgentOffer { cli: WorkerCli; name: string; state: OfferState }

const cliOf = (agent: CatalogAgent): AddedCli => `acp-${agent.id}`;
const byCli = new Map<WorkerCli, CatalogAgent>(AGENT_CATALOG.map((agent) => [cliOf(agent), agent]));
export const catalogAgent = (cli: WorkerCli): CatalogAgent | undefined => byCli.get(cli);

interface Known { preferences: Pick<Preferences, 'agents'>; status: Partial<Record<WorkerCli, WorkerSignIn>>; catalogFound: readonly string[] }

export function offerState(cli: WorkerCli, { preferences, status, catalogFound }: Known): OfferState {
  if (isBuiltIn(cli)) return status[cli] ? 'added' : 'missing';
  if (addedAgent(preferences, cli)) return 'added';
  return catalogFound.includes(cli.slice('acp-'.length)) ? 'here' : 'missing';
}

/** Installed, but it cannot run without a recent Node: what it says in place of « not found ». */
export const lacksNode = (cli: WorkerCli, { status, needsNode }: Pick<Known, 'status'> & { needsNode: readonly string[] }): boolean => !status[cli] && needsNode.includes(cli);

/** Every agent on offer, those whose program is here first: nothing to install for them. */
export function agentOffers(known: Known, query = ''): AgentOffer[] {
  const all = [...BUILT_IN_CLIS.map((cli) => ({ cli, name: PROVIDERS[cli].name as string })), ...AGENT_CATALOG.map((agent) => ({ cli: cliOf(agent) as WorkerCli, name: agent.name }))]
    .filter(({ name }) => fold(name).folded.includes(foldQuery(query)))
    .map((offer): AgentOffer => ({ ...offer, state: offerState(offer.cli, known) }));
  return [...all.filter((offer) => offer.state === 'here'), ...all.filter((offer) => offer.state !== 'here')];
}

/** What the grid shows before a search or « See all »: a few agents not in the list yet, those installed first. */
export const FEW_AGENTS = 6;
export const fewOffers = (known: Known): AgentOffer[] => agentOffers(known).filter((offer) => offer.state !== 'added').slice(0, FEW_AGENTS);

/** The settings with one more agent, or the same one with another command. */
export function withAgent(preferences: Pick<Preferences, 'agents'>, agent: Pick<AddedAgent, 'id' | 'name'> & { command: string }): Pick<Preferences, 'agents'> {
  return { agents: [...(preferences.agents ?? []).filter((each) => each.id !== agent.id), { on: true, model: '', ...agent }] };
}

/** The settings without an agent; new sessions go back to Claude when they started on it. */
export function withoutAgent(preferences: Pick<Preferences, 'agents' | 'defaultProvider'>, cli: WorkerCli): Partial<Preferences> {
  return { agents: (preferences.agents ?? []).filter((each) => each.id !== cli), ...(preferences.defaultProvider === cli ? { defaultProvider: 'claude' } : {}) };
}

/** An id for a command of the user's own, free in their list. */
export function ownAgentId(preferences: Pick<Preferences, 'agents'>): AddedCli {
  let count = 1;
  while (addedAgent(preferences, `acp-own-${count}`)) count++;
  return `acp-own-${count}`;
}
