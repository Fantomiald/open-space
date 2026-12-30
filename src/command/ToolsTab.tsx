import { useEffect, useRef, type ReactNode } from 'react';
import { addedAgent } from '../../shared/providers.ts';
import type { AccountInfo, WorkerCli } from '../../shared/protocol.ts';
import { agentRunner, type CatalogTool, connectedSummary, summaryOf, TOOL_CATEGORIES, type ToolRunner, type ToolSummary } from '../../shared/tools.ts';
import { language, t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { catalogAgent } from '../state/agent-catalog.ts';
import { agentName } from '../state/agent-name.ts';
import { accountsWith, githubState, isGithub, matchesTool, opensFor, shownLogo, type ShownTool, shownTools, toolName } from '../state/tools.ts';
import { AccountBadge, accountName, useReadyAgents } from './Accounts.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { McpIcon, PlusIcon, SearchIcon, StartingIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { ToolsMap } from './ToolsMap.tsx';

export interface Runner { id: ToolRunner; name: string; badge: ReactNode; agent: WorkerCli | null; account: AccountInfo | null }

export function useRunners(): Runner[] {
  const accounts = useSessions((s) => s.accounts);
  const preferences = useSessions((s) => s.preferences);
  const agents = useReadyAgents();
  return [
    ...accounts.map((account): Runner => ({ id: account.id, name: accounts.length > 1 ? accountName(account) : 'Claude', badge: <AccountBadge account={account} />, agent: null, account })),
    ...agents.map((cli): Runner => ({ id: agentRunner(cli), name: agentName(cli, preferences), badge: <AgentBadge cli={cli} missing={false} />, agent: cli, account: null })),
  ];
}

export function useTools() {
  const state = useSessions((s) => s.tools);
  const forges = useSessions((s) => s.forges);
  const preferences = useSessions((s) => s.preferences);
  const accounts = useSessions((s) => s.accounts);
  const github = githubState(forges, preferences);
  const accountIds = accounts.map((account) => account.id);
  const runners = useRunners();
  const summary = ({ server, connected }: ShownTool): ToolSummary => {
    if (connected) return connectedSummary(connected);
    if (server) return state?.working.includes(server.name) ? { is: 'checking' } : summaryOf(server, accountIds, preferences.hiddenServers);
    return { is: github.problem === null ? 'on' : github.problem === 'checking' ? 'checking' : 'signedOut' };
  };
  const serves = (each: ShownTool, runner: ToolRunner) => {
    if (each.connected) return opensFor(each.connected, preferences.toolUses, runner);
    if (each.server) return accountsWith(each.server, accounts, preferences.hiddenServers).some(({ id }) => id === runner);
    return isGithub(each.tool) && github.problem === null;
  };
  const live = (each: ShownTool) => runners.some(({ id }) => serves(each, id));
  return { state, github, accounts, runners, summary, live, serves, ...shownTools(state, github) };
}

export function installTool(tool: CatalogTool) {
  const { send, accounts, setPreferences, preferences } = useSessions.getState();
  if (!tool.url) setPreferences({ forges: { ...preferences.forges, github: true } });
  else send({ t: 'addTool', tool: tool.id, ...(tool.claudeOnly && accounts.length < 2 ? { account: accounts[0]?.id ?? '' } : {}) });
}

export const connect = (id: string, what: 'login' | 'cancel' | 'remove') => useSessions.getState().send({ t: 'connection', id, do: what });

export const signIn = (name: string, account: string) => useSessions.getState().send({ t: 'serverLogin', name, account });

export function ToolsTab({ query, onQuery, open, onOpen, onAdd }: { query: string; onQuery: (query: string) => void; open: string | null; onOpen: (key: string) => void; onAdd: () => void }) {
  const { state, installed, offered, accounts, runners, summary, live, serves } = useTools();
  const claude = useSessions((s) => s.claude?.found !== false);
  const logos = useSessions((s) => s.preferences.toolLogos);
  const search = useRef<HTMLInputElement>(null);
  const words = t.addons.tools;
  const wordsOf = (tool: CatalogTool) => [tool.name[language], tool.line[language], words.categories[tool.category]];
  const mine = installed.filter((each) => matchesTool(query, each.tool ? [...wordsOf(each.tool), each.server?.name ?? '', ...(each.connected?.connections.map(({ label }) => label) ?? [])] : [toolName(each), words.own]));
  const preferences = useSessions((s) => s.preferences);
  const holder = (from: WorkerCli | 'claude') => (from !== 'claude' && !addedAgent(preferences, from) && catalogAgent(from)?.name) || agentName(from, preferences);
  const found = (state?.found ?? []).filter((each) => matchesTool(query, [each.name, holder(each.from)]));
  const others = offered.filter((tool) => matchesTool(query, wordsOf(tool)));
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey || document.querySelector('dialog[open]')) return;
      if (event.target instanceof HTMLElement && (event.target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(event.target.tagName))) return;
      event.preventDefault();
      search.current?.focus();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  return (
    <>
      <div className="cp-addons__hero">
        <div>
          <h3>{words.heading}</h3>
          <p>{words.intro}</p>
          <label className="cp-addons__search">
            <SearchIcon />
            <input ref={search} type="search" value={query} placeholder={words.search} aria-label={words.search} autoComplete="off" onChange={(event) => onQuery(event.target.value)} />
          </label>
        </div>
        <ToolsMap tools={installed} runners={runners} live={live} serves={serves} onOpen={onOpen} onNext={() => search.current?.focus()} />
      </div>
      {mine.length > 0 && (
        <Group title={words.installed} count={mine.length}>
          {mine.map((each) => (
            <Tile key={each.key} name={toolName(each)} line={each.tool?.line[language] ?? (isLocal(each) ? words.ownLocal : words.ownRemote)} logo={<ToolLogo logo={shownLogo(each, logos)} local={isLocal(each)} />} open={open === each.key} onOpen={() => onOpen(each.key)}>
              <State summary={summary(each)} github={isGithub(each.tool)} onAct={() => {
                const { server, connected } = each;
                if (connected?.connections.length === 1) connect(connected.connections[0].id, 'login');
                else if (server && accounts.length < 2) signIn(server.name, accounts[0]?.id ?? '');
                onOpen(each.key);
              }} />
            </Tile>
          ))}
        </Group>
      )}
      {found.length > 0 && (
        <Group title={words.found} count={found.length}>
          {found.map((each) => (
            <li key={each.name} className="cp-tool">
              <ToolLogo logo={each.tool ?? each.logo ?? null} local={each.kind === 'local'} />
              <span className="cp-tool__text"><strong title={each.name}>{each.name}</strong><small>{words.foundIn(holder(each.from))}</small></span>
              <button type="button" className="cp-button" aria-label={words.giveNamed(each.name)} onClick={() => useSessions.getState().send({ t: 'importServer', from: each.from, name: each.name })}>{words.give}</button>
            </li>
          ))}
        </Group>
      )}
      {TOOL_CATEGORIES.map((category) => {
        const list = others.filter((tool) => tool.category === category);
        return list.length > 0 && (
          <Group key={category} title={words.categories[category]}>
            {list.map((tool) => (
              <Tile key={tool.id} name={tool.name[language]} line={tool.line[language]} logo={<ToolLogo logo={tool.id} />} open={open === tool.id} onOpen={() => onOpen(tool.id)}>
                {state?.working.includes(tool.id)
                  ? <span className="cp-tool__state" role="status"><StartingIcon />{words.states.installing}</span>
                  : <button type="button" className="cp-icon-button cp-addons__add" disabled={!claude && !!tool.claudeOnly} aria-label={`${words.install} ${tool.name[language]}`} title={`${words.install} ${tool.name[language]}`} onClick={() => { installTool(tool); onOpen(tool.id); }}><PlusIcon /></button>}
              </Tile>
            ))}
          </Group>
        );
      })}
      {!mine.length && !others.length && !found.length && (
        <EmptyState icon={<McpIcon />} title={words.none(query.trim())} text={words.noneText}>
          <button type="button" className="cp-button" onClick={onAdd}><PlusIcon />{t.addons.server.title}</button>
        </EmptyState>
      )}
    </>
  );
}

export const isLocal = ({ server, connected }: ShownTool) => server?.kind === 'local' || !!connected?.connections.some((each) => each.way === 'command');

function Group({ title, count, children }: { title: string; count?: number; children: ReactNode }) {
  return (
    <section className="cp-addons__group" aria-label={title}>
      <header><h4>{title}</h4>{count !== undefined && <span>{count}</span>}</header>
      <ul className="cp-tools">{children}</ul>
    </section>
  );
}

function Tile({ name, line, logo, open, onOpen, children }: { name: string; line: string; logo: ReactNode; open: boolean; onOpen: () => void; children: ReactNode }) {
  return (
    <li className="cp-tool" data-open={open || undefined}>
      <button type="button" className="cp-tool__open" aria-expanded={open} aria-label={name} onClick={onOpen} />
      {logo}
      <span className="cp-tool__text"><strong>{name}</strong><small>{line}</small></span>
      {children}
    </li>
  );
}

function State({ summary, github, onAct }: { summary: ToolSummary; github: boolean; onAct: () => void }) {
  const words = t.addons.tools;
  if (summary.is === 'signedOut') return <button type="button" className="cp-button" onClick={onAct}>{github ? words.finish : words.connect}</button>;
  return <ToolState summary={summary} />;
}

export function ToolState({ summary }: { summary: ToolSummary }) {
  const words = t.addons.tools.states;
  const waits = summary.is === 'busy' || summary.is === 'checking';
  const tone = summary.is === 'on' || summary.is === 'connections' ? 'on' : summary.is === 'some' ? (summary.waiting ? 'wait' : 'on') : summary.is === 'signedOut' ? 'wait' : summary.is === 'failed' ? 'failed' : undefined;
  return (
    <span className="cp-tool__state" data-tone={tone}>
      {waits && <StartingIcon />}{summary.is === 'some' ? words.some(summary.on, summary.of) : summary.is === 'connections' ? words.connections(summary.count) : words[summary.is]}
    </span>
  );
}
