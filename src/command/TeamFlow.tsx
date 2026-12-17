import { BaseEdge, type Connection, type Edge, type FinalConnectionState, type EdgeChangeset, type EdgeProps, EdgeLabelRenderer, getBezierPath, Handle, type Node, type NodeChangeset, type NodeProps, Panel, Position, ReactFlow, useReactFlow, useUpdateNodeInternals } from '@xyflow/react';
import { type CSSProperties, createContext, type RefObject, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import type { LibraryAgent } from '../../shared/agents.ts';
import { DEFAULT_KO, DEFAULT_TEAM, FINISHES, heldByKo, isDownstream, KO_POLICIES, koPolicyOf, koStarts, LATE_ACTIONS, LEAD, PULL_REQUEST_EVENTS, WAIT_KINDS, type PullRequestEvent, type Team, type TeamInput, type TeamMember, type TeamRun, type TeamRunMember, type TeamWait } from '../../shared/teams.ts';
import { NO_RESTRICT, type TriggerRestrict } from '../../shared/triggers.ts';
import { runsClaude } from '../../shared/api-accounts.ts';
import { MAIN_ACCOUNT } from '../../shared/protocol.ts';
import { AccountMenu, keyModels } from './Accounts.tsx';
import { LinesField } from './AutomataDialog.tsx';
import { t } from '../i18n/index.ts';
import { models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { type Bounds, FLOW_ADD, FLOW_START, fitZoom, RUN_ZOOM, runViewport, START_DROP, spotsBounds, uprightSpots, flowSpots, lastSentence, memberSpan, freeName, linkAfter, newMember, placeMember, withoutMember, addAfter, insertBetween, withWait, newWait, linkKo, unlinkKo, PAUSE_PREFIX } from '../state/teams.ts';
import { agentOf, blankAgent, freeAgentName } from '../state/agents.ts';
import { chibiHead } from '../room/chibi.ts';
import { AlertIcon, CheckIcon, ClockIcon, CloseIcon, CrewIcon, DuplicateIcon, FailedIcon, HandIcon, LeadIcon, LockIcon, MaximizeIcon, MergeIcon, MinusIcon, NextIcon, PauseIcon, PlayIcon, PlusIcon, RedoIcon, RemoveIcon, SearchIcon, ReadyIcon, StartingIcon, TurnLeftIcon, UndoIcon } from './Icons.tsx';
import { useNow } from '../lib/useNow.ts';
import { formatDuration, since } from '../lib/format.ts';
import { shortcut } from '../lib/platform.ts';
import { useDismiss } from './useDismiss.ts';

interface Flow {
  draft: TeamInput;
  change: (next: TeamInput) => void;
  face: (name: string, agent?: string) => string;
  manages: boolean;
  open: string | null;
  setOpen: (id: string | null) => void;
  onAgent: (id: string) => void;
  history: { undo: () => void; redo: () => void; canUndo: boolean; canRedo: boolean };
  run?: TeamRun | null;
  onOpen?: (id: string) => void;
}

interface FlowState extends Flow {
  vertical: boolean;
  frame: { bounds: Bounds; size: { width: number; height: number } } | null;
  picking: boolean;
  setPicking: (next: boolean | ((current: boolean) => boolean)) => void;
  adding: AddAt | null;
  setAdding: (next: AddAt | null) => void;
  hovered: string | null;
  setHovered: (id: string | null) => void;
}

interface AddAt { x: number; y: number; from?: string; to?: string }

const FlowContext = createContext<FlowState | null>(null);
const useFlow = () => useContext(FlowContext)!;

const FIT_PADDING = { top: 32, right: 32, bottom: 64, left: 32 };
const HANDLE_SETTLE_MS = 200;
const EDGE_LEAVE_MS = 160;
const MENU_MARGIN = 8;

const nodeTypes = { agent: AgentNode, lead: LeadNode, start: StartNode, add: AddNode };
const edgeTypes = { link: LinkEdge };

export function TeamFlow(props: Flow) {
  const { draft, change, manages, run } = props;
  const words = t.teams.flow;
  const canvas = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  useEffect(() => {
    const element = canvas.current;
    if (!element || !run) return;
    const observer = new ResizeObserver(([entry]) => { if (entry.contentRect.width > 0 && entry.contentRect.height > 0) setSize({ width: entry.contentRect.width, height: entry.contentRect.height }); });
    observer.observe(element);
    return () => observer.disconnect();
  }, [run]);
  const layout = useMemo(() => {
    const flat = flowSpots(draft);
    const start = flat.get(FLOW_START)!;
    const level = run ? new Map(flat).set(FLOW_START, { ...start, y: start.y - START_DROP }) : flat;
    if (!run || !size || fitZoom(spotsBounds(level), size) >= RUN_ZOOM.least) return { upright: false, spots: level };
    return { upright: true, spots: uprightSpots(draft) };
  }, [draft, run, size]);
  const upright = layout.upright;
  const frame = useMemo(() => (run && size ? { bounds: spotsBounds(layout.spots), size } : null), [run, size, layout]);
  const built = useMemo(() => {
    const spots = layout.spots;
    return [
      { id: FLOW_START, type: 'start', position: spots.get(FLOW_START)!, data: {}, draggable: manages, deletable: false, selectable: false },
      { id: LEAD, type: 'lead', position: spots.get(LEAD)!, data: {}, deletable: false, draggable: manages },
      ...draft.members.map((member) => ({ id: member.id, type: 'agent', position: spots.get(member.id)!, data: {}, deletable: manages, draggable: manages, zIndex: run?.members.some((each) => each.memberId === member.id && each.verdict === 'ko') ? 5 : 0 })),
      ...(manages && draft.members.length === 0 ? [{ id: FLOW_ADD, type: 'add', position: spots.get(FLOW_ADD)!, data: {}, draggable: false, deletable: false, selectable: false }] : []),
    ] satisfies Node[];
  }, [draft, manages, run, layout]);
  const [nodes, setNodes] = useState<Node[]>(built);
  useEffect(() => {
    setNodes((previous) => built.map((node) => {
      const old = previous.find((each) => each.id === node.id);
      return old ? { ...old, ...node, position: old.dragging ? old.position : node.position, selected: old.selected } : node;
    }));
  }, [built]);

  const [picked, setPicked] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const [adding, setAdding] = useState<AddAt | null>(null);
  const [hovered, hover] = useState<string | null>(null);
  const leaving = useRef(0);
  const setHovered = (id: string | null) => {
    clearTimeout(leaving.current);
    if (id) hover(id); else leaving.current = window.setTimeout(() => hover(null), EDGE_LEAVE_MS);
  };
  const keys = useRef({ props, picking, picked, nodes });
  keys.current = { props, picking, picked, nodes };
  useEffect(() => {
    if (!manages) return;
    const onKey = (event: KeyboardEvent) => {
      const section = canvas.current?.closest('.cp-flow');
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (!section || event.isComposing || (target?.closest('dialog') && !target.closest('dialog')?.contains(section))) return;
      const { props: flow, picking: menuOpen, picked: edge, nodes: shown } = keys.current;
      const typing = isTyping(target);
      const done = () => { event.preventDefault(); event.stopPropagation(); };
      const mod = event.metaKey || event.ctrlKey;
      if (mod && !event.altKey && !typing) {
        const key = event.key.toLowerCase();
        if (key === 'z' && !event.shiftKey) { done(); flow.history.undo(); return; }
        if ((key === 'z' && event.shiftKey) || key === 'y') { done(); flow.history.redo(); return; }
        if (key === 'd' && flow.open && flow.open !== LEAD) {
          const source = flow.draft.members.find((each) => each.id === flow.open);
          if (!source) return;
          done();
          const { team, id } = duplicated(flow.draft, source);
          flow.change(team);
          flow.setOpen(id);
        }
        return;
      }
      if (event.key !== 'Escape') return;
      if (typing) {
        if (target && section.contains(target)) { done(); target.blur(); }
        return;
      }
      if (menuOpen) { done(); setPicking(false); return; }
      if (flow.open?.startsWith(PAUSE_PREFIX)) { done(); flow.setOpen(null); return; }
      if (edge) { done(); setPicked(null); return; }
      if (flow.open) { done(); flow.setOpen(null); return; }
      if (shown.some((node) => node.selected)) { done(); setNodes((current) => current.map((node) => (node.selected ? { ...node, selected: false } : node))); }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [manages]);
  const edges = useMemo<Edge[]>(() => (manages && draft.members.length === 0 ? [{ id: `${FLOW_START}>${FLOW_ADD}`, source: FLOW_START, target: FLOW_ADD, type: 'link', deletable: false, selectable: false, data: { start: true } }] : draft.members.flatMap((member) => {
    const from = member.after.length ? member.after : koStarts(draft.members, member).length ? [] : [FLOW_START];
    const ok = from.map((source) => {
      const id = `${source}>${member.id}`;
      return { id, source, ...(source === FLOW_START ? {} : { sourceHandle: 'ok' }), target: member.id, type: 'link', selected: picked === id, deletable: manages && source !== FLOW_START, selectable: manages && source !== FLOW_START, animated: stepIn(run, member.id) === 'started', data: { start: source === FLOW_START, ko: !!run && heldByKo(run.crew ?? draft, run.members, member.id).includes(source), gate: gateOnLink(draft.members, member) ? member.id : undefined } };
    });
    const ko = (member.afterKo ?? []).filter((source) => !isDownstream(draft.members, member.id, source)).map((source) => {
      const id = `${KO_EDGE}${source}>${member.id}`;
      return { id, source, sourceHandle: 'ko', target: member.id, type: 'link', selected: picked === id, deletable: manages, selectable: manages, data: { route: true } };
    });
    return [...ok, ...ko];
  })), [draft, picked, manages, run]);

  const onNodesChange = (changes: NodeChangeset<Node>) => {
    const removed = changes.getByType('remove').map((each) => each.id).filter((id) => id !== LEAD && id !== FLOW_START);
    for (const each of changes.getByType('remove')) changes.remove(each);
    if (removed.length) change(removed.reduce(withoutMember, draft));
    setNodes((current) => changes.applyTo(current));
  };
  const onEdgesChange = (changes: EdgeChangeset<Edge>) => {
    for (const each of changes.getByType('select')) setPicked(each.selected ? each.id : null);
    const removed = changes.getByType('remove').map((each) => each.id);
    if (removed.length) change(unlink(draft, removed));
  };
  const linked = (connection: Connection | Edge) => (connection.sourceHandle === 'ko' ? linkKo(draft, connection.source, connection.target) : linkAfter(draft, connection.source, connection.target));
  const connect = (connection: Connection) => {
    const next = linked(connection);
    if (next) change(next);
  };

  return (
    <FlowContext.Provider value={{ ...props, vertical: upright, frame, picking, setPicking, adding, setAdding, hovered, setHovered }}>
      <section className="cp-flow" aria-label={words.label} data-run={run ? true : undefined} data-vertical={upright || undefined}>
        <div className="cp-flow__canvas" ref={canvas} onKeyDown={(event) => {
          const id = event.key === 'Enter' && event.target instanceof HTMLElement ? event.target.closest<HTMLElement>('.react-flow__node')?.dataset.id : undefined;
          if (manages && id && id !== FLOW_START) props.setOpen(id);
        }}>
          <ReactFlow
            nodes={nodes} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes}
            onNodesChange={onNodesChange} onEdgesChange={onEdgesChange} onConnect={connect}
            isValidConnection={(connection) => linked(connection) !== null}
            onNodeDragStop={(_, node) => change(placeMember(draft, node.id, { x: Math.round(node.position.x), y: Math.round(node.position.y) }))}
            nodesConnectable={manages} deleteKeyCode={manages ? ['Backspace', 'Delete'] : null} snapToGrid snapGrid={[20, 20]}
            fitView fitViewOptions={{ padding: FIT_PADDING, maxZoom: 1 }} minZoom={0.3} maxZoom={1.5} panOnScroll zoomOnScroll={false} zoomOnPinch zoomOnDoubleClick={false}
            proOptions={{ hideAttribution: true }} connectionRadius={28}
            onConnectEnd={(event, state) => dropped(canvas.current, event, state)}
            onNodeClick={(_, node) => { if (node.id === FLOW_START) return; if (run) props.onOpen?.(node.id); else if (manages) props.setOpen(node.id); }}
            onPaneClick={() => props.setOpen(null)}
            onPaneContextMenu={(event) => { if (!manages) return; event.preventDefault(); setAdding({ x: event.clientX, y: event.clientY }); }}
            onEdgeMouseEnter={(_, edge) => { if (manages) setHovered(edge.id); }}
            onEdgeMouseLeave={() => setHovered(null)}
          >
            <FlowTools canvas={canvas} />
            {manages && <PlacedMenu canvas={canvas} />}
            {run && <RunPanel run={run} draft={draft} />}
          </ReactFlow>
        </div>
        {manages && <Inspector />}
      </section>
    </FlowContext.Provider>
  );
}

const KO_EDGE = 'ko:';
const WAIT_ICONS = { you: HandIcon, pullRequest: MergeIcon, delay: ClockIcon, lead: LeadIcon } satisfies Record<TeamWait['kind'], () => React.JSX.Element>;

export function waitName(wait: TeamWait): string {
  const words = t.teams.flow;
  if (wait.label) return wait.label;
  if (wait.kind === 'pullRequest') return wait.all ? words.prAllName(words.prEvents[wait.event]) : words.prName(words.prEvents[wait.event]);
  if (wait.kind === 'delay') return words.delayName(wait.minutes);
  return words.waitKinds[wait.kind];
}

const labelled = (wait: TeamWait, label: string): TeamWait => {
  const next: TeamWait = { ...wait, label };
  if (!label) delete next.label;
  return next;
};

const NOOP = () => {};
const FROZEN = { undo: NOOP, redo: NOOP, canUndo: false, canRedo: false };

export function RunFlow({ run, team, face, onOpen }: { run: TeamRun; team?: Team; face: Flow['face']; onOpen: (id: string) => void }) {
  const draft = useMemo<TeamInput>(() => {
    const plan = run.crew ?? team;
    return {
      ...DEFAULT_TEAM, name: run.teamName, cwd: plan?.cwd ?? '', permissionMode: plan?.permissionMode ?? DEFAULT_TEAM.permissionMode,
      lead: plan?.lead ?? { ...DEFAULT_TEAM.lead, name: run.leadName ?? '' }, members: plan?.members ?? [], ...(team?.start ? { start: team.start } : {}),
    };
  }, [run.crew, run.teamName, run.leadName, team]);
  return <TeamFlow draft={draft} change={NOOP} history={FROZEN} face={face} manages={false} open={null} setOpen={NOOP} onAgent={NOOP} run={run} onOpen={onOpen} />;
}

const stepIn = (run: TeamRun | null | undefined, id: string) => run?.members.find((member) => member.memberId === id)?.step;

const isTyping = (target: HTMLElement | null) => !!target && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

function duplicated(team: TeamInput, source: TeamMember) {
  const copy = { ...source, ...newMember(team, freeName(team, source.name)), ...(source.agent ? { agent: source.agent } : {}), job: source.job, command: source.command, prompt: source.prompt, model: source.model, effort: source.effort, after: [...source.after], afterAny: source.afterAny, ...(source.finish ? { finish: source.finish } : { finish: undefined }), spot: source.spot ? { x: source.spot.x + 40, y: source.spot.y + 100 } : undefined };
  return { team: { ...team, members: [...team.members, copy] }, id: copy.id };
}

const jobOf = (member: TeamMember, agents: readonly LibraryAgent[]) => agentOf(agents, member.agent)?.role || member.job;

/** A member's own run settings, as a trigger's: its Claude Code role, its folder, its rules and what it starts without. */
function RunSettings({ member, teamFolder, edit }: { member: TeamMember; teamFolder: string; edit: (changes: Partial<TeamMember>) => void }) {
  const words = t.teams.flow;
  const fields = t.automata.triggers.fields;
  const restrict = member.restrict ?? NO_RESTRICT;
  const off = (next: Partial<TriggerRestrict>) => edit({ restrict: { ...restrict, ...next } });
  return (
    <details className="cp-flow__more" open={!!(member.role || member.cwd || member.allowedTools?.length || member.restrict)}>
      <summary>{words.runSettings}</summary>
      <label><span>{fields.role}</span><input value={member.role ?? ''} maxLength={64} placeholder="reviewer" spellCheck={false} onChange={(e) => edit({ role: e.target.value.trim() || undefined })} /></label>
      <label><span>{words.folder}</span><input value={member.cwd ?? ''} placeholder={teamFolder} spellCheck={false} onChange={(e) => edit({ cwd: e.target.value.trim() || undefined })} /></label>
      <div className="cp-flow__field"><span>{fields.rules}</span><LinesField value={member.allowedTools ?? []} label={fields.rules} placeholder={fields.rulesPlaceholder} onChange={(rules) => edit({ allowedTools: rules.length ? rules : undefined })} /></div>
      <div className="cp-flow__field"><span>{fields.pluginsOff}</span><LinesField value={restrict.plugins} label={fields.pluginsOff} placeholder="*" onChange={(plugins) => off({ plugins })} /></div>
      <div className="cp-flow__field"><span>{fields.serversOff}</span><LinesField value={restrict.mcpServers} label={fields.serversOff} placeholder="github" onChange={(mcpServers) => off({ mcpServers })} /></div>
      <div className="cp-flow__field"><span>{fields.skillsOff}</span><LinesField value={restrict.skills} label={fields.skillsOff} placeholder="deploy" onChange={(skills) => off({ skills })} /></div>
    </details>
  );
}

function AccountSelect({ value, onChange }: { value?: string; onChange: (account: string | undefined) => void }) {
  const accounts = useSessions((s) => s.accounts);
  if (accounts.length < 2) return null;
  const words = t.teams.flow;
  return (
    <div className="cp-flow__field">
      <span>{words.runsOn}</span>
      <AccountMenu field value={value ?? ''} inherit={words.runsOnPipeline} heading={words.runsOn} label={(name) => `${words.runsOn}: ${name}`} onChange={(account) => onChange(account || undefined)} />
    </div>
  );
}

function commandHint(member: TeamMember, agents: readonly LibraryAgent[]) {
  const agent = agentOf(agents, member.agent);
  const skill = agent?.skills[0];
  return agent && skill ? t.teams.flow.commandOf(agent.name, skill) : t.teams.agentCommandPlaceholder;
}

function dropped(element: HTMLElement | null, event: MouseEvent | TouchEvent, state: FinalConnectionState) {
  if (!element || state.isValid || !state.fromNode || state.fromHandle?.type !== 'source' || state.toNode) return;
  const point = 'changedTouches' in event ? event.changedTouches[0] : event;
  element.dispatchEvent(new CustomEvent('flow-drop', { detail: { from: state.fromNode.id, ko: state.fromHandle.id === 'ko', x: point.clientX, y: point.clientY } }));
}

function unlink(team: TeamInput, ids: readonly string[]): TeamInput {
  const routes = ids.filter((id) => id.startsWith(KO_EDGE)).map((id) => id.slice(KO_EDGE.length).split('>'));
  const routed = routes.reduce((next, [from, to]) => unlinkKo(next, from, to), team);
  const pairs = ids.filter((id) => !id.startsWith(KO_EDGE)).map((id) => id.split('>'));
  return { ...routed, members: routed.members.map((member) => ({ ...member, after: member.after.filter((other) => !pairs.some(([from, to]) => from === other && to === member.id)) })) };
}

function FlowTools({ canvas }: { canvas: RefObject<HTMLDivElement | null> }) {
  const { draft, change, manages, setOpen, history, picking, setPicking, run, vertical, frame } = useFlow();
  const { fitView, zoomIn, zoomOut, screenToFlowPosition, setViewport } = useReactFlow();
  const words = t.teams.flow;
  useEffect(() => {
    const element = canvas.current;
    if (!element || !manages) return;
    const drop = (event: Event) => {
      const detail = (event as CustomEvent<{ from: string; ko: boolean; x: number; y: number }>).detail;
      const spot = screenToFlowPosition({ x: detail.x, y: detail.y });
      const member = { ...newMember(draft, t.teams.newAgent(draft.members.length + 1)), spot: { x: Math.round(spot.x), y: Math.round(spot.y - 28) } };
      const added = { ...draft, members: [...draft.members, member] };
      change((detail.ko ? linkKo(added, detail.from, member.id) : linkAfter(added, detail.from, member.id)) ?? added);
      setOpen(member.id);
    };
    element.addEventListener('flow-drop', drop);
    return () => element.removeEventListener('flow-drop', drop);
  }, [canvas, manages, draft, change, setOpen, screenToFlowPosition]);
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;
    let frame = 0;
    let fitted = false;
    const observer = new ResizeObserver(([entry]) => {
      if (fitted || run || entry.contentRect.width < 1 || entry.contentRect.height < 1) return;
      fitted = true;
      frame = requestAnimationFrame(() => fitView({ padding: FIT_PADDING, maxZoom: 1 }));
    });
    observer.observe(element);
    return () => { observer.disconnect(); cancelAnimationFrame(frame); };
  }, [canvas, fitView, run]);
  const placeRun = () => { if (frame) void setViewport(runViewport(frame.bounds, frame.size)); };
  useEffect(() => {
    if (!frame) return;
    const shown = requestAnimationFrame(() => { void setViewport(runViewport(frame.bounds, frame.size)); });
    return () => cancelAnimationFrame(shown);
  }, [frame, setViewport]);
  const updateNodeInternals = useUpdateNodeInternals();
  const ids = [FLOW_START, LEAD, ...draft.members.map((member) => member.id)].join(' ');
  useEffect(() => {
    if (!run) return;
    const timer = setTimeout(() => updateNodeInternals(ids.split(' ')), HANDLE_SETTLE_MS);
    return () => clearTimeout(timer);
  }, [run, vertical, ids, updateNodeInternals]);
  const linked = draft.members.some((member) => member.after.length > 0);
  const add = () => setPicking((current) => !current);
  const menu = picking && <AgentMenu close={() => setPicking(false)} />;
  return (
    <>
      <Panel position="top-right" className="cp-flow__tools">
        {manages && draft.members.length > 0 && <button type="button" className="cp-button" aria-expanded={picking} onClick={add}><PlusIcon />{words.addAgent}</button>}
        {draft.members.length > 0 && menu}
      </Panel>
      <Panel position="bottom-right" className="cp-flow__zoom">
        {manages && (
          <>
            <button type="button" className="cp-icon-button" aria-label={words.undo} title={`${words.undo} (${shortcut('Z')})`} disabled={!history.canUndo} onClick={history.undo}><UndoIcon /></button>
            <button type="button" className="cp-icon-button" aria-label={words.redo} title={`${words.redo} (${shortcut('⇧Z')})`} disabled={!history.canRedo} onClick={history.redo}><RedoIcon /></button>
            <span className="cp-flow__divider" aria-hidden="true" />
          </>
        )}
        <button type="button" className="cp-icon-button" aria-label={words.zoomOut} title={words.zoomOut} onClick={() => zoomOut({ duration: 150 })}><MinusIcon /></button>
        <button type="button" className="cp-icon-button" aria-label={words.zoomIn} title={words.zoomIn} onClick={() => zoomIn({ duration: 150 })}><PlusIcon /></button>
        <button type="button" className="cp-icon-button" aria-label={words.fit} title={words.fit} onClick={() => (frame ? placeRun() : fitView({ padding: FIT_PADDING, maxZoom: 1, duration: 200 }))}><MaximizeIcon /></button>
      </Panel>
      {manages && !linked && draft.members.length > 1 && <Panel position="bottom-left" className="cp-flow__hint">{words.hint}</Panel>}
    </>
  );
}

type Picked = { id: string; name: string } | null;

function AddMenu({ close, pick, wait, style }: { close: () => void; pick: (agent: Picked) => void; wait?: (kind: TeamWait['kind']) => void; style?: CSSProperties }) {
  const agents = useSessions((s) => s.agents);
  const words = t.teams.flow;
  const box = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState('');
  useDismiss(!!style, box, close);
  useLayoutEffect(() => {
    const element = box.current;
    const frame = element?.offsetParent;
    if (!style || !element || !(frame instanceof HTMLElement)) return;
    const room = { x: frame.clientWidth - element.offsetWidth - MENU_MARGIN, y: frame.clientHeight - element.offsetHeight - MENU_MARGIN };
    element.style.left = `${Math.max(MENU_MARGIN, Math.min(element.offsetLeft, room.x))}px`;
    element.style.top = `${Math.max(MENU_MARGIN, Math.min(element.offsetTop, room.y))}px`;
  }, [style]);
  const wanted = query.trim().toLowerCase();
  const shown = agents.filter((agent) => !wanted || agent.name.toLowerCase().includes(wanted) || agent.role?.toLowerCase().includes(wanted));
  const choose = (agent: Picked) => { pick(agent); close(); };
  const create = () => {
    const made = blankAgent(freeAgentName(agents, t.teams.agents.newName));
    if (useSessions.getState().saveAgent(made)) choose(made);
  };
  return (
    <div ref={box} className="cp-flow__menu nodrag nopan nowheel" data-at={style ? true : undefined} style={style} role="menu" aria-label={words.pick}>
      <label className="cp-flow__menu-search">
        <SearchIcon />
        <input autoFocus value={query} placeholder={words.searchAdd} aria-label={words.searchAdd} onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && shown[0]) { e.preventDefault(); choose(shown[0]); } }} />
      </label>
      {wait && !wanted && <p className="cp-flow__menu-group">{words.waitTitle}</p>}
      {wait && !wanted && WAIT_KINDS.map((kind) => {
        const Shape = WAIT_ICONS[kind];
        return (
          <button key={kind} type="button" role="menuitem" className="cp-flow__menu-pause" data-kind={kind} onClick={() => { wait(kind); close(); }}>
            <Shape /><span><b>{words.waitKinds[kind]}</b><small>{words.waitHints[kind]}</small></span>
          </button>
        );
      })}
      {wait && !wanted && <p className="cp-flow__menu-group">{words.agentsGroup}</p>}
      {shown.map((agent) => (
        <button key={agent.id} type="button" role="menuitem" onClick={() => choose(agent)}>
          <img src={chibiHead(agent.look)} alt="" width={24} height={24} />
          <span><b>{agent.name}</b>{agent.role && <small>{agent.role}</small>}</span>
        </button>
      ))}
      {!wanted && <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={create}><PlusIcon /><span><b>{words.newAgent}</b><small>{words.newAgentHint}</small></span></button>}
      {!wanted && <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={() => choose(null)}><PlusIcon /><span><b>{words.noAgent}</b><small>{words.noAgentHint}</small></span></button>}
    </div>
  );
}

function memberOf(team: TeamInput, agent: Picked): TeamMember {
  return agent ? { ...newMember(team, freeName(team, agent.name)), agent: agent.id } : newMember(team, freeName(team, t.teams.newAgent(team.members.length + 1)));
}

function AgentMenu({ close }: { close: () => void }) {
  const { draft, change, setOpen } = useFlow();
  return <AddMenu close={close} pick={(agent) => { const member = memberOf(draft, agent); change({ ...draft, members: [...draft.members, member] }); setOpen(member.id); }} />;
}

function PlacedMenu({ canvas }: { canvas: RefObject<HTMLDivElement | null> }) {
  const { draft, change, setOpen, adding, setAdding } = useFlow();
  const { screenToFlowPosition } = useReactFlow();
  if (!adding) return null;
  const box = canvas.current?.getBoundingClientRect();
  const style = { left: `${adding.x - (box?.left ?? 0)}px`, top: `${adding.y - (box?.top ?? 0)}px` } as CSSProperties;
  const target = adding.to ? draft.members.find((each) => each.id === adding.to) : undefined;
  const pick = (agent: Picked) => {
    const member = memberOf(draft, agent);
    if (adding.from && adding.to) change(insertBetween(draft, adding.from, adding.to, member));
    else if (adding.from) change(addAfter(draft, adding.from, member));
    else {
      const spot = screenToFlowPosition({ x: adding.x, y: adding.y });
      change({ ...draft, members: [...draft.members, { ...member, spot: { x: Math.round(spot.x), y: Math.round(spot.y) } }] });
    }
    setOpen(member.id);
  };
  const wait = target && !target.wait ? (kind: TeamWait['kind']) => { change(withWait(draft, target.id, newWait(draft, target.id, kind))); setOpen(`${PAUSE_PREFIX}${target.id}`); } : undefined;
  return <AddMenu key={`${adding.x}:${adding.y}`} close={() => setAdding(null)} pick={pick} wait={wait} style={style} />;
}

function Inspector() {
  const { draft, change, face, open, setOpen, onAgent } = useFlow();
  const agents = useSessions((s) => s.agents);
  const words = t.teams;
  if (!open) return null;
  if (open.startsWith(PAUSE_PREFIX)) return <WaitInspector id={open.slice(PAUSE_PREFIX.length)} />;
  const lead = draft.lead;
  const member = draft.members.find((each) => each.id === open);
  if (open !== LEAD && !member) return null;
  const edit = (changes: Partial<TeamMember>) => change({ ...draft, members: draft.members.map((each) => (each.id === open ? { ...each, ...changes } : each)) });
  const name = member ? member.name : lead.name || words.leadName;
  const chosen = agentOf(agents, member?.agent);
  const duplicate = (source: TeamMember) => {
    const { team, id } = duplicated(draft, source);
    change(team);
    setOpen(id);
  };
  return (
    <aside className="cp-flow__inspector">
      <header>
        <img src={member ? face(member.name, member.agent) : face(lead.name)} alt="" width={28} height={28} />
        <span><b>{name}</b><small>{member ? jobOf(member, agents) || words.flow.noJob : words.flow.lead}</small></span>
        <button type="button" className="cp-icon-button" aria-label={t.mods.close} title={t.mods.close} onClick={() => setOpen(null)}><CloseIcon /></button>
      </header>
      {member ? (
        <>
        <div className="cp-flow__edit">
          <div className="cp-flow__field">
            <span>{words.flow.agent}</span>
            <select value={member.agent ?? ''} aria-label={words.flow.agent} onChange={(e) => {
              const agent = agentOf(agents, e.target.value);
              if (!agent) { edit({ agent: undefined }); return; }
              const others = { ...draft, members: draft.members.filter((each) => each.id !== member.id) };
              edit({ agent: agent.id, name: freeName(others, agent.name), job: '' });
            }}>
              <option value="">{words.flow.noAgent}</option>
              {agents.map((each) => <option key={each.id} value={each.id}>{each.role ? words.flow.agentOption(each.name, each.role) : each.name}</option>)}
              {chosen === undefined && member.agent && <option value={member.agent}>{words.flow.missingAgent}</option>}
            </select>
            {chosen && <button type="button" className="cp-flow__link" onClick={() => onAgent(chosen.id)}>{words.flow.editAgent(chosen.name)}</button>}
          </div>
          {chosen ? (
            <label><span>{words.agentName}</span><input value={member.name} maxLength={40} onChange={(e) => edit({ name: e.target.value })} /></label>
          ) : (
            <div className="cp-flow__pair">
              <label><span>{words.agentName}</span><input value={member.name} maxLength={40} onChange={(e) => edit({ name: e.target.value })} /></label>
              <label><span>{words.agentJob}</span><input value={member.job} maxLength={60} placeholder={words.agentJobPlaceholder} onChange={(e) => edit({ job: e.target.value })} /></label>
            </div>
          )}
          <label><span>{words.agentPrompt}</span><textarea rows={5} value={member.prompt} placeholder={words.agentPromptPlaceholder} onChange={(e) => edit({ prompt: e.target.value })} /></label>
          <label><span>{words.agentCommand}</span><input value={member.command} maxLength={100} placeholder={commandHint(member, agents)} spellCheck={false} onChange={(e) => edit({ command: e.target.value.replace(/^\//, '') })} /></label>
          <div className="cp-flow__field"><span>{words.model}</span><ModelSelect value={member.model} account={member.account} onChange={(model) => edit({ model })} empty={chosen ? words.flow.modelOf(chosen.name) : undefined} /></div>
          <AccountSelect value={member.account} onChange={(account) => edit({ account })} />
          <RunSettings member={member} teamFolder={draft.cwd} edit={edit} />
          <fieldset className="cp-flow__starts">
            <legend>{words.flow.startsWhen}</legend>
            {member.after.length === 0
              ? <p className="cp-flow__note">{words.flow.atLaunch}</p>
              : (
                <ul className="cp-flow__waits">
                  {member.after.map((other) => {
                    const waited = draft.members.find((each) => each.id === other);
                    const name = waited?.name ?? other;
                    return (
                      <li key={other}>
                        <img src={face(name, waited?.agent)} alt="" width={18} height={18} /><span>{name}</span>
                        <button type="button" className="cp-icon-button" aria-label={words.flow.unlink} title={words.flow.unlink} onClick={() => change(unlink(draft, [`${other}>${member.id}`]))}><CloseIcon /></button>
                      </li>
                    );
                  })}
                </ul>
              )}
            {member.after.length > 1 && (
              <div className="cp-segmented cp-flow__any" role="group" aria-label={words.flow.startsWhen}>
                <button type="button" aria-pressed={!member.afterAny} onClick={() => edit({ afterAny: false })}>{words.flow.all}</button>
                <button type="button" aria-pressed={!!member.afterAny} onClick={() => edit({ afterAny: true })}>{words.flow.any}</button>
              </div>
            )}
            {!!member.afterKo?.length && (
              <>
                <p className="cp-flow__note">{words.flow.koIn}</p>
                <ul className="cp-flow__waits" data-ko="true">
                  {member.afterKo.map((other) => {
                    const waited = draft.members.find((each) => each.id === other);
                    const name = waited?.name ?? other;
                    return (
                      <li key={other}>
                        <img src={face(name, waited?.agent)} alt="" width={18} height={18} /><span>{name}</span>
                        <button type="button" className="cp-icon-button" aria-label={words.flow.unlink} title={words.flow.unlink} onClick={() => change(unlinkKo(draft, other, member.id))}><CloseIcon /></button>
                      </li>
                    );
                  })}
                </ul>
              </>
            )}
            <div className="cp-flow__field">
              <span>{words.flow.waitField}</span>
              <select value={member.wait?.kind ?? ''} aria-label={words.flow.waitField} onChange={(e) => {
                const kind = WAIT_KINDS.find((each) => each === e.target.value);
                change(withWait(draft, member.id, kind ? newWait(draft, member.id, kind) : undefined));
              }}>
                <option value="">{words.flow.waitNone}</option>
                {WAIT_KINDS.map((kind) => <option key={kind} value={kind}>{words.flow.waitKinds[kind]}</option>)}
              </select>
              {member.wait && <button type="button" className="cp-flow__link" onClick={() => setOpen(`${PAUSE_PREFIX}${member.id}`)}>{words.flow.waitsOn(waitName(member.wait))}</button>}
            </div>
          </fieldset>
          <fieldset className="cp-flow__starts">
            <legend>{words.flow.finish}</legend>
            <div className="cp-segmented cp-flow__any" role="group" aria-label={words.flow.finish}>
              {FINISHES.map((finish) => (
                <button key={finish} type="button" aria-pressed={(member.finish ?? 'turn') === finish} onClick={() => edit({ finish: finish === 'turn' ? undefined : finish })}>{words.flow.finishChoices[finish]}</button>
              ))}
            </div>
            <p className="cp-flow__note">{words.flow.finishNotes[member.finish ?? 'turn']}</p>
            <div className="cp-flow__pair">
              <label><span>{words.flow.limit}</span><input type="number" min={1} inputMode="numeric" value={member.limit?.minutes ?? ''} placeholder={words.flow.limitNone} onChange={(e) => {
                const minutes = Math.round(Number(e.target.value));
                edit({ limit: minutes > 0 ? { minutes, action: member.limit?.action ?? 'notify' } : undefined });
              }} /></label>
              <label><span>{words.flow.limitAfter}</span>
                <select value={member.limit?.action ?? 'notify'} disabled={!member.limit} onChange={(e) => { const action = LATE_ACTIONS.find((each) => each === e.target.value); if (member.limit && action) edit({ limit: { ...member.limit, action } }); }}>
                  {LATE_ACTIONS.map((action) => <option key={action} value={action}>{words.flow.limitThen[action]}</option>)}
                </select>
              </label>
            </div>
          </fieldset>
          <fieldset className="cp-flow__starts">
            <legend>{words.flow.onKo}</legend>
            {draft.members.some((each) => each.afterKo?.includes(member.id)) ? (
              <p className="cp-flow__note">{words.flow.koOut(draft.members.filter((each) => each.afterKo?.includes(member.id)).map((each) => each.name).join(', '))}</p>
            ) : (
              <>
                <div className="cp-segmented cp-flow__any cp-flow__ko" role="group" aria-label={words.flow.onKo}>
                  {KO_POLICIES.map((policy) => (
                    <button key={policy} type="button" aria-pressed={koPolicyOf(member.onKo) === policy} onClick={() => edit({ onKo: policy === DEFAULT_KO ? undefined : policy })}>{words.flow.koChoices[policy]}</button>
                  ))}
                </div>
                <p className="cp-flow__note">{words.flow.koNotes[koPolicyOf(member.onKo)]}</p>
              </>
            )}
          </fieldset>
        </div>
        <div className="cp-flow__actions">
            <button type="button" className="cp-button" data-variant="quiet" onClick={() => duplicate(member)}><DuplicateIcon />{words.flow.duplicate}<kbd className="cp-kbd">{shortcut('D')}</kbd></button>
            <button type="button" className="cp-button cp-flow__remove-member" data-variant="quiet" onClick={() => { change(withoutMember(draft, member.id)); setOpen(null); }}><RemoveIcon />{words.flow.remove}</button>
        </div>
        </>
      ) : (
        <div className="cp-flow__edit">
          <label><span>{words.leadName}</span><input value={lead.name} maxLength={40} onChange={(e) => change({ ...draft, lead: { ...lead, name: e.target.value } })} /></label>
          <div className="cp-flow__field"><span>{words.model}</span><ModelSelect value={lead.model} onChange={(model) => change({ ...draft, lead: { ...lead, model } })} /></div>
          <label><span>{words.leadPrompt}</span><textarea rows={5} value={lead.prompt} placeholder={words.leadPromptPlaceholder} onChange={(e) => change({ ...draft, lead: { ...lead, prompt: e.target.value } })} /></label>
        </div>
      )}
    </aside>
  );
}

function WaitInspector({ id }: { id: string }) {
  const { draft, change, setOpen, face } = useFlow();
  const words = t.teams.flow;
  const member = draft.members.find((each) => each.id === id);
  const wait = member?.wait;
  if (!member || !wait) return null;
  const set = (next: TeamWait) => change(withWait(draft, id, next));
  const Shape = WAIT_ICONS[wait.kind];
  const others = draft.members.filter((each) => isDownstream(draft.members, each.id, id));
  return (
    <aside className="cp-flow__inspector">
      <header>
        <span className="cp-flow__wait-icon" data-kind={wait.kind}><Shape /></span>
        <span><b>{words.waitTitle}</b><small>{words.pauseBefore(member.name)}</small></span>
        <button type="button" className="cp-icon-button" aria-label={t.mods.close} title={t.mods.close} onClick={() => setOpen(null)}><CloseIcon /></button>
      </header>
      <div className="cp-flow__edit">
        <div className="cp-segmented cp-flow__any cp-flow__kinds" role="group" aria-label={words.waitTitle}>
          {WAIT_KINDS.map((kind) => (
            <button key={kind} type="button" aria-pressed={wait.kind === kind} title={words.waitHints[kind]} onClick={() => { if (kind !== wait.kind) set(newWait(draft, id, kind)); }}>{words.waitShort[kind]}</button>
          ))}
        </div>
        {wait.kind === 'pullRequest' && (
          <>
            <div className="cp-flow__pair">
              <div className="cp-flow__field"><span>{words.prFrom}</span>
                <select value={wait.from} aria-label={words.prFrom} onChange={(e) => set({ ...wait, from: e.target.value })}>
                  {others.map((each) => <option key={each.id} value={each.id}>{each.name}</option>)}
                </select>
              </div>
              <div className="cp-flow__field"><span>{words.prEvent}</span>
                <select value={wait.event} aria-label={words.prEvent} onChange={(e) => { const event = PULL_REQUEST_EVENTS.find((each) => each === e.target.value); if (event) set({ ...wait, event: event satisfies PullRequestEvent }); }}>
                  {PULL_REQUEST_EVENTS.map((event) => <option key={event} value={event}>{words.prEvents[event]}</option>)}
                </select>
              </div>
            </div>
            <div className="cp-flow__field"><span>{words.prWhich}</span>
              <div className="cp-segmented cp-flow__any" role="group" aria-label={words.prWhich}>
                <button type="button" aria-pressed={!wait.all} onClick={() => { const next: Extract<TeamWait, { kind: 'pullRequest' }> = { ...wait }; delete next.all; set(next); }}>{words.prFirst}</button>
                <button type="button" aria-pressed={!!wait.all} onClick={() => set({ ...wait, all: true })}>{words.prAll}</button>
              </div>
            </div>
            <label><span>{words.prRepo}</span><input value={wait.repo ?? ''} maxLength={200} placeholder={words.prRepoPlaceholder} spellCheck={false} onChange={(e) => {
              const next: Extract<TeamWait, { kind: 'pullRequest' }> = { ...wait, repo: e.target.value.trim() };
              if (!next.repo) delete next.repo;
              set(next);
            }} /></label>
          </>
        )}
        {wait.kind === 'delay' && (
          <label><span>{words.minutes}</span><input type="number" min={1} inputMode="numeric" value={wait.minutes} onChange={(e) => set({ ...wait, minutes: Math.max(1, Math.round(Number(e.target.value)) || 1) })} /></label>
        )}
        <label><span>{wait.kind === 'you' ? words.pauseName : words.waitLabel}</span><input value={wait.label ?? ''} maxLength={60} placeholder={waitName(labelled(wait, ''))} onChange={(e) => set(labelled(wait, e.target.value))} /></label>
        <p className="cp-flow__note">{words.waitNotes[wait.kind](member.name)}</p>
        <p className="cp-flow__pause-next"><img src={face(member.name, member.agent)} alt="" width={18} height={18} />{words.pauseThen(member.name)}</p>
      </div>
      <div className="cp-flow__actions">
        <button type="button" className="cp-button cp-flow__remove-member" data-variant="quiet" onClick={() => { change(withWait(draft, id, undefined)); setOpen(null); }}><RemoveIcon />{words.waitRemove}</button>
      </div>
    </aside>
  );
}

function AddNode() {
  const { picking, setPicking } = useFlow();
  const words = t.teams.flow;
  return (
    <div className="cp-flow__add nodrag nopan">
      <Handle type="target" position={Position.Left} className="cp-flow__handle" isConnectable={false} />
      <button type="button" className="cp-flow__add-card" aria-expanded={picking} onClick={() => setPicking((current) => !current)}>
        <span className="cp-flow__add-icon"><PlusIcon /></span>
        <span className="cp-flow__text"><b>{words.firstAgent}</b><small>{words.empty}</small></span>
      </button>
      {picking && <AgentMenu close={() => setPicking(false)} />}
    </div>
  );
}

function StartNode() {
  const { vertical } = useFlow();
  const words = t.teams.flow;
  return (
    <div className="cp-flow__start">
      <PlayIcon />
      <span><b>{words.start}</b><small>{words.startHint}</small></span>
      <Handle type="source" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" />
      <GrowButton from={FLOW_START} />
    </div>
  );
}

function GrowButton({ from }: { from: string }) {
  const { draft, manages, run, setAdding } = useFlow();
  const followed = draft.members.some((member) => (from === FLOW_START ? member.after.length === 0 : member.after.includes(from)));
  if (!manages || run || followed) return null;
  const words = t.teams.flow;
  return (
    <button type="button" className="cp-flow__grow nodrag nopan" aria-label={words.addAfter} title={words.addAfter}
      onClick={(e) => { e.stopPropagation(); const box = e.currentTarget.getBoundingClientRect(); setAdding({ x: box.right + 8, y: box.top, from }); }}>
      <PlusIcon />
    </button>
  );
}

const gateOnLink = (members: readonly TeamMember[], member: TeamMember) => !!member.wait && member.after.length <= 1 && koStarts(members, member).length === 0;

function linkPoint(from: { x: number; y: number; side: Position }, to: { x: number; y: number; side: Position }, at: number) {
  const reach = (distance: number) => (distance >= 0 ? 0.5 * distance : 0.25 * 25 * Math.sqrt(-distance));
  const control = (end: typeof from, other: typeof from) => {
    if (end.side === Position.Right) return { x: end.x + reach(other.x - end.x), y: end.y };
    if (end.side === Position.Left) return { x: end.x - reach(end.x - other.x), y: end.y };
    if (end.side === Position.Bottom) return { x: end.x, y: end.y + reach(other.y - end.y) };
    return { x: end.x, y: end.y - reach(end.y - other.y) };
  };
  const one = control(from, to);
  const two = control(to, from);
  const rest = 1 - at;
  const blend = (a: number, b: number, c: number, d: number) => rest ** 3 * a + 3 * rest ** 2 * at * b + 3 * rest * at ** 2 * c + at ** 3 * d;
  return { x: blend(from.x, one.x, two.x, to.x), y: blend(from.y, one.y, two.y, to.y) };
}

function Gate({ member, wait, live, linked }: { member: TeamMember; wait: TeamWait; live?: TeamRunMember; linked?: boolean }) {
  const { manages, run, vertical, setOpen, open } = useFlow();
  const words = t.teams.flow;
  const state = !live ? undefined : live.step === 'ready' ? (wait.kind === 'you' ? 'ask' : 'on') : live.approved || (live.step !== 'waiting') ? 'ok' : 'wait';
  const name = waitName(wait);
  const Shape = WAIT_ICONS[wait.kind];
  return (
    <div className="cp-flow__gate" data-kind={wait.kind} data-state={state} data-open={open === `${PAUSE_PREFIX}${member.id}` || undefined}>
      {!linked && <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" title={manages ? words.linkTo : undefined} />}
      <button type="button" className="cp-flow__gate-dot nodrag" aria-label={words.pauseOf(name)} title={run ? name : words.pauseEdit}
        onClick={(e) => { if (run || !manages) return; e.stopPropagation(); setOpen(`${PAUSE_PREFIX}${member.id}`); }}>
        {state === 'ok' ? <ReadyIcon /> : <Shape />}
      </button>
      <span className="cp-flow__gate-name">{name}</span>
    </div>
  );
}

function LeadNode({ selected }: NodeProps) {
  const { draft, face, open, manages, run } = useFlow();
  const words = t.teams;
  const lead = draft.lead;
  const expanded = open === LEAD;
  return (
    <div className="cp-flow__node" data-lead="true" data-selected={selected || undefined} data-open={expanded || undefined} title={run ? words.flow.openOf(lead.name) : manages && !expanded ? words.flow.nodeHint : undefined}>
      <div className="cp-flow__card">
        <img src={face(lead.name)} alt="" width={36} height={36} />
        <span className="cp-flow__text"><b>{lead.name || words.flow.lead}</b><small>{lead.name ? words.flow.lead : words.flow.unnamed}</small></span>
      </div>
    </div>
  );
}

function AgentNode({ id, selected }: NodeProps) {
  const { draft, face, open, manages, run, vertical } = useFlow();
  const agents = useSessions((s) => s.agents);
  const words = t.teams;
  const member = draft.members.find((each) => each.id === id);
  if (!member) return null;
  const expanded = open === id;
  const anyMark = member.afterAny && member.after.length > 1;
  const policy = koPolicyOf(member.onKo);
  const live = run?.members.find((each) => each.memberId === id);
  const held = run && live ? heldByKo(run.crew ?? draft, run.members, id) : [];
  const ko = live?.step === 'done' && live.verdict === 'ko';
  const forwardKo = draft.members.some((each) => each.afterKo?.includes(id) && !isDownstream(draft.members, each.id, id));
  const sendsBack = draft.members.filter((each) => each.afterKo?.includes(id) && isDownstream(draft.members, each.id, id)).map((each) => each.name).join(', ');
  return (
    <div className="cp-flow__node" data-outs={forwardKo ? 2 : 1} data-selected={selected || undefined} data-open={expanded || undefined} data-step={live?.step} data-ko={ko || undefined} data-held={held.length > 0 || undefined} title={run ? words.flow.openOf(member.name) : manages && !expanded ? words.flow.nodeHint : undefined}>
      {member.wait && !gateOnLink(draft.members, member) ? <Gate member={member} wait={member.wait} live={live} /> : <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" title={manages ? words.flow.linkTo : undefined} />}
      {(anyMark || ((policy !== DEFAULT_KO || sendsBack) && !run)) && (
        <span className="cp-flow__marks">
          {anyMark && <span className="cp-flow__any-mark" title={words.flow.any}>{words.flow.anyMark}</span>}
          {sendsBack && !run && <span className="cp-flow__ko-mark" title={words.flow.koBack(sendsBack)}><TurnLeftIcon />{words.flow.koBackShort(sendsBack)}</span>}
          {!sendsBack && policy !== 'halt' && !run && <span className="cp-flow__ko-mark" title={words.flow.koMarks[policy]}>{policy === 'lead' ? <CrewIcon /> : <NextIcon />}{words.flow.koShort[policy]}</span>}
        </span>
      )}
      {live && <RunStatus member={live} own={member} held={held.map((other) => draft.members.find((each) => each.id === other)?.name ?? other)} />}
      <div className="cp-flow__card">
        <img src={face(member.name, member.agent)} alt="" width={36} height={36} />
        <span className="cp-flow__text">
          <span className="cp-flow__title"><b>{member.name}</b></span>
          <small>{jobOf(member, agents) || words.flow.noJob}</small>
          {run && live ? <RunDetail run={run} member={live} /> : member.command && <code title={`/${member.command}`}>/{member.command}</code>}
        </span>
      </div>
      {ko && live.reason && <p className="cp-flow__reason" title={live.reason}>{live.reason}</p>}
      <Handle type="source" id="ok" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" data-out="ok" title={manages ? words.flow.okHandle : undefined} />
      {(manages || forwardKo) && <Handle type="source" id="ko" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" data-out="ko" title={manages ? words.flow.koHandle : undefined} />}
      <GrowButton from={id} />
    </div>
  );
}

function RunStatus({ member, own, held }: { member: TeamRunMember; own: TeamMember; held: string[] }) {
  const words = t.teams;
  const steps = words.run.steps;
  const state = useSessions((s) => (member.sessionId ? s.sessions[member.sessionId]?.state : undefined));
  const idle = member.step === 'started' && own.finish === 'verdict' && !!state && !['work', 'starting', 'perm'].includes(state);
  const shown = held.length ? { tone: 'held', icon: <LockIcon />, label: words.flow.held, title: words.flow.heldBy(held.join(', ')) }
    : member.step === 'done' ? (member.verdict === 'ko' ? { tone: 'ko', icon: <FailedIcon />, label: words.flow.ko } : { tone: 'ok', icon: <CheckIcon />, label: words.flow.ok })
    : member.step === 'started' && member.late ? { tone: 'ask', icon: <AlertIcon />, label: words.flow.late }
    : idle ? { tone: 'idle', icon: <PauseIcon />, label: words.flow.paused, title: words.flow.pausedHint }
    : member.step === 'started' ? { tone: 'work', icon: <StartingIcon />, label: steps.started }
    : member.step === 'ready' && own.wait && own.wait.kind !== 'you' ? { tone: 'wait', icon: <PauseIcon />, label: steps.waiting, title: words.flow.waitsOn(waitName(own.wait)) }
    : member.step === 'ready' || member.step === 'blocked' ? { tone: 'ask', icon: <AlertIcon />, label: steps[member.step] }
    : member.step === 'failed' ? { tone: 'ko', icon: <AlertIcon />, label: steps.failed }
    : member.step === 'interrupted' ? { tone: 'ko', icon: <PauseIcon />, label: steps.interrupted }
    : null;
  if (!shown) return null;
  return <span className="cp-flow__status" data-tone={shown.tone} title={'title' in shown ? shown.title : undefined}>{shown.icon}{shown.label}</span>;
}

function RunDetail({ run, member }: { run: TeamRun; member: TeamRunMember }) {
  const now = useNow(30_000);
  const session = useSessions((s) => (member.sessionId ? s.sessions[member.sessionId] : undefined));
  const { from, to } = memberSpan(run, member, session);
  const said = member.step === 'done' && member.verdict === 'ko' ? '' : lastSentence(session?.lastMessage ?? '');
  const time = from === undefined ? '' : member.step === 'started' ? since(from, now) : to !== undefined && to > from ? formatDuration(to - from) : '';
  return (
    <>
      {time && <small className="cp-flow__time">{time}</small>}
      {said && <small className="cp-flow__said" title={said}>{said}</small>}
    </>
  );
}

function RunPanel({ run, draft }: { run: TeamRun; draft: TeamInput }) {
  const words = t.teams.flow;
  const ko = run.feed?.findLast((post) => post.kind === 'ko');
  const holding = !!ko?.from && run.members.some((member) => member.memberId === ko.from && member.verdict === 'ko');
  const finished = run.members.length > 0 && run.members.every((member) => member.step === 'done' || member.step === 'failed');
  const state = run.ended ? 'ended' : run.halted ? 'halted' : finished ? 'done' : 'live';
  return (
    <Panel position="top-left" className="cp-flow__live">
      <span className="cp-flow__live-state" data-state={state}>{state === 'live' ? <StartingIcon /> : state === 'halted' ? <PauseIcon /> : <CheckIcon />}{words.liveStates[state]}</span>
      {holding && <span className="cp-flow__live-ko"><FailedIcon />{words.liveKo(draft.members.find((each) => each.id === ko.from)?.name ?? ko.from!)}</span>}
    </Panel>
  );
}

function LinkEdge({ id, source, target, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, data }: EdgeProps) {
  const { manages, run, hovered, setHovered, setAdding, draft } = useFlow();
  const [path] = getBezierPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition });
  const gated = data?.gate ? draft.members.find((each) => each.id === data.gate) : undefined;
  const from = { x: sourceX, y: sourceY, side: sourcePosition };
  const to = { x: targetX, y: targetY, side: targetPosition };
  const gate = gated ? linkPoint(from, to, 0.55) : null;
  const { x: labelX, y: labelY } = linkPoint(from, to, gated ? 0.2 : 0.5);
  return (
    <>
      <BaseEdge id={id} path={path} className={['cp-flow__edge', data?.start && 'cp-flow__edge--start', data?.ko && 'cp-flow__edge--ko', data?.route && 'cp-flow__edge--route'].filter(Boolean).join(' ')} />
      {gated?.wait && gate && (
        <EdgeLabelRenderer>
          <div className="cp-flow__link-gate nodrag nopan" style={{ '--edge-x': `${gate.x}px`, '--edge-y': `${gate.y}px` } as CSSProperties}>
            <Gate member={gated} wait={gated.wait} live={run?.members.find((each) => each.memberId === gated.id)} linked />
          </div>
        </EdgeLabelRenderer>
      )}
      {manages && !run && hovered === id && (
        <EdgeLabelRenderer>
          <button type="button" className="cp-icon-button cp-flow__unlink cp-flow__insert nodrag nopan" aria-label={t.teams.flow.insert} title={t.teams.flow.insert}
            style={{ '--edge-x': `${labelX}px`, '--edge-y': `${labelY}px` } as CSSProperties}
            onMouseEnter={() => setHovered(id)} onMouseLeave={() => setHovered(null)}
            onClick={(e) => { const box = e.currentTarget.getBoundingClientRect(); setAdding({ x: box.left, y: box.bottom + 6, from: source, to: target }); setHovered(null); }}>
            <PlusIcon />
          </button>
        </EdgeLabelRenderer>
      )}
    </>
  );
}

export function ModelSelect({ value, onChange, empty, account }: { value: string; onChange: (model: string) => void; empty?: string; account?: string }) {
  const api = useSessions((s) => (account ? s.accounts.find((each) => each.id === (account === 'main' ? MAIN_ACCOUNT : account))?.api : undefined));
  const options = api && !runsClaude(api) ? [...keyModels(api.models), ['', t.session.models.default] as const] : models();
  return (
    <select value={value} aria-label={t.teams.model} onChange={(e) => onChange(e.target.value)}>
      {options.map(([model, label]) => <option key={model} value={model}>{!model && empty ? empty : label}</option>)}
      {value && !options.some(([model]) => model === value) && <option value={value}>{value}</option>}
    </select>
  );
}
