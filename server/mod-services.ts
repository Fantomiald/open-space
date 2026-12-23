// What a mod's page asks of the service the user connected it to (the kit's OpenSpace.call): only the operations named in
// mod-jira.ts, never an address or a query of the page's own: Jira over https, on the site the user gave, because it
// refuses a browser's calls.
// Linear and Sentry answer directly the page of a mod with a key of its own: nothing of that goes through here. A mod given a
// connection of the Tools page has no key: its calls go through the tool, by the operations named in mod-sentry.ts.
import { GH_ACCOUNT, type ModAnswer, type ModInfo } from '../shared/mods.ts';
import { st } from './i18n/index.ts';
import type { Json } from './json.ts';
import { githubOperations, type GhRunner } from './mod-github.ts';
import { jiraOperations } from './mod-jira.ts';
import { jiraAccountOperations } from './mod-jira-account.ts';
import { linearOperations } from './mod-linear.ts';
import { sentryOperations, type ToolAccess } from './mod-sentry.ts';
import type { TicketField } from './ticket-fields.ts';
import type { ToolCalls } from './tool-calls.ts';

/** Why a call did not go through: nobody is connected (or the service refuses who asks), or anything else. */
export class ServiceError extends Error {
  readonly reason: 'disconnected' | 'failed';
  /** the ids of the fields the service named in its refusal */
  readonly named: readonly string[];
  /** what to fill before asking again */
  readonly fields: readonly TicketField[];
  constructor(reason: 'disconnected' | 'failed', message: string, { named = [], fields = [] }: { named?: readonly string[]; fields?: readonly TicketField[] } = {}) {
    super(message);
    this.reason = reason;
    this.named = named;
    this.fields = fields;
  }
}

/** What a service lets a mod's page do, by name; each throws a ServiceError when it cannot. */
export type ServiceOperations = Record<string, (args: Json) => Promise<unknown>>;

export interface ServiceDeps {
  envOf: (id: string) => Record<string, string>;
  tools: Pick<ToolCalls, 'names' | 'takes' | 'call' | 'forget'>;
  gh: GhRunner;
}

function operationsFor(mod: ModInfo, { envOf, tools, gh }: ServiceDeps): ServiceOperations {
  const { uses } = mod;
  if (mod.connection === 'github' && uses === GH_ACCOUNT) return githubOperations(gh);
  if (uses) {
    const tool: ToolAccess = { names: () => tools.names(uses), takes: (name, argument) => tools.takes(uses, name, argument), call: (name, args) => tools.call(uses, name, args), act: (name, args) => tools.call(uses, name, args, true), forget: () => tools.forget(uses) };
    if (mod.connection === 'sentry') return sentryOperations(tool);
    if (mod.connection === 'jira') return jiraAccountOperations(uses, tool);
    if (mod.connection === 'linear') return linearOperations(tool);
  }
  if (mod.connection === 'jira') return jiraOperations(envOf(mod.id));
  throw new ServiceError('disconnected', st.mods.services.disconnected);
}

export async function callService(mod: ModInfo | undefined, operation: string, args: Json, deps: ServiceDeps): Promise<ModAnswer> {
  try {
    if (!mod?.connected) throw new ServiceError('disconnected', st.mods.services.disconnected);
    const operations = operationsFor(mod, deps);
    const run = Object.hasOwn(operations, operation) ? operations[operation] : undefined;
    if (!run) throw new ServiceError('failed', st.mods.services.unknown(operation));
    return { ok: true, value: (await run(args)) ?? null };
  } catch (error) {
    if (error instanceof ServiceError) return { ok: false, reason: error.reason, message: error.message, ...(error.fields.length ? { fields: error.fields } : {}) };
    return { ok: false, reason: 'failed', message: st.mods.services.unreachable };
  }
}
