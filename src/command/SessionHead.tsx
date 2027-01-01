import { type ReactNode, useCallback, useRef, useState } from 'react';
import { browserId } from '../../shared/browser.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useDevServers } from '../state/dev-servers.ts';
import { shownUrl } from '../state/pip.ts';
import { type PanelView, useSessions } from '../state/sessions.ts';
import { tabsOf, useTerminals } from '../state/terminals.ts';
import { canQueue, queueStage } from '../state/worktrees.ts';
import { AgentFace, type Subagent } from './Feed.tsx';
import { AgentIcon, BranchIcon, CloseIcon, OverviewIcon, PlayIcon, TimerIcon } from './Icons.tsx';
import { queueBranch } from './MergeQueue.tsx';
import { type Tab, useToolTabs } from './useToolTabs.tsx';
import type { WorkView } from './SessionTabs.tsx';
import { useCan } from './useCan.ts';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';
import { useSessionDiff } from './useSessionDiff.ts';

function HeadMenu({ label, title, className = 'cp-head-button', button, onOpen, children }: { label: string; title: string; className?: string; button: ReactNode; onOpen?: () => void; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, card);
  return (
    <div ref={box} className="cp-head-menu">
      <Tooltip text={label}>
        <button type="button" className={className} aria-label={label} aria-expanded={open} aria-haspopup="dialog" onClick={() => { if (!open) onOpen?.(); setOpen(!open); }}>{button}</button>
      </Tooltip>
      {open && <div ref={card} className="cp-session-card" popover="manual" role="dialog" aria-label={title}>{children(close)}</div>}
    </div>
  );
}

function Row({ icon, label, detail, state, title, inHead, onClick }: { icon: ReactNode; label: string; detail?: ReactNode; state?: 'acts' | 'asks'; title?: string; inHead?: boolean; onClick: () => void }) {
  return (
    <button type="button" className="cp-session-card__row" data-in-head={inHead || undefined} title={title} onClick={onClick}>
      {icon}
      <span>{label}</span>
      {detail && <small data-state={state}>{detail}</small>}
    </button>
  );
}

export function AgentsButton({ agents, onAgent }: { agents: readonly Subagent[]; onAgent: (agentId: string) => void }) {
  if (!agents.length) return null;
  const words = t.session.feed;
  const working = agents.filter((each) => each.status === 'working');
  const listed = [...working, ...agents.filter((each) => each.status !== 'working').reverse()];
  return (
    <HeadMenu label={words.agentsTitle(working.length, agents.length)} title={words.agentsList} button={<><AgentIcon /><span>{working.length || agents.length}</span></>}>
      {(close) => <section>{listed.map((each) => <Row key={each.agentId} icon={<AgentFace agent={each} />} label={each.task || each.name} detail={words.subagentStatus[each.status]} state={each.status === 'working' ? 'acts' : undefined} onClick={() => { close(); onAgent(each.agentId); }} />)}</section>}
    </HeadMenu>
  );
}

export function GitButton({ sessionId, open, onToggle }: { sessionId: string; open: boolean; onToggle: () => void }) {
  const { files, added, removed } = useSessionDiff(sessionId);
  if (!files) return null;
  const label = open ? t.focus.gitClose : t.focus.gitOpen(files, added, removed);
  return (
    <Tooltip text={label}>
      <button type="button" className="cp-head-button" aria-label={label} aria-expanded={open} onClick={onToggle}>
        <BranchIcon />
        <b data-part="added">+{added}</b><b data-part="removed">−{removed}</b>
      </button>
    </Tooltip>
  );
}

/** The queue of merges in a session's menu: to take a place while it still works, its card being hidden then, or to leave it. */
export function QueueItem({ session, close }: { session: SessionInfo; close: () => void }) {
  const acts = useCan('branch', session);
  const words = t.branches.card.queue;
  const stage = queueStage(session);
  if (!acts || !session.worktree) return null;
  if (stage && stage !== 'landing') return <button type="button" role="menuitem" title={words.leaveTitle} onClick={() => { close(); useSessions.getState().send({ t: 'branch', sessionId: session.id, action: 'leaveQueue' }); }}><CloseIcon />{words.leave}</button>;
  if (!canQueue(session)) return null;
  return <button type="button" role="menuitem" title={words.actionTitle(session.worktree.base)} onClick={() => { close(); queueBranch(session); }}><TimerIcon />{words.action}</button>;
}

const shortAddress = (url: string) => url.replace(/^https?:\/\/(www\.)?/, '').replace(/\/$/, '');

function Commands({ sessionId, close }: { sessionId: string; close: () => void }) {
  const commands = useDevServers((s) => s.commands[sessionId]);
  const tabs = useTerminals((s) => s.tabs);
  if (!commands?.length) return null;
  const running = (name: string) => tabsOf(tabs, sessionId).some((tab) => tab.run === name && tab.exitCode === undefined);
  return (
    <section aria-label={t.focus.run}>
      <h4 className="cp-head-menu__title">{t.focus.run}</h4>
      {commands.map((command) => (
        <Row
          key={command.name} icon={<PlayIcon />} label={command.name} detail={running(command.name) ? t.focus.runs : command.command} state={running(command.name) ? 'acts' : undefined}
          title={command.command} onClick={() => { close(); useTerminals.getState().runCommand(sessionId, command); }}
        />
      ))}
    </section>
  );
}

export function ToolsButton({ sessionId, view, views, fresh = false, onOpen }: { sessionId: string; view: PanelView; views: readonly WorkView[]; fresh?: boolean; onOpen?: () => void }) {
  const { all, open } = useToolTabs(sessionId, views, view);
  const { files } = useSessionDiff(sessionId);
  const browsers = useSessions((s) => s.browsers);
  const address = (tab: Tab) => { const url = shownUrl(browsers[browserId(sessionId, tab.lane ?? 0)]); return url && url !== 'about:blank' ? shortAddress(url) : ''; };
  const detail = (tab: Tab) => tab.asks ? t.focus.cardAsks : tab.live ? t.focus.cardActs : tab.view === 'browser' ? address(tab) : tab.count || '';
  const tools = all.filter((tab) => (!tab.lane || tab.live || address(tab)));
  const asking = views.find((each) => each.asks), acting = views.find((each) => each.live);
  const session = useSessions((s) => s.sessions[sessionId]);
  const runs = useCan('projectCommands', session);
  const terminal = useTerminals((s) => s.available) || !!session?.machine;
  const opened = () => {
    onOpen?.();
    if (runs && terminal) useSessions.getState().send({ t: 'projectCommands', sessionId });
  };
  const news = asking ? `${asking.label}, ${t.focus.agentAsks}` : acting ? `${acting.label}, ${t.focus.agentHere}` : '';
  return (
    <HeadMenu label={[t.focus.tools, news].filter(Boolean).join(': ')} title={t.focus.tools} className="cp-icon-button cp-panel-button" onOpen={opened}
      button={<><OverviewIcon />{(news || fresh) && <i className="cp-panel-button__dot" data-asks={!!asking || undefined} />}</>}>
      {(close) => <><section>{tools.map((tab) => <Row key={tab.key} icon={tab.icon} label={tab.label} detail={detail(tab)} state={tab.asks ? 'asks' : tab.live ? 'acts' : undefined} inHead={tab.view === 'changes' && files > 0} onClick={() => { close(); open(tab); }} />)}</section>{runs && terminal && <Commands sessionId={sessionId} close={close} />}</>}
    </HeadMenu>
  );
}
