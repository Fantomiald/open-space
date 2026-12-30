import { memo, useMemo, useState, type ReactNode } from 'react';
import { t } from '../i18n/index.ts';
import { permissionTitle } from '../state/labels.ts';
import { formatClock, formatDuration } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { AgentIcon, ChevronDownIcon, CompactIcon, FailedIcon, FileTextIcon, GlobeIcon, McpIcon, NewFileIcon, PauseIcon, PeerIcon, PencilIcon, PlanIcon, QuestionIcon, ReadyIcon, RevealIcon, SearchIcon, SendIcon, StartingIcon, TerminalIcon, ToolIcon } from './Icons.tsx';
import type { Viewed } from './Viewer.tsx';
import { Prose } from './Prose.tsx';
import { ElementCard } from './ElementCard.tsx';
import { apart } from '../state/elements.ts';
import { fileUrl } from '../state/machines.ts';
import { MessageButtons, type ThreadMessages, TurnButtons } from './MessageLayer.tsx';
import { lastTurnOf } from '../state/message-points.ts';
import { ForkedLine, RewoundLine } from './RewindDialog.tsx';
import { ActionBlock } from './ActionBlock.tsx';
import { DiffBlock } from './DiffBlock.tsx';
import { actionName, currentTurn, threadOf, turnPhase, turnWord, type Feed as FeedData, type FeedItem, type ThreadEntry, type ToolRun } from '../state/feed.ts';
import { canNow } from './useCan.ts';
import { useSessions } from '../state/sessions.ts';
import { entryMessage, messageMark } from '../state/thread-message.ts';
import { BranchCardView, BranchNewsItem } from './BranchCard.tsx';
import { FeedSkeleton } from './Skeleton.tsx';
import { PictureGallery, SentPictures } from './Pictures.tsx';
import { ResultCard } from './ResultCard.tsx';
import { PageCard, SentFiles, UserFiles } from './ThreadFiles.tsx';
import { useTabbed } from './OpenTabs.tsx';
import { ThreadScroller } from './ThreadScroller.tsx';
import { AgentMark } from './AgentMark.tsx';

export type Subagent = FeedItem & { kind: 'subagent' };

export function AgentFace({ agent }: { agent: Subagent }) {
  return (
    <span className="cp-agent-face" data-status={agent.status}>
      <AgentMark name={agent.name} about={[agent.task]} size="xs" />
    </span>
  );
}

export function AgentTitle({ agent }: { agent: Subagent }) {
  if (!agent.task) return <span className="cp-feed__agent-name" data-alone="true" title={agent.name}>{agent.name}</span>;
  return <><span className="cp-feed__agent-name">{agent.name}</span><span className="cp-feed__agent-task">{agent.task}</span></>;
}

const ACTION_ICONS: Record<string, () => ReactNode> = {
  Read: FileTextIcon, Edit: PencilIcon, MultiEdit: PencilIcon, NotebookEdit: PencilIcon, Write: NewFileIcon, Bash: TerminalIcon, Grep: SearchIcon, Glob: RevealIcon,
  WebFetch: GlobeIcon, WebSearch: GlobeIcon, TodoWrite: PlanIcon, Task: AgentIcon, Agent: AgentIcon,
};

function actionResult(call: FeedItem & { kind: 'tool' }): ReactNode {
  const words = t.session.feed;
  if (call.ok === false) return <span className="cp-act__failed">{words.failed}</span>;
  if (call.ok === null) return null;
  if (call.diff) return <><span className="cp-act__added">+{call.diff.added}</span>{call.diff.removed > 0 && <span className="cp-act__removed">−{call.diff.removed}</span>}</>;
  if (call.output?.read) return words.lines(call.output.total);
  if ((call.tool === 'Grep' || call.tool === 'Glob') && call.output) return words.results(call.output.total);
  return null;
}

function ActionLine({ call }: { call: FeedItem & { kind: 'tool' } }) {
  const mcp = call.tool.startsWith('mcp__');
  const Shape = ACTION_ICONS[call.tool] ?? (mcp ? McpIcon : ToolIcon);
  const verb = actionVerb(call);
  const status = call.ok === null ? 'running' : call.ok ? 'done' : 'failed';
  return (
    <li className="cp-act" data-status={status}>
      <span className="cp-act__icon">{status === 'running' ? <StartingIcon /> : status === 'failed' ? <FailedIcon /> : <Shape />}</span>
      <span className="cp-act__verb">{verb}</span>
      {call.detail && <code className="cp-act__target">{call.detail}</code>}
      <span className="cp-act__result">{actionResult(call)}</span>
    </li>
  );
}

function actionVerb(call: FeedItem & { kind: 'tool' }): string {
  const verbs = t.session.feed.verbs;
  return call.tool === 'Write' && call.diff?.created ? verbs.created : verbs[call.tool] ?? actionName(call.tool);
}

function verbSummary(calls: readonly (FeedItem & { kind: 'tool' })[]): string {
  const counts = new Map<string, number>();
  for (const call of calls) counts.set(actionVerb(call), (counts.get(actionVerb(call)) ?? 0) + 1);
  return [...counts].sort((a, b) => b[1] - a[1]).map(([verb, count]) => (count > 1 ? `${verb} ×${count}` : verb)).join(', ');
}

function Tools({ run }: { run: ToolRun }) {
  const [open, setOpen] = useState(false);
  const words = t.session.feed;
  const only = run.tools.length === 1 ? run.tools[0] : undefined;
  if (only) return <li className="cp-feed__item" data-kind="tools"><ul className="cp-acts"><ActionLine call={only} /></ul></li>;
  const running = run.tools.findLast((tool) => tool.ok === null);
  const failed = run.tools.filter((tool) => tool.ok === false).length;
  const status = running ? 'running' : failed ? 'failed' : 'done';
  return (
    <li className="cp-feed__item" data-kind="tools">
      <button type="button" className="cp-act cp-act__run" data-status={status} aria-expanded={open} onClick={() => setOpen(!open)}>
        <span className="cp-act__icon">{running ? <StartingIcon /> : failed ? <FailedIcon /> : <ToolIcon />}</span>
        <span className="cp-act__verb">{words.actions(run.tools.length)}</span>
        {running
          ? <><span className="cp-act__summary">{actionVerb(running)}</span>{running.detail && <code className="cp-act__target">{running.detail}</code>}</>
          : <span className="cp-act__summary">{verbSummary(run.tools)}</span>}
        <span className="cp-act__result">{failed > 0 && <span className="cp-act__failed">{words.failures(failed)}</span>}<ChevronDownIcon /></span>
      </button>
      {open && <ul className="cp-acts cp-acts--open">{run.tools.map((tool) => <ActionLine key={tool.id} call={tool} />)}</ul>}
    </li>
  );
}

/** The time a message was written, when the settings show it (Preferences.timestamps). */
function Stamp({ at }: { at: number }) {
  const shown = useSessions((s) => s.preferences.timestamps);
  return shown ? <time className="cp-feed__time" dateTime={new Date(at).toISOString()}>{formatClock(at)}</time> : null;
}

/** One entry of the thread. Memoised: it follows the time format itself, which `formatClock` reads outside React. */
const Item = memo(function Item({ item, sessionId, speaker, last, openAgent, onView }: { item: ThreadEntry; sessionId: string; last: boolean; speaker: string; openAgent: (agentId: string) => void; onView: (image: Viewed) => void }) {
  useSessions((s) => s.preferences.timeFormat);
  const turnDuration = useSessions((s) => s.preferences.turnDuration);
  const mark = messageMark(entryMessage(item, speaker));
  switch (item.kind) {
    case 'tools':
      return <Tools run={item} />;
    case 'diff':
      return item.call.diff ? <DiffBlock diff={item.call.diff} /> : null;
    case 'action':
      return <ActionBlock call={item.call} sessionId={sessionId} onView={onView} />;
    case 'user': {
      const { elements, words } = apart(item.text);
      const others = item.images.filter((_, at) => !elements.some(({ picture }) => picture === at));
      return (
        <li className="cp-feed__item" data-kind="user" {...mark}>
          <span className="cp-feed__who">{t.session.feed.you}<Stamp at={item.at} /></span>
          <UserFiles images={others} files={item.files} sessionId={sessionId} onView={onView} />
          <MessageButtons id={item.id} />
          {elements.length > 0
            ? (
              <div className="cp-feed__text">
                <ul className="cp-quotes" aria-label={t.session.message.element}>
                  {elements.map(({ label, picture }) => {
                    const name = picture === undefined ? undefined : item.images[picture];
                    return <ElementCard key={`${label} ${name}`} label={label} src={name && fileUrl(sessionId, `/attachments/${name}`)} onView={onView} />;
                  })}
                </ul>
                {words && <Prose className="" text={words} paths />}
              </div>
            )
            : words && <Prose className="cp-feed__text" text={words} paths />}
        </li>
      );
    }
    case 'assistant':
      return (
        <li className="cp-feed__item" data-kind="assistant" data-named={item.author ? 'true' : undefined} {...mark}>
          <span className="cp-feed__who">{item.author ?? speaker}<Stamp at={item.at} /></span>
          <Prose className="cp-feed__text" text={item.text} />
        </li>
      );
    case 'rewound':
      return <RewoundLine sessionId={sessionId} id={item.id} exchanges={item.exchanges} files={item.files} />;
    case 'forked':
      return <ForkedLine sessionId={sessionId} from={item.from} name={item.name} />;
    case 'pictures':
      return <PictureGallery runs={item.runs} sessionId={sessionId} openAgent={openAgent} onView={onView} />;
    case 'subagent':
      return <SubagentLine item={item} openAgent={openAgent} />;
    case 'permission':
      return (
        <li className="cp-feed__item" data-kind="permission" data-status={item.status}>
          <div className="cp-act" data-status={item.status === 'pending' ? 'asking' : 'done'}>
            <span className="cp-act__icon">{item.question ? <QuestionIcon /> : <TerminalIcon />}</span>
            <span className="cp-act__verb">{item.author ? `${item.author} · ` : ''}{item.question ? t.session.feed.question : permissionTitle(item.tool)}</span>
            {item.detail && <code className="cp-act__target">{item.detail}</code>}
            <span className="cp-act__result cp-feed__flag">{(item.question ? t.session.feed.questionStatus : t.session.feed.permissionStatus)[item.status]}</span>
          </div>
          {item.reason && <p className="cp-feed__reason">{item.reason}</p>}
        </li>
      );
    case 'peer':
      return <PeerMessage item={item} speaker={speaker} mark={mark} />;
    case 'turn':
      if (!item.ok && !item.stopped) return <li className="cp-feed__item" data-kind="turn" data-failed><FailedIcon />{turnLine(item)}<TurnButtons turnId={item.id} sessionId={sessionId} last={last} /></li>;
      return <li className="cp-feed__item" data-kind="turn" data-quiet={!turnDuration || undefined}>{turnDuration && turnLine(item)}<TurnButtons turnId={item.id} sessionId={sessionId} last={last} /></li>;
    case 'notice':
      return <li className="cp-feed__item" data-kind="notice">{item.text}</li>;
    case 'branch':
      return <BranchNewsItem item={item} sessionId={sessionId} />;
    case 'files':
      if (item.generated) return <li className="cp-feed__item" data-kind="files" data-generated="true" {...mark}><SentPictures files={item.files} generated={item.generated} sessionId={sessionId} onView={onView} /></li>;
      if (item.result) return <li className="cp-feed__item" data-kind="result" {...mark}><ResultCard files={item.files} result={item.result} version={item.version} replaced={item.replaced} sessionId={sessionId} onView={onView} /></li>;
      return (
        <li className="cp-feed__item" data-kind="files" data-named={item.author ? 'true' : undefined} {...mark}>
          <span className="cp-feed__who">{item.author ?? speaker}</span>
          {item.caption && <p className="cp-feed__caption">{item.caption}</p>}
          <SentFiles files={item.files} caption={item.caption} sessionId={sessionId} onView={onView} />
        </li>
      );
    case 'artifact':
      return (
        <li className="cp-feed__item" data-kind="artifact" data-named={item.author ? 'true' : undefined} {...mark}>
          <span className="cp-feed__who">{item.author ?? speaker}</span>
          <PageCard page={item} sessionId={sessionId} onView={onView} />
        </li>
      );
    case 'shell': {
      const words = t.session.feed.shell;
      const status = !item.done ? words.running : item.code === null ? (item.byUser ? words.stoppedByUser : words.stopped) : item.code === 0 ? formatDuration(item.ms) : words.exit(item.code);
      return (
        <li className="cp-feed__item" data-kind="shell" data-status={!item.done ? 'running' : item.code === 0 ? 'ok' : 'failed'}>
          <p className="cp-shell__command">
            <span className="cp-shell__prompt" aria-hidden="true">!</span><code>{item.command}</code><span className="cp-shell__status">{status}</span>
            {!item.done && canNow('stopShell') && (
              <button type="button" className="cp-icon-button cp-shell__stop" aria-label={words.stop} title={words.stop} onClick={() => useSessions.getState().send({ t: 'stopShell', sessionId, shellId: item.shellId })}><PauseIcon /></button>
            )}
          </p>
          {item.done && <pre className="cp-shell__output">{item.output || words.empty}</pre>}
          {item.done && <p className="cp-shell__note">{words.note}</p>}
        </li>
      );
    }
  }
});

function SubagentLine({ item, openAgent }: { item: Subagent; openAgent: (agentId: string) => void }) {
  const now = useNow(item.status === 'working' ? 1000 : 60_000);
  return (
    <li className="cp-feed__item" data-kind="subagent" data-status={item.status}>
      <div className="cp-act" data-status={item.status === 'working' ? 'running' : item.status === 'done' ? 'done' : 'failed'}>
        <span className="cp-act__icon">{item.status === 'working' ? <StartingIcon /> : item.status === 'done' ? <ReadyIcon /> : <FailedIcon />}</span>
        <button type="button" className="cp-feed__agent" onClick={() => openAgent(item.agentId)}>
          <AgentFace agent={item} />
          <AgentTitle agent={item} />
        </button>
        <span className="cp-act__result">{item.status === 'working' ? formatDuration(now - item.at) : t.session.feed.subagentStatus[item.status]}</span>
      </div>
      {item.report && (
        <details className="cp-fold">
          <summary className="cp-fold__summary">{t.session.feed.report}</summary>
          <Prose className="cp-feed__text" text={item.report} />
        </details>
      )}
    </li>
  );
}

function PeerMessage({ item, speaker, mark }: { item: FeedItem & { kind: 'peer' }; speaker: string; mark: ReturnType<typeof messageMark> }) {
  // a sub-agent telling how far it got: folded, the user unfolds it if they want to read it
  if (item.subagent) {
    return (
      <li className="cp-feed__item" data-kind="peer" data-subagent="true" {...mark}>
        <details className="cp-fold">
          <summary className="cp-fold__summary"><span className="cp-fold__label">{t.session.feed.subagentMessage(item.subagent.name)}</span><span className="cp-fold__preview">{item.text.split('\n')[0]}</span></summary>
          <Prose className="cp-feed__text" text={item.text} />
        </details>
      </li>
    );
  }
  return (
    <li className="cp-feed__item" data-kind="peer" {...mark}>
      <span className="cp-feed__peer">
        <PeerIcon />
        {item.from}<SendIcon /><span className="cp-feed__peer-to">{speaker}</span>
      </span>
      <Prose className="cp-feed__text" text={item.text} />
    </li>
  );
}

const SHOWN_AT_ONCE = 300;

/** What the pill counts as new while the user reads higher up: what was said or asked, not the tool calls. */
const UNREAD_KINDS: ReadonlySet<ThreadEntry['kind']> = new Set(['assistant', 'peer', 'permission', 'subagent', 'pictures', 'notice', 'files', 'artifact', 'branch']);
const isNews = (entry: ThreadEntry) => UNREAD_KINDS.has(entry.kind);
const isMine = (entry: ThreadEntry) => entry.kind === 'user';

/** "Brewed for 10 s · done 22:53": how long the turn took and when it ended, like Claude Code's own line. */
function turnLine(item: FeedItem & { kind: 'turn' }) {
  const words = t.session.feed;
  const duration = formatDuration(item.ms);
  const time = formatClock(item.at);
  if (item.stopped) return words.turnStopped(duration, time);
  return item.ok ? words.turnDone(turnWord(item.startId, words.turnWords).done, duration, time) : words.turnFailed(duration, time);
}

/** The end of a working session's thread: its word of the turn, how long it has been at it, and what it is doing. */
function Working({ items, speaker, sessionId }: { items: readonly FeedItem[]; speaker: string; sessionId: string }) {
  const now = useNow(1000);
  const words = t.session.feed;
  const compacting = useSessions((s) => s.sessions[sessionId]?.compacting);
  const busySince = useSessions((s) => s.sessions[sessionId]?.busySince);
  if (compacting) {
    return (
      <li className="cp-feed__item" data-kind="typing">
        <span className="cp-feed__who">{speaker}</span>
        <span className="cp-feed__compacting"><CompactIcon />{words.compacting[compacting]}</span>
      </li>
    );
  }
  const turn = currentTurn(items, busySince);
  const phase = turnPhase(items);
  const doing = phase === 'thinking' ? words.phases.thinking : phase.tool;
  return (
    <li className="cp-feed__item" data-kind="typing">
      <span className="cp-feed__who">{speaker}</span>
      <span className="cp-feed__working">
        <span className="cp-feed__spinner" role="img" aria-label={words.thinking(speaker)}><StartingIcon /></span>
        {turn && <span className="cp-feed__working-text">{words.working(turnWord(turn.startId, words.turnWords).doing, formatDuration(now - turn.at), doing)}</span>}
      </span>
    </li>
  );
}

/**
 * The thread: the conversation (the user, the session's own agent, every question and permission, one line per
 * sub-agent), or one sub-agent's, with what it said and did (picked in SessionHead). It sticks to the bottom while the user has not
 * scrolled up.
 */
/**
 * `working`: the session is at it, so its thread ends on a typing indicator until something arrives. `drafts`: the
 * messages still being written, by who writes them ("chef" or a sub-agent id), shown as they grow.
 */
export function Feed({ feed, sessionId, loading, speaker, working, drafts, agent, setAgent }: {
  feed: FeedData; sessionId: string; loading: boolean; speaker: string; working: boolean; drafts: Readonly<Record<string, string>>;
  agent: string | null; setAgent: (agentId: string | null) => void;
}) {
  const inTabs = useTabbed();
  // a picture, a page, a video or a text of the thread opened in large
  const [viewing, setViewing] = useState<Viewed | null>(null);
  const agents = useMemo(() => feed.items.filter((item): item is Subagent => item.kind === 'subagent'), [feed.items]);
  const shownAgent = agents.find((candidate) => candidate.agentId === agent);
  const detailed = useSessions((s) => s.preferences.detailedActions);
  const entries = useMemo(() => threadOf(feed.items, shownAgent ? shownAgent.agentId : null, detailed), [feed.items, shownAgent, detailed]);
  const searching = useSessions((s) => s.searchOpen && s.selectedId === sessionId);
  const [limit, setLimit] = useState(SHOWN_AT_ONCE);
  const log = useSessions((s) => s.earlier[sessionId]);
  const firstSeq = useSessions((s) => s.logs[sessionId]?.[0]?.seq ?? 1);
  const loadEarlier = useSessions((s) => s.loadEarlier);
  const hidesSome = !searching && entries.length > limit;
  const earlier = !loading && (hidesSome || (firstSeq > 1 && !log?.none)) ? {
    loading: log?.loading ?? false,
    load: () => { setLimit((shown) => Math.max(shown, Math.min(shown, entries.length) + SHOWN_AT_ONCE)); if (!hidesSome) loadEarlier(sessionId); },
  } : undefined;
  const added = log ? entries.findIndex((entry) => entry.id >= log.from) : 0;
  const draft = drafts[shownAgent ? shownAgent.agentId : 'chef'];
  const session = useSessions((s) => s.sessions[sessionId]);
  const messages = useMemo<ThreadMessages>(() => {
    const known = new Map(entries.map((entry) => [entry.id, entry]));
    return {
      field: sessionId, source: speaker, ...(shownAgent ? {} : { session, items: feed.items }),
      messageOf: (id) => { const entry = known.get(id); return entry ? entryMessage(entry, speaker) : null; },
    };
  }, [entries, sessionId, speaker, shownAgent, session, feed.items]);
  const lastTurn = shownAgent ? null : lastTurnOf(feed.items);
  const empty = loading ? <FeedSkeleton label={t.session.feed.loading} /> : entries.length === 0 && !shownAgent && <p className="cp-muted">{t.session.feed.empty}</p>;
  return (
    <ThreadScroller earlier={earlier} entries={entries} dropped={-Math.max(0, added)} isNews={isNews} isMine={isMine} memory={inTabs ? sessionId : undefined} thread={agent} tail={working} searching={searching} label={t.session.feed.region} empty={empty} viewing={viewing} onView={setViewing} messages={messages}>
      {shownAgent && (shownAgent.prompt || shownAgent.task).trim() && (
        <li className="cp-feed__item" data-kind="brief"><span className="cp-feed__who">{t.session.feed.mission}</span><p>{shownAgent.prompt || shownAgent.task}</p></li>
      )}
      {(searching ? entries : entries.slice(-limit)).map((item) => <Item key={item.id} item={item} sessionId={sessionId} speaker={speaker} last={item.id === lastTurn} openAgent={setAgent} onView={setViewing} />)}
      {draft ? (
        <li className="cp-feed__item" data-kind="assistant" data-draft="true">
          <span className="cp-feed__who">{shownAgent ? shownAgent.name : speaker}</span>
          <Prose className="cp-feed__text" text={draft} />
        </li>
      ) : working && !shownAgent && <Working items={feed.items} speaker={speaker} sessionId={sessionId} />}
      {!shownAgent && !draft && <BranchCardView sessionId={sessionId} />}
      {shownAgent?.report && (
        <li className="cp-feed__item" data-kind="assistant" data-named="true">
          <span className="cp-feed__who">{t.session.feed.report}</span>
          <Prose className="cp-feed__text" text={shownAgent.report} />
        </li>
      )}
    </ThreadScroller>
  );
}
