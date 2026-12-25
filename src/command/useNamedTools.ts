import { useEffect, useMemo } from 'react';
import type { WorkerCli } from '../../shared/protocol.ts';
import { agentRunner, connectionFor, namedTools, serversOf, TOOLS, type NamedTool } from '../../shared/tools.ts';
import { logoOf, type ToolLogos } from '../../shared/tool-logos.ts';
import { language, t } from '../i18n/index.ts';
import { can } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';

export interface MentionableTool extends NamedTool { detail: string; shownLogo: string }

export const namedLogo = ({ name, server, tool, logo }: NamedTool, chosen: ToolLogos | undefined) => logoOf({ name: server ?? name, tool, logo }, chosen) ?? 'server';

const NONE: readonly MentionableTool[] = [];

/** `machine`: a session of another computer, whose tools this one does not know: none is offered. */
export function useNamedTools(account: string, agent: WorkerCli | null, machine?: string): readonly MentionableTool[] {
  const tools = useSessions((s) => s.tools);
  const uses = useSessions((s) => s.preferences.toolUses);
  const github = useSessions((s) => !!s.preferences.forges?.github);
  const hidden = useSessions((s) => s.preferences.hiddenServers);
  const logos = useSessions((s) => s.preferences.toolLogos);
  const live = useSessions((s) => s.connection === 'live');
  const unknown = !tools;
  useEffect(() => {
    const { scope, send } = useSessions.getState();
    if (live && unknown && can(scope, 'tools')) send({ t: 'tools', list: true });
  }, [live, unknown]);
  return useMemo(() => {
    if (machine) return NONE;
    const runner = agent ? agentRunner(agent) : account;
    return namedTools(tools ? serversOf(tools, runner, !agent, { uses, hidden }) : [], github).map((named) => {
      const connected = tools?.connected.find((each) => each.name === named.server);
      const server = connected ? undefined : tools?.servers.find((each) => each.name === named.server);
      const status = connected ? connectionFor(connected, uses, runner)?.status : server?.accounts[account]?.status;
      const tool = TOOLS.find((each) => each.id === named.tool);
      const words = t.addons.tools;
      const line = (tool?.mentions?.find((each) => each.name === named.name) ?? tool)?.line[language] ?? (server?.kind === 'local' ? words.ownLocal : words.ownRemote);
      return { ...named, shownLogo: namedLogo(named, logos), detail: status === 'signedOut' ? `${line} · ${words.states.signedOut}` : line };
    });
  }, [tools, uses, github, hidden, logos, account, agent, machine]);
}
