import { type ReactNode, type Ref, useState } from 'react';
import { addedAgent } from '../../shared/providers.ts';
import type { AccountInfo, WorkerCli } from '../../shared/protocol.ts';
import { agentRunner, type CatalogTool, chooseConnection, hideServer, NO_CONNECTION, connectedSummary, summaryOf, TOOL_CATEGORIES, type ToolRunner, type ToolSummary } from '../../shared/tools.ts';
import { language, t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { catalogAgent } from '../state/agent-catalog.ts';
import { agentName } from '../state/agent-name.ts';
import { accountsWith, githubState, isGithub, matchesTool, opensFor, shownLogo, type ShownTool, shownTools, toolName } from '../state/tools.ts';
import { AccountBadge, accountName, useReadyAgents } from './Accounts.tsx';
import { AgentBadge } from './AgentBadge.tsx';
import { Group, GroupAction } from './Group.tsx';
import { ToolsIcon, PlusIcon, StartingIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';
import { Tile } from './Tiles.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { ToolsMap } from './ToolsMap.tsx';
import { DescribeField } from './DescribeField.tsx';
import { Examples } from './Place.tsx';
import { SearchField } from './SearchField.tsx';
import type { Found } from './ServerDialog.tsx';
import { toolAsk } from '../state/tool-ask.ts';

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

const KINDS = ['all', 'code', 'team', 'product'] as const;
/** What each kind holds: what a team plans and writes with is one. */
const HELD: Record<(typeof KINDS)[number], readonly string[]> = { all: TOOL_CATEGORIES, code: ['code'], team: ['project', 'knowledge'], product: ['product'] };

export function ToolsTab({ query, search, onQuery, open, onOpen, onNext, onAdd }: { query: string; search: Ref<HTMLInputElement>; onQuery: (query: string) => void; open: string | null; onOpen: (key: string) => void; onNext: () => void; onAdd: (found?: Found) => void }) {
  const { state, installed, offered, accounts, runners, summary, live, serves } = useTools();
  const claude = useSessions((s) => s.claude?.found !== false);
  const logos = useSessions((s) => s.preferences.toolLogos);
  const [asked, setAsked] = useState('');
  const [only, setOnly] = useState<'all' | 'on'>('all');
  const [kind, setKind] = useState<(typeof KINDS)[number]>('all');
  const words = t.addons.tools;
  const wordsOf = (tool: CatalogTool) => [tool.name[language], tool.line[language], words.categories[tool.category]];
  const answers = (each: ShownTool) => ['on', 'some', 'connections', 'local'].includes(summary(each).is);
  const on = (each: ShownTool) => answers(each) && (live(each) || !turns(each));
  const mine = installed.filter((each) => (only === 'all' || on(each)) && matchesTool(query, each.tool ? [...wordsOf(each.tool), each.server?.name ?? '', ...(each.connected?.connections.map(({ label }) => label) ?? [])] : [toolName(each), words.own]));
  const preferences = useSessions((s) => s.preferences);
  const holder = (from: WorkerCli | 'claude') => (from !== 'claude' && !addedAgent(preferences, from) && catalogAgent(from)?.name) || agentName(from, preferences);
  const hidden = only === 'on' && mine.length > 0;
  const found = hidden ? [] : (state?.found ?? []).filter((each) => matchesTool(query, [each.name, holder(each.from)]));
  const matching = hidden ? [] : offered.filter((tool) => matchesTool(query, wordsOf(tool)));
  const others = matching.filter((tool) => query.trim() || HELD[kind].includes(tool.category));
  const ask = () => {
    if (!asked.trim()) return;
    const answer = toolAsk(asked, installed.filter((each) => !each.tool).map((each) => ({ key: each.key, name: toolName(each) })));
    if (answer.is === 'tool') onOpen(answer.key);
    else if (answer.is === 'server') onAdd(answer);
    else { setOnly('all'); onQuery(answer.query); }
    setAsked('');
  };
  return (
    <>
      <div className="cp-wish">
        <DescribeField value={asked} words={words.ask} onChange={setAsked} onSend={ask} />
        <Examples all={words.examples} onPick={setAsked} />
      </div>
      <ToolsMap tools={installed} offered={offered} runners={runners} live={live} serves={serves} onOpen={onOpen} onNext={onNext} />
      <section className="cp-mine" aria-label={words.installed}>
        <div className="cp-mine__bar">
          <SearchField ref={search} label={words.search} value={query} onChange={onQuery} />
          <div className="cp-segmented" role="radiogroup" aria-label={words.filter}>
            {(['all', 'on'] as const).map((each) => <button key={each} type="button" role="radio" aria-checked={only === each} onClick={() => setOnly(each)}>{words.filters[each]}</button>)}
          </div>
        </div>
        {only === 'on' && !mine.length && !query.trim() && <p className="cp-muted">{words.noneOn}</p>}
        {mine.length > 0 && (
          <ul className="cp-block">
            {mine.map((each) => (
              <ToolRow key={each.key} off={answers(each) && !on(each)} name={toolName(each)} line={each.tool?.line[language] ?? (isLocal(each) ? words.ownLocal : words.ownRemote)} logo={<ToolLogo logo={shownLogo(each, logos)} local={isLocal(each)} />} open={open === each.key} onOpen={() => onOpen(each.key)}>
                {answers(each) && turns(each)
                  ? <>
                    {!on(each) && <span className="cp-tile__state">{words.states.off}</span>}
                    {on(each) && summary(each).is === 'some' && <ToolState summary={summary(each)} />}
                    <Switch checked={on(each)} label={words.use(toolName(each))} onChange={(wanted) => turnTool(each, wanted, runners)} />
                  </>
                  : <State summary={summary(each)} github={isGithub(each.tool)} onAct={() => {
                    const { server, connected } = each;
                    if (connected?.connections.length === 1) connect(connected.connections[0].id, 'login');
                    else if (server && accounts.length < 2) signIn(server.name, accounts[0]?.id ?? '');
                    onOpen(each.key);
                  }} />}
              </ToolRow>
            ))}
          </ul>
        )}
      </section>
      {found.length > 0 && (
        <Group title={words.found} count={found.length} holds="plain">
          <ul className="cp-block">
            {found.map((each) => (
              <ToolRow key={each.name} name={each.name} line={words.foundIn(holder(each.from))} logo={<ToolLogo logo={each.tool ?? each.logo ?? null} local={each.kind === 'local'} />}>
                <button type="button" className="cp-button" aria-label={words.giveNamed(each.name)} onClick={() => useSessions.getState().send({ t: 'importServer', from: each.from, name: each.name })}>{words.give}</button>
              </ToolRow>
            ))}
          </ul>
        </Group>
      )}
      {matching.length > 0 && (
        <Group title={words.connectable} holds="tiles">
          {!query.trim() && (
            <GroupAction>
              <div className="cp-segmented" role="radiogroup" aria-label={words.kinds}>
                {KINDS.map((each) => <button key={each} type="button" role="radio" aria-checked={kind === each} onClick={() => setKind(each)}>{words.kind[each]}</button>)}
              </div>
            </GroupAction>
          )}
          {others.map((tool) => (
            <Tile key={tool.id} name={tool.name[language]} line={tool.line[language]} logo={<ToolLogo logo={tool.id} />} open={open === tool.id} onOpen={() => onOpen(tool.id)}>
              {state?.working.includes(tool.id)
                ? <span className="cp-tile__state" role="status"><StartingIcon />{words.states.installing}</span>
                : <button type="button" className="cp-icon-button cp-tile__add" disabled={!claude && !!tool.claudeOnly} aria-label={`${words.install} ${tool.name[language]}`} title={`${words.install} ${tool.name[language]}`} onClick={() => { installTool(tool); onOpen(tool.id); }}><PlusIcon /></button>}
            </Tile>
          ))}
        </Group>
      )}
      {query.trim() && !mine.length && !matching.length && !found.length && (
        <EmptyState icon={<ToolsIcon />} title={words.none(query.trim())} text={words.noneText}>
          <button type="button" className="cp-button" onClick={() => onAdd()}><PlusIcon />{t.addons.server.title}</button>
        </EmptyState>
      )}
    </>
  );
}

/** Whether who uses it can be turned on and off from here: a command of Claude Code's own is always there. */
const turns = ({ tool, server, connected }: ShownTool) => !!connected || isGithub(tool) || server?.kind === 'remote';

/** Gives a tool to every agent that may use it, or takes it from all of them: it stays signed in. */
function turnTool({ tool, server, connected }: ShownTool, on: boolean, runners: readonly Runner[]) {
  const { preferences, setPreferences, accounts } = useSessions.getState();
  if (connected) setPreferences({ toolUses: runners.reduce((uses, { id }) => chooseConnection(uses, id, connected.name, on ? null : NO_CONNECTION), preferences.toolUses ?? {}) });
  else if (server) setPreferences({ hiddenServers: accounts.reduce((hidden, { id }) => hideServer(hidden, id, server.name, !on), preferences.hiddenServers ?? {}) });
  else if (isGithub(tool)) setPreferences({ forges: { ...preferences.forges, github: on } });
}

/** A tool among those at hand: it opens whole, but for what is done from it at its right. */
function ToolRow({ name, line, logo, open, off, onOpen, children }: { name: string; off?: boolean; line: string; logo: ReactNode; open?: boolean; onOpen?: () => void; children?: ReactNode }) {
  return (
    <li className="cp-tool-row" data-open={open || undefined} data-off={off || undefined}>
      {onOpen && <button type="button" className="cp-tile__open" aria-expanded={open} aria-label={name} onClick={onOpen} />}
      {logo}
      <span className="cp-tile__text"><strong title={name}>{name}</strong><small>{line}</small></span>
      {children}
    </li>
  );
}

export const isLocal = ({ server, connected }: ShownTool) => server?.kind === 'local' || !!connected?.connections.some((each) => each.way === 'command');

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
    <span className="cp-tile__state" data-tone={tone}>
      {waits && <StartingIcon />}{summary.is === 'some' ? words.some(summary.on, summary.of) : summary.is === 'connections' ? words.connections(summary.count) : words[summary.is]}
    </span>
  );
}
