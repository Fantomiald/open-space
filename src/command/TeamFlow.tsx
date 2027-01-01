import { BaseEdge, type Connection, type Edge, type FinalConnectionState, type EdgeChangeset, type EdgeProps, EdgeLabelRenderer, getBezierPath, Handle, type Node, type NodeChangeset, type NodeProps, Panel, Position, ReactFlow, useInternalNodes, useReactFlow, useUpdateNodeInternals } from '@xyflow/react';
import { type CSSProperties, createContext, Fragment, type ReactNode, type RefObject, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { LibraryAgent } from '../../shared/agents.ts';
import type { Script } from '../../shared/scripts.ts';
import { asksUser, DEFAULT_KO, DEFAULT_RECRUITS, DEFAULT_TEAM, FINISHES, heldByKo, isDownstream, KO_POLICIES, koPolicyOf, koStarts, koTakers, LATE_ACTIONS, LEAD, MAX_MEMBERS, MAX_RECRUITS, placesTaken, PULL_REQUEST_EVENTS, WAIT_KINDS, type KoPolicy, type PullRequestEvent, type Team, type TeamInput, type TeamLead, type TeamMember, type TeamRecruit, type TeamRun, type TeamRunMember, type TeamSpot, type TeamWait } from '../../shared/teams.ts';
import { NO_RESTRICT, type TriggerRestrict } from '../../shared/triggers.ts';
import { runsClaude } from '../../shared/api-accounts.ts';
import { MAIN_ACCOUNT, PERMISSION_MODES, providerCan, type Effort, type PermissionMode, type WorkerCli } from '../../shared/protocol.ts';
import { AccountMenu, keyModels } from './Accounts.tsx';
import { AgentModel, CrewAgentSelect, useOffersAgents } from './AgentFields.tsx';
import { LinesField } from './AutomataDialog.tsx';
import { ScriptFields } from './ScriptFields.tsx';
import { ContextMenu, useContextMenu } from './ContextMenu.tsx';
import { MenuItems, type MenuItem } from './MenuItems.tsx';
import { t } from '../i18n/index.ts';
import { modeLabel, models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { useRunOptions } from '../state/agent-options.ts';
import { type Bounds, EDIT_SIZE, editViewport, FLOW_ADD, FLOW_START, fitZoom, NODE_SIZE, RUN_ZOOM, runViewport, START_DROP, spotsBounds, spreadRows, uprightSpots, flowSpots, lastSentence, memberSpan, failedMember, runState, freeName, linkAfter, newMember, newScriptStep, placeUpright, withoutMember, addAfter, addBeside, insertBetween, withWait, newWait, linkKo, unlinkKo, linkRefusal, moveKo, type LinkRefusal, PAUSE_PREFIX, inviterOf, isGrouped, recruitsIn, runUprightSpots, withRecruit, withRecruitGroups, withRecruitPlaces } from '../state/teams.ts';
import { agentOf, blankAgent, freeAgentName } from '../state/agents.ts';
import { AlertIcon, BackIcon, CheckIcon, ChevronRightIcon, FastIcon, InfoIcon, MessageIcon, UltracodeIcon, ClockIcon, CloseIcon, CrewIcon, DuplicateIcon, FailedIcon, HandIcon, LeadIcon, LockIcon, MergeIcon, MinusIcon, NextIcon, PauseIcon, PencilIcon, PlayIcon, PlusIcon, RedoIcon, RemoveIcon, SearchIcon, ReadyIcon, StartingIcon, StopIcon, TerminalIcon, TurnLeftIcon, UndoIcon, FitIcon } from './Icons.tsx';
import { AgentMark, type MarkSize } from './AgentMark.tsx';
import { ScrollingName } from './ScrollingName.tsx';
import { Segmented } from './Segmented.tsx';
import { Fibre } from './Fibre.tsx';
import { useNow } from '../lib/useNow.ts';
import { formatDuration } from '../lib/format.ts';
import { shortcut } from '../lib/platform.ts';
import { backPath, type LinkState } from '../state/team-live.ts';
import { crewAgentOf } from '../state/usual-agent.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { agentName } from '../state/agent-name.ts';

interface Flow {
  draft: TeamInput;
  change: (next: TeamInput) => void;
  face: (name: string, agent?: string, size?: MarkSize) => React.ReactNode;
  manages: boolean;
  open: string | null;
  side?: React.ReactNode;
  /** the ground was pressed, or Escape with nothing left to close on the canvas */
  onGround?: () => void;
  prompt?: React.ReactNode;
  setOpen: (id: string | null) => void;
  onAgent: (id: string) => void;
  history: { undo: () => void; redo: () => void; canUndo: boolean; canRedo: boolean };
  run?: TeamRun | null;
  onOpen?: (id: string) => void;
  upright?: boolean;
  onGo?: (id: string) => void;
}

interface FlowState extends Flow {
  /** the pipeline with the cards that stand for its recruits */
  drawn: TeamInput;
  vertical: boolean;
  frame: { bounds: Bounds; size: { width: number; height: number } } | null;
  editFrame: { bounds: Bounds; size: { width: number; height: number } } | null;
  adding: AddAt | null;
  heights: ReadonlyMap<string, number>;
  setAdding: (next: AddAt | null) => void;
  hovered: string | null;
  setHovered: (id: string | null) => void;
  toFlow: RefObject<(point: { x: number; y: number }) => { x: number; y: number }>;
  ready: boolean;
  /** The step whose KO choice is asked for: its panel shows it and takes the focus, then clears this. */
  koAsked: string | null;
  setKoAsked: (id: string | null) => void;
}

interface AddAt { from?: string; to?: string; /** the step it works at the same time as */ beside?: string; spot?: TeamSpot }

type Aimed = { kind: 'step' | 'wait'; id: string } | { kind: 'link'; id: string; from: string; to: string };

const onGate = (event: React.MouseEvent | MouseEvent) => (event.target as Element).closest('.cp-flow__gate') !== null;

const FlowContext = createContext<FlowState | null>(null);
const useFlow = () => useContext(FlowContext)!;

const FIT_PADDING = { top: 32, right: 32, bottom: 64, left: 32 };
const HANDLE_SETTLE_MS = 200;
const EDGE_LEAVE_MS = 160;
const REFUSAL_MS = 5000;
const FLOW_GHOST = 'ghost';
const WITHOUT_PANEL: ReadonlySet<string> = new Set([FLOW_START, FLOW_ADD, FLOW_GHOST]);

const nodeTypes = { agent: AgentNode, lead: LeadNode, start: StartNode, add: AddNode, ghost: GhostNode, recruits: RecruitsNode, recruited: RecruitsGroup };
const edgeTypes = { link: LinkEdge, back: BackEdge };

export function TeamFlow(props: Flow) {
  const { draft, change, manages, run } = props;
  const words = t.teams.flow;
  const canvas = useRef<HTMLDivElement>(null);
  const [picked, setPicked] = useState<string | null>(null);
  const [adding, setAdding] = useState<AddAt | null>(null);
  const [ready, setReady] = useState(false);
  const [koAsked, setKoAsked] = useState<string | null>(null);
  const [size, setSize] = useState<{ width: number; height: number } | null>(null);
  const [heights, setHeights] = useState<ReadonlyMap<string, number>>(new Map());
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => { if (entry.contentRect.width > 0 && entry.contentRect.height > 0) setSize({ width: entry.contentRect.width, height: entry.contentRect.height }); });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const layout = useMemo(() => {
    const drawn = withRecruitPlaces(draft, run);
    const groups: ReadonlyMap<string, { width: number; height: number }> = new Map();
    if (!run) return { upright: true, drawn, groups, spots: editSpots(drawn, heights) };
    const flat = flowSpots(drawn);
    const start = flat.get(FLOW_START)!;
    const level = run ? new Map(flat).set(FLOW_START, { ...start, y: start.y - START_DROP }) : flat;
    if (!props.upright && (!run || !size || fitZoom(spotsBounds(level), size) >= RUN_ZOOM.least)) return { upright: false, drawn, groups, spots: level };
    const grouped = withRecruitGroups(drawn);
    return { upright: true, drawn: grouped, ...runUprightSpots(grouped, heights) };
  }, [draft, run, size, props.upright, heights]);
  const { drawn, groups } = layout;
  const editBounds = spotsBounds(layout.spots);
  const editFrame = !run && size ? { bounds: editBounds, size } : null;
  const upright = layout.upright;
  const frame = useMemo(() => (run && size ? { bounds: spotsBounds(layout.spots), size } : null), [run, size, layout]);
  const built = useMemo(() => {
    const spots = layout.spots;
    return [
      { id: FLOW_START, type: 'start', position: spots.get(FLOW_START)!, data: {}, draggable: manages, deletable: false, selectable: false },
      { id: LEAD, type: 'lead', position: spots.get(LEAD)!, data: {}, deletable: false, draggable: manages },
      ...drawn.members.filter((member) => inviterOf(member.id)).map((member) => ({ id: member.id, type: groups.has(member.id) ? 'recruited' : 'recruits', position: spots.get(member.id)!, ...groups.get(member.id), data: {}, deletable: false, draggable: false, focusable: !run })),
      ...draft.members.map((member) => ({ id: member.id, type: 'agent', position: spots.get(member.id)!, data: {}, deletable: manages, draggable: manages, zIndex: run?.members.some((each) => each.memberId === member.id && each.verdict === 'ko') ? 5 : 0 })),
      ...(manages && draft.members.length === 0 && !adding ? [{ id: FLOW_ADD, type: 'add', position: spots.get(FLOW_ADD)!, data: {}, draggable: false, deletable: false, selectable: false }] : []),
      ...(manages && adding ? [{ id: FLOW_GHOST, type: 'ghost', position: ghostSpot(draft, adding, heights), data: {}, draggable: false, deletable: false, selectable: false }] : []),
    ] satisfies Node[];
  }, [draft, drawn, groups, manages, run, layout, adding, heights]);
  const [nodes, setNodes] = useState<Node[]>(built);
  useEffect(() => {
    setNodes((previous) => built.map((node) => {
      const old = previous.find((each) => each.id === node.id);
      return old ? { ...old, ...node, position: old.dragging ? old.position : node.position, selected: old.selected } : node;
    }));
  }, [built]);

  const measured = nodes.map((node) => `${node.id}:${Math.round(node.measured?.height ?? 0)}`).join(',');
  useEffect(() => {
    const next = new Map(measured.split(',').map((pair) => pair.split(':')).filter(([, height]) => Number(height) > 0).map(([id, height]) => [id, Number(height)] as const));
    setHeights((previous) => (previous.size === next.size && [...next].every(([id, height]) => previous.get(id) === height) ? previous : next));
  }, [measured]);
  const [hovered, hover] = useState<string | null>(null);
  const leaving = useRef(0);
  const setHovered = (id: string | null) => {
    clearTimeout(leaving.current);
    if (id) hover(id); else leaving.current = window.setTimeout(() => hover(null), EDGE_LEAVE_MS);
  };
  const { menu, close: closeMenu, openAt } = useContextMenu<Aimed>();
  const keys = useRef({ props, adding, picked, nodes });
  keys.current = { props, adding, picked, nodes };
  useEffect(() => {
    if (!manages) return;
    const onKey = (event: KeyboardEvent) => {
      const section = canvas.current?.closest('.cp-flow');
      const target = event.target instanceof HTMLElement ? event.target : null;
      if (!section || event.isComposing || (target?.closest('dialog') && !target.closest('dialog')?.contains(section))) return;
      const { props: flow, adding: menuOpen, picked: edge, nodes: shown } = keys.current;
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
      if (menuOpen) { done(); setAdding(null); return; }
      if (flow.open?.startsWith(PAUSE_PREFIX)) { done(); flow.setOpen(null); return; }
      if (edge) { done(); setPicked(null); return; }
      if (flow.open) { done(); flow.setOpen(null); return; }
      if (flow.side && flow.onGround) { done(); flow.onGround(); return; }
      if (shown.some((node) => node.selected)) { done(); setNodes((current) => current.map((node) => (node.selected ? { ...node, selected: false } : node))); }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [manages]);
  const addedFrom = adding?.beside ? draft.members.find((member) => member.id === adding.beside)?.after[0] : adding?.from;
  const ghostFrom = drawn.members.find((member) => adding && inviterOf(member.id) === addedFrom)?.id ?? addedFrom ?? FLOW_START;
  const ghostEdge: Edge[] = manages && adding ? [{ id: `${ghostFrom}>${FLOW_GHOST}`, source: ghostFrom, ...(addedFrom && addedFrom !== FLOW_START ? { sourceHandle: 'ok' } : {}), target: FLOW_GHOST, type: 'link', deletable: false, selectable: false, data: { ghost: true } }] : [];
  const edges = useMemo<Edge[]>(() => (manages && draft.members.length === 0 ? [...(adding ? [] : [{ id: `${FLOW_START}>${FLOW_ADD}`, source: FLOW_START, target: FLOW_ADD, type: 'link', deletable: false, selectable: false, data: { start: true } }])] : drawn.members.filter((member) => !isGrouped(drawn.members, member)).flatMap((member) => {
    const from = member.after.length ? member.after : koStarts(drawn.members, member).length ? [] : [FLOW_START];
    const ok = from.map((source) => {
      const id = `${source}>${member.id}`;
      const recruits = !!inviterOf(source) || !!inviterOf(member.id);
      const linked = manages && source !== FLOW_START && !recruits;
      return { id, source, ...(source === FLOW_START ? {} : { sourceHandle: 'ok' }), target: member.id, type: 'link', selected: picked === id, deletable: linked, selectable: linked, data: { state: run ? passed(run, draft, source, [member.id, ...recruitsIn(drawn.members, member.id).map((each) => each.id)]) : undefined, start: source === FLOW_START || (recruits && !groups.has(source) && !groups.has(member.id)), ko: !!run && heldByKo(run.crew ?? draft, run.members, member.id).some((each) => each === source || recruitsIn(drawn.members, source).some((held) => held.id === each)), gate: gateOnLink(drawn.members, member) ? member.id : undefined } };
    });
    const ko = (member.afterKo ?? []).filter((source) => !isDownstream(drawn.members, member.id, source)).map((source) => {
      const id = `${KO_EDGE}${source}>${member.id}`;
      return { id, source, sourceHandle: 'ko', target: member.id, type: 'link', selected: picked === id, deletable: manages, selectable: manages, data: { route: true } };
    });
    const back = (member.afterKo ?? []).filter((source) => isDownstream(drawn.members, member.id, source)).map((source) => {
      const id = `${KO_EDGE}${source}>${member.id}`;
      const judge = run?.members.find((each) => each.memberId === source);
      const lit = !!judge && ((judge.step === 'done' && judge.verdict === 'ko') || run!.members.some((each) => each.memberId === member.id && each.step === 'started' && each.returnTo === source));
      return { id, source, sourceHandle: 'ok', target: member.id, type: 'back', selected: picked === id, deletable: manages, selectable: manages, data: { lit } };
    });
    return [...ok, ...ko, ...back];
  })), [draft, drawn, groups, picked, manages, run, adding]);
  const shownEdges = useMemo(() => [...edges, ...ghostEdge], [edges, ghostEdge]);
  const toFlow = useRef<(point: { x: number; y: number }) => { x: number; y: number }>((point) => point);
  const setOpen = (id: string | null) => { if (id) setAdding(null); props.setOpen(id); };
  const startAdding = (next: AddAt | null) => { if (next) props.setOpen(null); setAdding(next); };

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

  const flowItems = (aimed: Aimed): MenuItem[] => {
    if (aimed.kind === 'link') return [
      ...(aimed.id.startsWith(KO_EDGE) || aimed.from === FLOW_START ? [] : [{ label: words.insert, icon: <PlusIcon />, run: () => startAdding({ from: aimed.from, to: aimed.to }) }]),
      { label: words.removeLink, icon: <RemoveIcon />, run: () => change(unlink(draft, [aimed.id])), danger: true },
    ];
    if (aimed.kind === 'wait') return [
      { label: words.pauseEdit, icon: <PencilIcon />, run: () => setOpen(`${PAUSE_PREFIX}${aimed.id}`) },
      { label: words.waitRemove, icon: <RemoveIcon />, run: () => { change(withWait(draft, aimed.id, undefined)); setOpen(null); }, danger: true },
    ];
    const edit = { label: words.editStep, icon: <PencilIcon />, run: () => setOpen(aimed.id) };
    const member = draft.members.find((each) => each.id === aimed.id);
    if (!member) return [edit];
    return [
      edit,
      { label: words.duplicate, icon: <DuplicateIcon />, run: () => { const { team, id } = duplicated(draft, member); change(team); setOpen(id); } },
      { label: words.addAfter, icon: <PlusIcon />, run: () => startAdding({ from: member.id }) },
      { label: t.teams.page.beside, icon: <PlusIcon />, run: () => startAdding({ beside: member.id }) },
      { label: words.remove, icon: <RemoveIcon />, run: () => { change(withoutMember(draft, member.id)); setOpen(null); }, danger: true },
    ];
  };

  return (
    <FlowContext.Provider value={{ ...props, drawn, setOpen, vertical: upright, frame, editFrame, heights, adding, setAdding: startAdding, hovered, setHovered, toFlow, ready, koAsked, setKoAsked }}>
      <section className="cp-flow" aria-label={words.label} data-run={run ? true : undefined} data-vertical={upright || undefined}>
        <div className="cp-flow__canvas" ref={canvas} onKeyDown={(event) => {
          const id = event.key === 'Enter' && event.target instanceof HTMLElement ? event.target.closest<HTMLElement>('.react-flow__node')?.dataset.id : undefined;
          if (!id || WITHOUT_PANEL.has(id)) return;
          // on a run's card itself, not on a button it holds. Kept from the keypress: what opens focuses a button, which it would press
          if (run) { if ((event.target as HTMLElement).classList.contains('react-flow__node')) { event.preventDefault(); props.onOpen?.(id); } }
          else if (manages) setOpen(inviterOf(id) ?? id);
        }}>
          <ReactFlow
            nodes={nodes} edges={shownEdges} nodeTypes={nodeTypes} edgeTypes={edgeTypes}
            onNodesChange={onNodesChange} onEdgesChange={onEdgesChange} onConnect={connect}
            isValidConnection={(connection) => linked(connection) !== null}
            onNodeDragStop={(_, node) => change(placeUpright(draft, node.id, { x: Math.round(node.position.x), y: Math.round(node.position.y) }))}
            nodesConnectable={manages} connectOnClick={false} deleteKeyCode={manages ? ['Backspace', 'Delete'] : null} snapToGrid snapGrid={[20, 20]}
            onInit={() => setReady(true)} fitView={!!run} fitViewOptions={{ padding: FIT_PADDING, maxZoom: 1 }} minZoom={0.3} maxZoom={1.5} panOnScroll zoomOnScroll={false} zoomOnPinch zoomOnDoubleClick={false}
            proOptions={{ hideAttribution: true }} connectionRadius={28} elevateEdgesOnSelect={false}
            onConnectEnd={(event, state) => dropped(canvas.current, event, state)}
            onNodeClick={(event, node) => {
              if (WITHOUT_PANEL.has(node.id)) return;
              if (run) { props.onOpen?.(node.id); return; }
              if (!manages) return;
              setOpen(inviterOf(node.id) ?? node.id);
              if ((event.target as Element).closest('[data-out="ko"]')) setKoAsked(node.id);
            }}
            onPaneClick={() => { setOpen(null); setAdding(null); props.onGround?.(); }}
            onPaneContextMenu={(event) => { if (!manages) return; event.preventDefault(); const spot = toFlow.current({ x: event.clientX, y: event.clientY }); startAdding({ spot: { x: Math.round(spot.x), y: Math.round(spot.y) } }); }}
            onNodeContextMenu={(event, node) => { if (manages && !run && !WITHOUT_PANEL.has(node.id)) openAt({ kind: onGate(event) ? 'wait' : 'step', id: inviterOf(node.id) ?? node.id }, event); }}
            onEdgeContextMenu={(event, edge) => { if (!manages || run) return; if (onGate(event)) openAt({ kind: 'wait', id: edge.target }, event); else if (edge.deletable) openAt({ kind: 'link', id: edge.id, from: edge.source, to: edge.target }, event); }}
            onEdgeMouseEnter={(_, edge) => { if (manages && !inviterOf(edge.source) && !inviterOf(edge.target)) setHovered(edge.id); }}
            onEdgeMouseLeave={() => setHovered(null)}
          >
            <FlowTools canvas={canvas} />
            {run && <RunPanel run={run} draft={draft} />}
          </ReactFlow>
          {menu && <ContextMenu key={menu.id} menu={menu} label={words.label} onClose={closeMenu}><MenuItems items={flowItems(menu.target)} close={closeMenu} /></ContextMenu>}
          {props.prompt && <div className="cp-flow__prompt">{props.prompt}</div>}
        </div>
        {manages && adding ? <AddPanel /> : manages && props.open ? <Inspector key={props.open} /> : props.side}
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

export function RunFlow({ run, team, face, onOpen, upright, onGo }: { run: TeamRun; team?: Team; face: Flow['face']; onOpen: (id: string) => void; upright?: boolean; onGo?: (id: string) => void }) {
  const draft = useMemo<TeamInput>(() => {
    const plan = run.crew ?? team;
    return {
      ...DEFAULT_TEAM, name: run.teamName, cwd: plan?.cwd ?? '', permissionMode: plan?.permissionMode ?? DEFAULT_TEAM.permissionMode,
      lead: plan?.lead ?? { ...DEFAULT_TEAM.lead, name: run.leadName ?? '' }, members: plan?.members ?? [], ...(team?.start ? { start: team.start } : {}),
    };
  }, [run.crew, run.teamName, run.leadName, team]);
  return <TeamFlow draft={draft} change={NOOP} history={FROZEN} face={face} manages={false} open={null} setOpen={NOOP} onAgent={NOOP} run={run} onOpen={onOpen} upright={upright} onGo={onGo} />;
}

/** What a link of a run shows: a light to who just took over, green once its work is handed in. */
function passed(run: TeamRun, team: Pick<TeamInput, 'members'>, source: string, targets: readonly string[]): LinkState {
  const of = (id: string) => run.members.find((member) => member.memberId === id);
  const from = of(source);
  if (source !== FLOW_START && from && (from.step !== 'done' || from.verdict === 'ko')) return 'rest';
  const next = targets.flatMap((id) => of(id) ?? []);
  if (next.some((member) => member.step === 'started' || asksUser(run, member, team))) return 'run';
  return next.length > 0 && next.every((member) => member.step === 'done') ? 'done' : 'rest';
}

const isTyping = (target: HTMLElement | null) => !!target && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

function duplicated(team: TeamInput, source: TeamMember) {
  const copy = { ...source, ...newMember(team, freeName(team, source.name)), ...(source.agent ? { agent: source.agent } : {}), job: source.job, command: source.command, prompt: source.prompt, model: source.model, effort: source.effort, after: [...source.after], afterAny: source.afterAny, ...(source.finish ? { finish: source.finish } : { finish: undefined }), spot: source.spot ? { x: source.spot.x + 40, y: source.spot.y + 100 } : undefined };
  return { team: { ...team, members: [...team.members, copy] }, id: copy.id };
}

const jobOf = (member: TeamMember, agents: readonly LibraryAgent[]) => agentOf(agents, member.agent)?.role || member.job;
const shownJob = (member: TeamMember, agents: readonly LibraryAgent[]) => {
  const job = jobOf(member, agents).trim();
  return job && !member.name.toLowerCase().startsWith(job.toLowerCase()) ? job : null;
};

/** What a session of the pipeline starts without, one list a kind. */
function OffLists({ restrict = NO_RESTRICT, onChange }: { restrict?: TriggerRestrict; onChange: (next: TriggerRestrict) => void }) {
  const fields = t.automata.triggers.fields;
  const off = (next: Partial<TriggerRestrict>) => onChange({ ...restrict, ...next });
  return (
    <>
      <div className="cp-flow__field"><span>{fields.pluginsOff}</span><LinesField value={restrict.plugins} label={fields.pluginsOff} placeholder="*" onChange={(plugins) => off({ plugins })} /></div>
      <div className="cp-flow__field"><span>{fields.serversOff}</span><LinesField value={restrict.mcpServers} label={fields.serversOff} placeholder="github" onChange={(mcpServers) => off({ mcpServers })} /></div>
      <div className="cp-flow__field"><span>{fields.skillsOff}</span><LinesField value={restrict.skills} label={fields.skillsOff} placeholder="deploy" onChange={(skills) => off({ skills })} /></div>
      <div className="cp-flow__field"><span>{fields.toolsOff}</span><LinesField value={restrict.tools ?? []} label={fields.toolsOff} placeholder="Workflow" onChange={(tools) => off({ tools })} /></div>
    </>
  );
}

/** A member's own run settings, as a trigger's: its Claude Code role, its folder, its rules and what it starts without. */
function RunSettings({ member, agent, teamFolder, edit }: { member: TeamMember; agent: WorkerCli | 'claude'; teamFolder: string; edit: (changes: Partial<TeamMember>) => void }) {
  const words = t.teams.flow;
  const fields = t.automata.triggers.fields;
  return (
    <details className="cp-flow__more" open={!!(member.role || member.cwd || member.allowedTools?.length || member.restrict)}>
      <summary><ChevronRightIcon />{words.runSettings}</summary>
      <label><span>{fields.role}</span><input value={member.role ?? ''} maxLength={64} placeholder="reviewer" spellCheck={false} onChange={(e) => edit({ role: e.target.value.trim() || undefined })} /></label>
      {!providerCan(agent, 'roles') && <p className="cp-flow__note">{fields.roleAgentNote}</p>}
      <label><span>{words.folder}</span><input value={member.cwd ?? ''} placeholder={teamFolder} spellCheck={false} onChange={(e) => edit({ cwd: e.target.value.trim() || undefined })} /></label>
      <div className="cp-flow__field"><span>{fields.rules}</span><LinesField value={member.allowedTools ?? []} label={fields.rules} placeholder={fields.rulesPlaceholder} onChange={(rules) => edit({ allowedTools: rules.length ? rules : undefined })} /></div>
      {providerCan(agent, 'restrict') && <OffLists restrict={member.restrict} onChange={(restrict) => edit({ restrict })} />}
    </details>
  );
}

function RunTab({ chosen, empty, member, pipelineMode, edit, teamFolder }: {
  /** the lead, or the member itself */ chosen: TeamLead | TeamMember; empty?: string; member?: TeamMember; pipelineMode?: PermissionMode; edit: (changes: Partial<TeamMember>) => void; teamFolder: string;
}) {
  const { model, effort, restrict, account, provider } = chosen;
  const accounts = useSessions((s) => s.accounts);
  const agent = useCrewAgent(chosen);
  const agentsFound = useOffersAgents(agent === 'claude' ? undefined : agent);
  const words = t.teams.pipes;
  const flow = t.teams.flow;
  const efforts = t.composer.tune;
  const runOptions = useRunOptions(agent);
  const steps: (Effort | '')[] = ['', ...runOptions.efforts];
  const mode = member?.permissionMode ?? pipelineMode;
  return (
    <div className="cp-flow__edit cp-tune cp-pipes__run" data-effort={effort || 'auto'} data-ultracode={member?.ultracode || undefined}>
      {agentsFound && (
        <div className="cp-flow__field">
          <span>{t.composer.tune.provider}</span>
          <CrewAgentSelect chosen={provider} agent={agent} onChange={(next) => edit({ ...(member?.recruit ? { recruit: { ...member.recruit, models: [] } } : {}), ...(next === 'claude' ? {} : { effort: '', account: undefined, fastMode: undefined, ultracode: undefined, restrict: undefined }), provider: next, model: '' })} />
        </div>
      )}
      {member && accounts.length > 1 && providerCan(agent, 'account') && (
        <div className="cp-flow__field">
          <span>{words.accountField}</span>
          <AccountMenu field value={account ?? ''} inherit={flow.runsOnPipeline} heading={flow.runsOn} label={(name) => `${flow.runsOn}: ${name}`} onChange={(next) => edit({ account: next || undefined })} />
        </div>
      )}
      <div className="cp-flow__field">
        <span>{words.model}</span>
        {agent !== 'claude' ? <AgentModel provider={agent} value={model} onChange={(next) => edit({ model: next, ...(next ? { provider: agent } : {}) })} /> : <ModelChoice value={model} account={account} empty={empty} onChange={(next) => edit({ model: next })} />}
      </div>
      {runOptions.efforts.length > 0 && (
      <div className="cp-flow__field">
        <span>{words.effort}</span>
        <div className="cp-segmented cp-pipes__choices" data-count={steps.length} data-mono role="group" aria-label={words.effort}>
          {steps.map((step) => (
            <button key={step || 'auto'} type="button" aria-pressed={step === effort} onClick={() => edit({ effort: step })}>{step ? efforts.efforts[step].split(' ')[0] : efforts.defaultEffort}</button>
          ))}
        </div>
      </div>
      )}
      {member && mode && (
        <div className="cp-flow__field">
          <span>{words.permissions}</span>
          <div className="cp-segmented cp-pipes__choices" data-count={PERMISSION_MODES.length} role="group" aria-label={words.permissions}>
            {PERMISSION_MODES.map((each) => (
              <button key={each} type="button" aria-pressed={mode === each} title={modeLabel(each)} onClick={() => edit({ permissionMode: each === pipelineMode ? undefined : each })}>{words.modes[each]}</button>
            ))}
          </div>
          {!member.permissionMode && pipelineMode && <p className="cp-flow__note">{words.modeOfPipeline(modeLabel(pipelineMode, 'short'))}</p>}
        </div>
      )}
      {member && (
        <>
          {runOptions.fast && (
          <label className="cp-tune__switch cp-fast cp-pipes__switch" data-on={member.fastMode || undefined}>
            <span><FastIcon /><strong>{words.fast}</strong></span>
            <input type="checkbox" role="switch" checked={!!member.fastMode} aria-checked={!!member.fastMode} onChange={(e) => edit({ fastMode: e.target.checked || undefined })} />
          </label>
          )}
          {providerCan(agent, 'ultracode') && (
          <label className="cp-tune__switch cp-ultracode cp-pipes__switch" data-on={member.ultracode || undefined}>
            <span><UltracodeIcon /><strong>{words.ultracode}</strong></span>
            <input type="checkbox" role="switch" checked={!!member.ultracode} aria-checked={!!member.ultracode} onChange={(e) => edit({ ultracode: e.target.checked || undefined })} />
          </label>
          )}
          <RunSettings member={member} agent={agent} teamFolder={teamFolder} edit={edit} />
        </>
      )}
      {!member && providerCan(agent, 'restrict') && (
        <details className="cp-flow__more" open={!!restrict}>
          <summary><ChevronRightIcon />{t.automata.triggers.groups.restrict}</summary>
          <OffLists restrict={restrict} onChange={(next) => edit({ restrict: next })} />
        </details>
      )}
      <p className="cp-pipes__note"><InfoIcon />{member ? words.launchNote : words.leadNote}</p>
    </div>
  );
}

function ModelChoice({ value, account, empty, onChange }: { value: string; account?: string; empty?: string; onChange: (model: string) => void }) {
  const options = useModelOptions(account);
  const words = t.teams.pipes;
  const sorted = [...options.filter(([model]) => !model), ...options.filter(([model]) => model)];
  return (
    <div className="cp-segmented cp-pipes__choices" data-count={sorted.length + (value && !options.some(([model]) => model === value) ? 1 : 0)} role="group" aria-label={words.model}>
      {sorted.map(([model, label]) => <button key={model || 'default'} type="button" aria-pressed={value === model} title={!model && empty ? empty : label} onClick={() => onChange(model)}>{model ? label : words.modelDefault}</button>)}
      {value && !options.some(([model]) => model === value) && <button type="button" aria-pressed="true">{value}</button>}
    </div>
  );
}

function useModelOptions(account?: string) {
  const api = useSessions((s) => (account ? s.accounts.find((each) => each.id === (account === 'main' ? MAIN_ACCOUNT : account))?.api : undefined));
  return api && !runsClaude(api) ? [...keyModels(api.models), ['', t.session.models.default] as const] : models();
}

function commandHint(member: TeamMember, agents: readonly LibraryAgent[]) {
  const agent = agentOf(agents, member.agent);
  const skill = agent?.skills[0];
  return agent && skill ? t.teams.flow.commandOf(agent.name, skill) : t.teams.agentCommandPlaceholder;
}

function dropped(element: HTMLElement | null, event: MouseEvent | TouchEvent, state: FinalConnectionState) {
  if (!element || state.isValid || !state.fromNode || state.fromHandle?.type !== 'source') return;
  const point = 'changedTouches' in event ? event.changedTouches[0] : event;
  // near a dot, the step of that dot; else the block under the pointer, wherever on it
  const under = document.elementsFromPoint(point.clientX, point.clientY).map((each) => each.closest<HTMLElement>('.react-flow__node')).find((node) => node && element.contains(node));
  const id = state.toNode?.id ?? under?.dataset.id;
  const over = id === FLOW_ADD || id === FLOW_GHOST ? undefined : id;
  element.dispatchEvent(new CustomEvent('flow-drop', { detail: { from: state.fromNode.id, ko: state.fromHandle.id === 'ko', over, x: point.clientX, y: point.clientY } }));
}

function unlink(team: TeamInput, ids: readonly string[]): TeamInput {
  const routes = ids.filter((id) => id.startsWith(KO_EDGE)).map((id) => id.slice(KO_EDGE.length).split('>'));
  const routed = routes.reduce((next, [from, to]) => unlinkKo(next, from, to), team);
  const pairs = ids.filter((id) => !id.startsWith(KO_EDGE)).map((id) => id.split('>'));
  return { ...routed, members: routed.members.map((member) => ({ ...member, after: member.after.filter((other) => !pairs.some(([from, to]) => from === other && to === member.id)) })) };
}

function FlowTools({ canvas }: { canvas: RefObject<HTMLDivElement | null> }) {
  const { draft, change, manages, setOpen, history, adding, heights, run, vertical, frame, editFrame, toFlow, ready } = useFlow();
  const { zoomIn, zoomOut, screenToFlowPosition, setViewport, setCenter, getZoom, getViewport } = useReactFlow();
  const words = t.teams.flow;
  toFlow.current = screenToFlowPosition;
  // why the last drop made no link: said until the pipeline changes, or for a few seconds
  const [refused, setRefused] = useState<{ why: LinkRefusal; on: TeamInput } | null>(null);
  useEffect(() => {
    if (!refused) return;
    const timer = setTimeout(() => setRefused(null), REFUSAL_MS);
    return () => clearTimeout(timer);
  }, [refused]);
  useEffect(() => {
    const element = canvas.current;
    if (!element || !manages) return;
    const drop = (event: Event) => {
      const detail = (event as CustomEvent<{ from: string; ko: boolean; over?: string; x: number; y: number }>).detail;
      const link = detail.ko ? linkKo : linkAfter;
      if (detail.over) {
        if (detail.over === detail.from) return;
        const why = linkRefusal(draft, detail.from, detail.over, detail.ko);
        if (why) setRefused({ why, on: draft });
        else change(link(draft, detail.from, detail.over)!);
        return;
      }
      const spot = screenToFlowPosition({ x: detail.x, y: detail.y });
      const member = { ...newMember(draft, t.teams.newAgent(draft.members.length + 1)), spot: { x: Math.round(spot.x), y: Math.round(spot.y - 28) } };
      const added = { ...draft, members: [...draft.members, member] };
      change(link(added, detail.from, member.id) ?? added);
      setOpen(member.id);
    };
    element.addEventListener('flow-drop', drop);
    return () => element.removeEventListener('flow-drop', drop);
  }, [canvas, manages, draft, change, setOpen, screenToFlowPosition]);
  const placed = useRef(false);
  const width = useRef(0);
  const canvasWidth = editFrame?.size.width ?? 0;
  useEffect(() => {
    const previous = width.current;
    width.current = canvasWidth;
    if (!previous || !canvasWidth || previous === canvasWidth || !placed.current) return;
    const view = getViewport();
    void setViewport({ ...view, x: Math.round(view.x + (canvasWidth - previous) / 2) });
  }, [canvasWidth, getViewport, setViewport]);
  useEffect(() => {
    if (!editFrame || !ready || placed.current) return;
    const shown = requestAnimationFrame(() => { placed.current = true; void setViewport(editViewport(editFrame.bounds, editFrame.size)); });
    return () => cancelAnimationFrame(shown);
  }, [editFrame, ready, setViewport]);
  const placeRun = () => {
    if (frame) void setViewport(runViewport(frame.bounds, frame.size));
    else if (editFrame) void setViewport(editViewport(editFrame.bounds, editFrame.size), { duration: 200 });
  };
  const ghost = adding ? ghostSpot(draft, adding, heights) : null;
  const ghostKey = ghost ? `${ghost.x}:${ghost.y}` : '';
  useEffect(() => {
    if (!ghostKey) return;
    const [x, y] = ghostKey.split(':').map(Number);
    const timer = setTimeout(() => { void setCenter(x + NODE_SIZE.width / 2, y + NODE_SIZE.height / 2, { zoom: getZoom(), duration: 200 }); }, HANDLE_SETTLE_MS);
    return () => clearTimeout(timer);
  }, [ghostKey, setCenter, getZoom]);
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
  return (
    <>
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
        <button type="button" className="cp-icon-button" aria-label={words.fit} title={words.fit} onClick={placeRun}><FitIcon /></button>
      </Panel>
      {/* mounted while editing, so that a screen reader hears what appears in it */}
      {manages && <Panel position="bottom-left" className="cp-flow__hint" role="status">{refused?.on === draft ? words.linkRefused[refused.why] : null}</Panel>}
    </>
  );
}

/** The agents one member added, at work together: one link reaches them all, one leaves them. */
function RecruitsGroup({ id }: NodeProps) {
  const { drawn, run } = useFlow();
  const recruits = recruitsIn(drawn.members, id);
  const agent = recruits[0]?.agent;
  const kind = useSessions((s) => agentOf(s.agents, agent)?.name) ?? (agent ? run?.crew?.agents[agent]?.name : undefined) ?? '';
  return (
    <div className="cp-flow__group">
      <Handle type="target" position={Position.Top} className="cp-flow__handle" isConnectable={false} />
      <span>{t.teams.flow.recruitsGroup(recruits.length, kind)}</span>
      <Handle type="source" id="ok" position={Position.Bottom} className="cp-flow__handle" isConnectable={false} />
    </div>
  );
}

/** The agents a member may add once it has split the work: their card holds the place they will take. */
function RecruitsNode({ id }: NodeProps) {
  const { draft, manages, vertical, open } = useFlow();
  const agents = useSessions((s) => s.agents);
  const inviter = inviterOf(id);
  const recruit = draft.members.find((each) => each.id === inviter)?.recruit;
  if (!inviter || !recruit) return null;
  const words = t.teams.flow;
  const name = words.recruitsCard(agentOf(agents, recruit.agent)?.name ?? '');
  return (
    <div className="cp-flow__add">
      <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" isConnectable={false} />
      <div className="cp-flow__add-card cp-flow__recruits" data-open={open === inviter || undefined} title={manages ? words.recruit : undefined}>
        <span className="cp-flow__add-icon"><CrewIcon /></span>
        <span className="cp-flow__text"><b title={name}>{name}</b><small>{words.recruitsMost(recruit.max)}</small></span>
      </div>
      <Handle type="source" id="ok" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" isConnectable={false} />
      <GrowButton from={inviter} />
    </div>
  );
}

type Picked = { id: string; name: string } | null;

function ghostSpot(team: TeamInput, adding: AddAt, heights: ReadonlyMap<string, number>): TeamSpot {
  if (adding.spot) return adding.spot;
  const probe = newMember(team, '');
  const placed = adding.beside ? addBeside(team, adding.beside, probe) : adding.from && adding.to ? insertBetween(team, adding.from, adding.to, probe) : adding.from ? addAfter(team, adding.from, probe) : { ...team, members: [...team.members, probe] };
  return editSpots(withRecruitPlaces(placed), heights).get(probe.id) ?? { x: 0, y: 0 };
}

function editSpots(team: TeamInput, heights: ReadonlyMap<string, number>): Map<string, TeamSpot> {
  const spots = spreadRows(uprightSpots(team, EDIT_SIZE), heights, EDIT_SIZE);
  if (team.uprightStart) spots.set(FLOW_START, team.uprightStart);
  if (team.lead.uprightSpot) spots.set(LEAD, team.lead.uprightSpot);
  for (const member of team.members) if (member.uprightSpot) spots.set(member.id, member.uprightSpot);
  const start = spots.get(FLOW_START)!;
  spots.set(FLOW_ADD, { x: start.x, y: start.y + NODE_SIZE.start + 28 });
  return spots;
}

/** The agent a lead or a step works on, as the server starts it. */
function useCrewAgent(chosen: TeamLead | TeamMember): WorkerCli | 'claude' {
  return useSessions((s) => crewAgentOf(chosen, s, 'agent' in chosen ? agentOf(s.agents, chosen.agent)?.model : ''));
}

const memberOf = (team: TeamInput, agent: Picked): TeamMember => ({ ...newMember(team, freeName(team, agent?.name ?? t.teams.newAgent(team.members.length + 1))), ...(agent ? { agent: agent.id } : {}) });

/** A member on another agent: the agent, then its model when one is chosen. */
function ProviderBadge({ provider, model }: { provider: WorkerCli | 'claude'; model: string }) {
  const preferences = useSessions((s) => s.preferences);
  const name = agentName(provider, preferences);
  return <span className="cp-pipes__badge" data-provider={provider} title={model ? `${name} · ${model}` : name}>{model ? `${name} · ${model}` : name}</span>;
}

const modelName = (model: string) => models().find(([value]) => value && value === model)?.[1] ?? model;

export function ModelBadge({ model }: { model: string }) {
  if (!model) return <span className="cp-pipes__badge" title={t.teams.pipes.modelDefault}>{t.teams.pipes.modelDefault}</span>;
  const label = modelName(model);
  return <span className="cp-pipes__badge" data-model={model} title={label}>{label}</span>;
}

export function AgentPick({ agent, onPick, first = false }: { agent: LibraryAgent; onPick: () => void; first?: boolean }) {
  return (
    <button type="button" role="menuitem" className="cp-pipes__pick" onClick={onPick}>
      <AgentMark name={agent.name} about={[agent.role]} />
      <span><b>{agent.name}</b></span>
      <ModelBadge model={agent.model} />
      {first && <kbd className="cp-kbd">↵</kbd>}
    </button>
  );
}

function AddPanel() {
  const { draft, change, setOpen, adding, setAdding } = useFlow();
  const agents = useSessions((s) => s.agents);
  const [query, setQuery] = useState('');
  if (!adding) return null;
  const words = t.teams.flow;
  const own = t.teams.pipes.add;
  const nameOf = (id?: string) => (id === FLOW_START ? words.start : draft.members.find((each) => each.id === id)?.name ?? '');
  const where = adding.beside ? own.beside(nameOf(adding.beside)) : adding.from && adding.to ? own.between(nameOf(adding.from), nameOf(adding.to)) : adding.from && adding.from !== FLOW_START ? own.after(nameOf(adding.from)) : own.anywhere;
  const target = adding.to ? draft.members.find((each) => each.id === adding.to) : undefined;
  const wanted = query.trim().toLowerCase();
  const shown = agents.filter((agent) => !wanted || agent.name.toLowerCase().includes(wanted) || agent.role?.toLowerCase().includes(wanted));
  const add = (member: TeamMember) => {
    if (adding.beside) change(addBeside(draft, adding.beside, member));
    else if (adding.from && adding.to) change(insertBetween(draft, adding.from, adding.to, member));
    else if (adding.from) change(addAfter(draft, adding.from, member));
    else change({ ...draft, members: [...draft.members, adding.spot ? { ...member, spot: adding.spot } : member] });
    setOpen(member.id);
  };
  const pick = (agent: Picked) => add(memberOf(draft, agent));
  const create = () => {
    const made = blankAgent(freeAgentName(agents, t.teams.agents.newName));
    if (useSessions.getState().saveAgent(made)) pick(made);
  };
  const wait = (kind: TeamWait['kind']) => { if (!target) return; change(withWait(draft, target.id, newWait(draft, target.id, kind))); setAdding(null); setOpen(`${PAUSE_PREFIX}${target.id}`); };
  const provided = shown.filter((agent) => agent.preset);
  const mine = shown.filter((agent) => !agent.preset);
  return (
    <aside className="cp-flow__inspector cp-pipes__add" aria-label={own.title}>
      <header>
        <button type="button" className="cp-icon-button cp-flow__back" aria-label={words.back} title={words.back} onClick={() => setAdding(null)}><BackIcon /></button>
        <span className="cp-flow__wait-icon"><CrewIcon /></span>
        <span><b>{own.title}</b><small>{where}</small></span>
      </header>
      <div className="cp-flow__edit" role="menu" aria-label={words.pick}>
        <label className="cp-flow__menu-search">
          <SearchIcon />
          <input autoFocus value={query} placeholder={own.search} aria-label={own.search} onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => { if (e.key === 'Enter' && shown[0]) { e.preventDefault(); pick(shown[0]); } }} />
        </label>
        {target && !target.wait && !wanted && (
          <>
            <p className="cp-flow__menu-group">{words.waitTitle}</p>
            {WAIT_KINDS.map((kind) => {
              const Shape = WAIT_ICONS[kind];
              return (
                <button key={kind} type="button" role="menuitem" className="cp-flow__menu-pause" data-kind={kind} onClick={() => wait(kind)}>
                  <Shape /><span><b>{words.waitKinds[kind]}</b><small>{words.waitHints[kind]}</small></span>
                </button>
              );
            })}
          </>
        )}
        {provided.length > 0 && <p className="cp-flow__menu-group">{own.provided}</p>}
        {provided.map((agent) => <AgentPick key={agent.id} agent={agent} first={agent === shown[0]} onPick={() => pick(agent)} />)}
        {mine.length > 0 && <p className="cp-flow__menu-group">{own.mine}</p>}
        {mine.map((agent) => <AgentPick key={agent.id} agent={agent} first={agent === shown[0]} onPick={() => pick(agent)} />)}
        {!wanted && <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={() => pick(null)}><PlusIcon /><span><b>{words.noAgent}</b><small>{words.noAgentHint}</small></span></button>}
        {!wanted && <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={() => add(newScriptStep(draft, freeName(draft, words.script)))}><TerminalIcon /><span><b>{words.script}</b><small>{words.scriptHint}</small></span></button>}
        <button type="button" className="cp-button cp-pipes__create" onClick={create}><PlusIcon />{own.create}</button>
      </div>
    </aside>
  );
}

function GhostNode() {
  const { vertical } = useFlow();
  const words = t.teams.pipes.add;
  return (
    <div className="cp-flow__node cp-pipes__ghost" aria-hidden="true">
      <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" isConnectable={false} />
      <CrewIcon />
      <b>{words.ghost}</b>
      <small>{words.ghostHint}</small>
    </div>
  );
}

type StepEdit = (changes: Partial<TeamMember>) => void;

const RECRUIT_MODELS = ['opus', 'sonnet'];

/** Whether an agent may add others to a run, how many, on what models and what each of them is. */
function Recruiting({ member }: { member: TeamMember }) {
  const { draft, change } = useFlow();
  const agents = useSessions((s) => s.agents);
  const agent = useCrewAgent(member);
  const options = useModelOptions(member.account).filter(([model]) => model);
  const words = t.teams.flow;
  const { recruit } = member;
  const room = MAX_MEMBERS - placesTaken(draft.members) + (recruit?.max ?? 0);
  const set = (next: TeamRecruit | undefined) => change(withRecruit(draft, member.id, next));
  const turn = (on: boolean) => set(on ? { max: Math.min(room, DEFAULT_RECRUITS), models: agent !== 'claude' ? [] : RECRUIT_MODELS.filter((model) => options.some(([each]) => each === model)), ...(agents[0] ? { agent: agents[0].id } : {}) } : undefined);
  const chosen = recruit?.models ?? [];
  const offered = [...options, ...chosen.filter((model) => !options.some(([each]) => each === model)).map((model) => [model, model] as const)];
  return (
    <fieldset className="cp-flow__starts cp-flow__recruit">
      <label className="cp-tune__switch">
        <strong>{words.recruit}</strong>
        <input type="checkbox" role="switch" checked={!!recruit} aria-checked={!!recruit} disabled={!recruit && room < 1} onChange={(e) => turn(e.target.checked)} />
      </label>
      <p className="cp-flow__note">{!recruit && room < 1 ? words.recruitFull : words.recruitHint}</p>
      {recruit && (
        <>
          <div className="cp-flow__field">
            <span>{words.recruitMost}</span>
            <div className="cp-segmented cp-pipes__choices" data-count={MAX_RECRUITS} role="group" aria-label={words.recruitMost}>
              {Array.from({ length: MAX_RECRUITS }, (_, at) => at + 1).map((count) => (
                <button key={count} type="button" aria-pressed={recruit.max === count} disabled={count > room} title={count > room ? words.recruitFull : undefined} onClick={() => set({ ...recruit, max: count })}>{count}</button>
              ))}
            </div>
          </div>
          {agent === 'claude' && (
            <div className="cp-flow__field">
              <span>{words.recruitModels}</span>
              <div className="cp-segmented cp-pipes__choices" data-count={offered.length} role="group" aria-label={words.recruitModels}>
                {offered.map(([model, label]) => (
                  <button key={model} type="button" aria-pressed={chosen.includes(model)} title={label} onClick={() => set({ ...recruit, models: chosen.includes(model) ? chosen.filter((each) => each !== model) : [...chosen, model] })}>{label}</button>
                ))}
              </div>
              <p className="cp-flow__note">{chosen.length ? words.recruitModelsHint : words.recruitModelsNone}</p>
            </div>
          )}
          <div className="cp-flow__field">
            <span>{words.recruitAgent}</span>
            <select value={recruit.agent ?? ''} aria-label={words.recruitAgent} onChange={(e) => set({ max: recruit.max, models: recruit.models, ...(e.target.value ? { agent: e.target.value } : {}) })}>
              <option value="">{words.noAgent}</option>
              {agents.map((each) => <option key={each.id} value={each.id}>{each.role && each.role !== each.name ? words.agentOption(each.name, each.role) : each.name}</option>)}
              {recruit.agent && !agentOf(agents, recruit.agent) && <option value={recruit.agent}>{words.missingAgent}</option>}
            </select>
          </div>
          <p className="cp-flow__note">{words.recruitNote}</p>
        </>
      )}
    </fieldset>
  );
}

/** What a step waits for before it starts, an agent's or a script's. */
function StartsWhen({ member, edit }: { member: TeamMember; edit: StepEdit }) {
  const { draft, change, face, setOpen } = useFlow();
  const words = t.teams;
  return (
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
                  {face(name, waited?.agent, 'sm')}<span>{name}</span>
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
                  {face(name, waited?.agent, 'sm')}<span>{name}</span>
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
  );
}

function OnKo({ member }: { member: TeamMember }) {
  const { draft, change, koAsked, setKoAsked } = useFlow();
  const [sending, setSending] = useState(false);
  // the order of the rows: a link moved to another step keeps its row, and the focus stays in it
  const [order, setOrder] = useState<string[]>([]);
  const group = useRef<HTMLFieldSetElement>(null);
  const words = t.teams.flow;
  const rank = (id: string) => (order.includes(id) ? order.indexOf(id) : order.length);
  const targets = draft.members.filter((each) => each.afterKo?.includes(member.id)).sort((one, other) => rank(one.id) - rank(other.id));
  const back = sending || targets.length > 0;
  const policy = koPolicyOf(member.onKo);
  useEffect(() => {
    if (koAsked !== member.id) return;
    group.current?.scrollIntoView({ block: 'nearest' });
    group.current?.querySelector<HTMLElement>('[aria-pressed="true"]')?.focus();
    setKoAsked(null);
  }, [koAsked, member.id, setKoAsked]);
  // the four choices are one: taking another drops the links, and one Undo brings them back
  const choose = (next: KoPolicy) => {
    const freed = targets.reduce((team, each) => unlinkKo(team, member.id, each.id), draft);
    setSending(false);
    change({ ...freed, members: freed.members.map((each) => (each.id === member.id ? { ...each, onKo: next === DEFAULT_KO ? undefined : next } : each)) });
  };
  const give = (old: string | undefined, to: string) => {
    const next = moveKo(draft, member.id, old, to);
    if (!next) return;
    setOrder(old ? targets.map((each) => (each.id === old ? to : each.id)) : [to]);
    change(next);
  };
  const remove = (target: string) => {
    setSending(false);
    change(unlinkKo(draft, member.id, target));
    setKoAsked(member.id);
  };
  return (
    <fieldset className="cp-flow__starts" ref={group}>
      <legend>{words.onKo}</legend>
      <div className="cp-segmented cp-flow__any cp-flow__ko" role="group" aria-label={words.onKo}>
        {KO_POLICIES.map((each) => (
          <button key={each} type="button" aria-pressed={!back && policy === each} onClick={() => choose(each)}>{words.koChoices[each]}</button>
        ))}
        <button type="button" aria-pressed={back} onClick={() => setSending(true)}>{words.koBack}</button>
      </div>
      {back && (
        <ul className="cp-flow__ko-links">
          {(targets.length ? targets : [undefined]).map((target, row) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: a row is a place: keyed by its step, picking another one would remount the list being used and lose the focus
            <KoLink key={row} member={member} target={target} taken={targets} onPick={(to) => give(target?.id, to)} onRemove={remove} />
          ))}
        </ul>
      )}
      <p className="cp-flow__note">{back ? words.koBackNote : words.koNotes[policy]}</p>
    </fieldset>
  );
}

/** One step that gets this one's KO, or the place to pick it. */
function KoLink({ member, target, taken, onPick, onRemove }: { member: TeamMember; target?: TeamMember; taken: readonly TeamMember[]; onPick: (to: string) => void; onRemove: (target: string) => void }) {
  const { draft } = useFlow();
  const words = t.teams.flow;
  // what may be picked is read without the link this row holds
  const free = target ? unlinkKo(draft, member.id, target.id) : draft;
  const offered = draft.members.filter((each) => each.id !== member.id && (each.id === target?.id || !taken.includes(each)));
  return (
    <li>
      <select aria-label={words.koTarget} value={target?.id ?? ''} onChange={(e) => onPick(e.target.value)}>
        {!target && <option value="" disabled>{words.koPick}</option>}
        {offered.map((each) => {
          const why = linkRefusal(free, member.id, each.id, true);
          return <option key={each.id} value={each.id} disabled={!!why}>{why ? words.koOption(each.name, words.linkRefused[why]) : each.name}</option>;
        })}
      </select>
      {target && <button type="button" className="cp-icon-button" aria-label={words.koUnlink(target.name)} title={words.koUnlink(target.name)} onClick={() => onRemove(target.id)}><CloseIcon /></button>}
    </li>
  );
}

/** A script step has no session: its command, its folder and its place in the flow. */
function ScriptStep({ member, script, edit }: { member: TeamMember; script: Script; edit: StepEdit }) {
  const { draft } = useFlow();
  const words = t.teams;
  return (
    <div className="cp-flow__edit">
      <label><span>{words.agentName}</span><input value={member.name} maxLength={40} onChange={(e) => edit({ name: e.target.value })} /></label>
      <ScriptFields key={member.id} value={script} onChange={(next) => edit({ script: next })} />
      <label><span>{words.flow.folder}</span><input value={member.cwd ?? ''} placeholder={draft.cwd} spellCheck={false} onChange={(e) => edit({ cwd: e.target.value.trim() || undefined })} /></label>
      <StartsWhen member={member} edit={edit} />
      <OnKo member={member} />
    </div>
  );
}

function Inspector() {
  const { draft, change, face, open, setOpen, onAgent, koAsked } = useFlow();
  const agents = useSessions((s) => s.agents);
  const words = t.teams;
  const [tab, setTab] = useState<'step' | 'run'>('step');
  if (koAsked && koAsked === open && tab !== 'step') setTab('step');
  if (!open) return null;
  if (open.startsWith(PAUSE_PREFIX)) return <WaitInspector id={open.slice(PAUSE_PREFIX.length)} />;
  const lead = draft.lead;
  const member = draft.members.find((each) => each.id === open);
  if (open !== LEAD && !member) return null;
  const edit = (changes: Partial<TeamMember>) => change({ ...draft, members: draft.members.map((each) => (each.id === open ? { ...each, ...changes } : each)) });
  const name = member ? member.name : lead.name || words.leadName;
  const chosen = agentOf(agents, member?.agent);
  let kind: string | null = words.flow.lead;
  if (member) kind = shownJob(member, agents);
  if (member?.script && !member.name.startsWith(words.flow.script)) kind = words.flow.script;
  const duplicate = (source: TeamMember) => {
    const { team, id } = duplicated(draft, source);
    change(team);
    setOpen(id);
  };
  return (
    <aside className="cp-flow__inspector">
      <header>
        <button type="button" className="cp-icon-button cp-flow__back" aria-label={t.teams.flow.back} title={t.teams.flow.back} onClick={() => setOpen(null)}><BackIcon /></button>
        {member ? face(member.name, member.agent) : face(lead.name)}
        <span><b>{name}</b>{kind && <small>{kind}</small>}</span>
        {member && (
          <>
            <button type="button" className="cp-icon-button cp-flow__duplicate-member" aria-label={words.flow.duplicate} title={`${words.flow.duplicate} (${shortcut('D')})`} onClick={() => duplicate(member)}><DuplicateIcon /></button>
            <button type="button" className="cp-icon-button cp-flow__remove-member" data-variant="danger" aria-label={words.flow.remove} title={words.flow.remove} onClick={() => { change(withoutMember(draft, member.id)); setOpen(null); }}><RemoveIcon /></button>
          </>
        )}
      </header>
      {member?.script && <ScriptStep member={member} script={member.script} edit={edit} />}
      {!member?.script && <Segmented className="cp-pipes__tabs" label={name} value={tab} onChange={setTab} items={(['step', 'run'] as const).map((each) => ({ key: each, label: words.pipes.tabs[each] }))} />}
      {!member?.script && (tab === 'run' ? (
        member
          ? <RunTab chosen={member} empty={chosen ? words.flow.modelOf(chosen.name) : undefined} member={member} pipelineMode={draft.permissionMode} edit={edit} teamFolder={draft.cwd} />
          : <RunTab chosen={lead} edit={({ id: _id, name: _name, ...changes }) => change({ ...draft, lead: { ...lead, ...changes } })} teamFolder={draft.cwd} />
      ) : member ? (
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
              {agents.map((each) => <option key={each.id} value={each.id}>{each.role && each.role !== each.name ? words.flow.agentOption(each.name, each.role) : each.name}</option>)}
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
          <StartsWhen member={member} edit={edit} />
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
          <OnKo member={member} />
          <Recruiting member={member} />
        </div>
      ) : (
        <div className="cp-flow__edit">
          <label><span>{words.leadName}</span><input value={lead.name} maxLength={40} onChange={(e) => change({ ...draft, lead: { ...lead, name: e.target.value } })} /></label>
          <label><span>{words.leadPrompt}</span><textarea rows={5} value={lead.prompt} placeholder={words.leadPromptPlaceholder} onChange={(e) => change({ ...draft, lead: { ...lead, prompt: e.target.value } })} /></label>
        </div>
      ))}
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
  const others = draft.members.filter((each) => !each.script && isDownstream(draft.members, each.id, id));
  return (
    <aside className="cp-flow__inspector">
      <header>
        <button type="button" className="cp-icon-button cp-flow__back" aria-label={words.back} title={words.back} onClick={() => setOpen(null)}><BackIcon /></button>
        <span className="cp-flow__wait-icon" data-kind={wait.kind}><Shape /></span>
        <span><b>{words.waitTitle}</b><small>{words.pauseBefore(member.name)}</small></span>
        <button type="button" className="cp-icon-button cp-flow__remove-member" data-variant="danger" aria-label={words.waitRemove} title={words.waitRemove} onClick={() => { change(withWait(draft, id, undefined)); setOpen(null); }}><RemoveIcon /></button>
      </header>
      <div className="cp-flow__edit">
        <div className="cp-segmented cp-flow__any cp-flow__kinds" role="group" aria-label={words.waitTitle}>
          {WAIT_KINDS.map((kind) => (
            <button key={kind} type="button" aria-pressed={wait.kind === kind} onClick={() => { if (kind !== wait.kind) set(newWait(draft, id, kind)); }}>{words.waitShort[kind]}</button>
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
        <p className="cp-flow__pause-next">{face(member.name, member.agent, 'sm')}{words.pauseThen(member.name)}</p>
      </div>
    </aside>
  );
}

function AddNode() {
  const { adding, setAdding, vertical } = useFlow();
  const words = t.teams.flow;
  return (
    <div className="cp-flow__add nodrag nopan">
      <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" isConnectable={false} />
      <button type="button" className="cp-flow__add-card" aria-expanded={!!adding} onClick={() => setAdding({ from: FLOW_START })}>
        <span className="cp-flow__add-icon"><PlusIcon /></span>
        <span className="cp-flow__text"><b>{words.firstAgent}</b><small>{words.empty}</small></span>
      </button>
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
      onClick={(e) => { e.stopPropagation(); setAdding({ from }); }}>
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
  const { draft, face, open, run } = useFlow();
  const words = t.teams;
  const lead = draft.lead;
  const expanded = open === LEAD;
  return (
    <div className="cp-flow__node" data-lead="true" data-selected={selected || undefined} data-open={expanded || undefined} title={run ? words.flow.openOf(lead.name) : undefined}>
      <div className="cp-flow__card">
        {face(lead.name, undefined, run ? 'md' : 'lg')}
        <span className="cp-flow__text"><b title={run ? undefined : lead.name}><ScrollingName className="cp-flow__name">{lead.name || words.flow.lead}</ScrollingName></b><small>{lead.name ? words.flow.lead : words.flow.unnamed}</small></span>
      </div>
    </div>
  );
}

function GoButtons({ member, onGo, onOpen }: { member: TeamRunMember; onGo: (id: string) => void; onOpen?: (id: string) => void }) {
  const words = t.teams.pipes;
  return (
    <span className="cp-pipes__go nodrag nopan">
      <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={(e) => { e.stopPropagation(); onGo(member.memberId); }}><PlayIcon />{words.go}</button>
      {member.sessionId && onOpen && <Tooltip text={words.openSession}><button type="button" className="cp-icon-button" data-size="small" aria-label={words.openSession} onClick={(e) => { e.stopPropagation(); onOpen(member.memberId); }}><MessageIcon /></button></Tooltip>}
    </span>
  );
}

/** The title of what opens from a step of a run: an agent's session, a script's result. */
export const openTitle = (step: { name: string; script?: unknown }) => (step.script === undefined ? t.teams.flow.openOf(step.name) : t.teams.flow.openScript(step.name));

function CommandLine({ command }: { command: string }) {
  const first = command.trim().split('\n')[0];
  return (
    <span className="cp-flow__role">
      {first ? <code className="cp-flow__command" title={command}>{first}</code> : <small>{t.teams.flow.noCommand}</small>}
    </span>
  );
}

function AgentNode({ id, selected }: NodeProps) {
  const { draft, drawn, face, open, manages, run, vertical, onGo, onOpen, setAdding } = useFlow();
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
  const sendsBack = draft.members.filter((each) => each.afterKo?.includes(id) && isDownstream(draft.members, each.id, id));
  const job = shownJob(member, agents);
  const said = member.command ? `/${member.command}` : job || undefined;
  const model = member.model || agentOf(agents, member.agent)?.model || '';
  const marked = !!model || member.ultracode || member.fastMode || !!member.provider;
  const heldBy = held.map((other) => draft.members.find((each) => each.id === other)?.name ?? other);
  const go = run && live && asksUser(run, live, draft) && !run.halted && onGo ? <GoButtons member={live} onGo={onGo} onOpen={onOpen} /> : null;
  return (
    <div className="cp-flow__node" data-ultracode={member.ultracode || undefined} data-outs={forwardKo ? 2 : 1} data-selected={selected || undefined} data-open={expanded || undefined} data-step={live?.step} data-ko={ko || undefined} data-asks={!!go || undefined} data-held={held.length > 0 || undefined} data-recruited={!!member.recruitedBy || undefined} title={run ? openTitle(member) : undefined}>
      {member.wait && !gateOnLink(drawn.members, drawn.members.find((each) => each.id === id) ?? member) ? <Gate member={member} wait={member.wait} live={live} /> : <Handle type="target" position={vertical ? Position.Top : Position.Left} className="cp-flow__handle" title={manages ? words.flow.linkTo : undefined} />}
      {run && anyMark && (
        <span className="cp-flow__marks">
          <span className="cp-flow__any-mark" title={words.flow.any}>{words.flow.anyMark}</span>
        </span>
      )}
      <div className="cp-flow__card">
        {face(member.name, member.agent, run ? 'md' : 'lg')}
        <span className="cp-flow__text">
          <b title={run ? undefined : member.name}><ScrollingName className="cp-flow__name">{member.name}</ScrollingName></b>
          {run && <RunFacts run={run} member={live} job={job} model={member.recruitedBy ? modelName(model) : ''} />}
          {!run && member.script && <CommandLine command={member.script.command} />}
          {!run && !member.script && (said || marked) && (
            <span className="cp-flow__role">
              {member.command ? <code className="cp-flow__command" title={said}>{said}</code> : job && <small title={job}>{job}</small>}
              {marked && (
                <span className="cp-pipes__marks">
                  {member.ultracode && <span className="cp-pipes__mark" data-kind="ultracode" title={words.pipes.ultracode}><UltracodeIcon /></span>}
                  {member.fastMode && <span className="cp-pipes__mark" data-kind="fast" title={words.pipes.fast}><FastIcon /></span>}
                  {member.provider ? <ProviderBadge provider={member.provider} model={member.model} /> : model && <ModelBadge model={model} />}
                </span>
              )}
            </span>
          )}
          {!run && anyMark && <span className="cp-flow__route"><MergeIcon /><span>{words.flow.any}</span></span>}
          {!run && sendsBack.length > 0 && (
            <span className="cp-flow__route" data-tone="ko" title={words.flow.koReturns(sendsBack.map((each) => each.name).join(', '))}>
              <TurnLeftIcon /><span>{words.flow.ifKo}</span>
              {sendsBack.map((each) => <Fragment key={each.id}>{face(each.name, each.agent, 'xs')}</Fragment>)}
              {sendsBack.length === 1 && <b>{sendsBack[0].name}</b>}
            </span>
          )}
          {!run && !sendsBack.length && policy !== 'halt' && <span className="cp-flow__route" data-tone="ko">{policy === 'lead' ? <LeadIcon /> : <NextIcon />}<span>{words.flow.koMarks[policy]}</span></span>}
        </span>
        {live && <RunStatus member={live} own={member} held={heldBy} />}
      </div>
      {live && <RunFoot standing={{ member: live, own: member, held: heldBy }} go={go} />}
      <Handle type="source" id="ok" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" data-out="ok" title={manages ? words.flow.okHandle : undefined} />
      {(manages || forwardKo) && <Handle type="source" id="ko" position={vertical ? Position.Bottom : Position.Right} className="cp-flow__handle" data-out="ko" title={manages ? words.flow.koHandle : undefined} />}
      {!member.recruit && <GrowButton from={id} />}
      {manages && !run && !member.recruitedBy && (
        <button type="button" className="cp-flow__beside nodrag nopan" aria-label={words.page.beside} title={words.page.beside} onClick={(e) => { e.stopPropagation(); setAdding({ beside: id }); }}><PlusIcon /></button>
      )}
      {(member.ultracode || (live?.step === 'started' && !ko && held.length === 0)) && <Fibre />}
    </div>
  );
}

type Standing = { member: TeamRunMember; own: TeamMember; held: string[] };

function useStanding({ member, own, held }: Standing) {
  const words = t.teams;
  // a script step has no turn: it runs
  const steps = own.script ? { ...words.run.steps, started: words.flow.running } : words.run.steps;
  const state = useSessions((s) => (member.sessionId ? s.sessions[member.sessionId]?.state : undefined));
  const idle = member.step === 'started' && own.finish === 'verdict' && !!state && !['work', 'starting', 'perm'].includes(state);
  return held.length ? { tone: 'held', icon: <LockIcon />, label: words.flow.held, title: words.flow.heldBy(held.join(', ')) }
    : member.skipped ? { tone: 'idle', icon: <NextIcon />, label: words.flow.skipped, title: words.flow.skipped }
    : member.step === 'done' ? (member.verdict === 'ko' ? { tone: 'ko', icon: <FailedIcon />, label: words.flow.ko } : { tone: 'ok', icon: <CheckIcon />, label: words.flow.ok })
    : member.step === 'started' && member.late ? { tone: 'ask', icon: <AlertIcon />, label: words.flow.late }
    : idle ? { tone: 'idle', icon: <PauseIcon />, label: words.flow.paused, title: words.flow.pausedHint }
    : member.step === 'started' ? { tone: 'work', icon: <StartingIcon />, label: steps.started }
    : member.step === 'ready' && own.wait && own.wait.kind !== 'you' ? { tone: 'wait', icon: <PauseIcon />, label: steps.waiting, title: words.flow.waitsOn(waitName(own.wait)) }
    : member.step === 'ready' || member.step === 'blocked' ? { tone: 'ask', icon: member.step === 'ready' ? <HandIcon /> : <AlertIcon />, label: steps[member.step] }
    : member.step === 'failed' ? { tone: 'ko', icon: <FailedIcon />, label: steps.failed }
    : member.step === 'interrupted' ? { tone: 'ko', icon: <PauseIcon />, label: steps.interrupted }
    : null;
}

function RunStatus(standing: Standing) {
  const shown = useStanding(standing);
  if (!shown) return null;
  return <span className="cp-flow__status" data-tone={shown.tone} title={'title' in shown ? shown.title : shown.label}>{shown.icon}<span>{shown.label}</span></span>;
}

function RunFacts({ run, member, job, model }: { run: TeamRun; member?: TeamRunMember; job: string | null; model: string }) {
  const now = useNow(30_000);
  const session = useSessions((s) => (member?.sessionId ? s.sessions[member.sessionId] : undefined));
  const { from, to } = member ? memberSpan(run, member, session) : {};
  const end = member?.step === 'started' ? now : to;
  const time = from !== undefined && end !== undefined && end > from ? formatDuration(end - from) : '';
  const kind = model || job;
  if (!kind && !time) return null;
  return <small className="cp-flow__facts" title={[job, model, time].filter(Boolean).join(' · ')}>{kind && <span>{kind}</span>}{time && <time>{time}</time>}</small>;
}

function RunFoot({ standing, go }: { standing: Standing; go: ReactNode }) {
  const { member, own } = standing;
  const session = useSessions((s) => (member.sessionId ? s.sessions[member.sessionId] : undefined));
  const shown = useStanding(standing);
  const ko = member.step === 'done' && member.verdict === 'ko';
  const said = ko ? member.reason ?? '' : lastSentence(session?.lastWords ?? session?.lastMessage ?? '');
  const recruited = !!own.recruitedBy;
  if (recruited && go) return <div className="cp-flow__foot">{go}</div>;
  const urgent = !go && (shown?.tone === 'ko' || shown?.tone === 'ask');
  const labelled = urgent || (recruited && !said);
  return (
    <>
      {(labelled || said) && (
        <div className="cp-flow__foot">
          {labelled && <b data-tone={urgent ? shown?.tone : undefined}>{shown?.label ?? t.teams.run.steps.waiting}</b>}
          {said && <p title={said}>{said}</p>}
        </div>
      )}
      {go}
    </>
  );
}

function RunPanel({ run, draft }: { run: TeamRun; draft: TeamInput }) {
  const words = t.teams.flow;
  const ko = run.feed?.findLast((post) => post.kind === 'ko');
  const holding = !!ko?.from && !koTakers(run.crew ?? draft, run.members, ko.from).length && run.members.some((member) => member.memberId === ko.from && member.verdict === 'ko');
  const status = useSessions((s) => runState(run, s.sessions, s.seen));
  const finished = run.members.length > 0 && run.members.every((member) => member.step === 'done' || member.step === 'failed');
  const failed = !finished && status === 'failed' ? failedMember(run) : undefined;
  const state = run.ended ? 'ended' : run.halted ? 'halted' : finished ? 'done' : failed ? 'stuck' : 'live';
  const label = failed ? t.teams.run.waitsFailed(draft.members.find((each) => each.id === failed.memberId)?.name ?? failed.name ?? failed.memberId) : words.liveStates[state];
  return (
    <Panel position="top-left" className="cp-flow__live">
      <span className="cp-flow__live-state" data-state={state}>{state === 'live' ? <StartingIcon /> : state === 'halted' ? <StopIcon /> : state === 'stuck' ? <FailedIcon /> : <CheckIcon />}{label}</span>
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
      <BaseEdge id={id} path={path} className={[data?.state && data.state !== 'rest' && `cp-flow__edge--${data.state}`, data?.start && 'cp-flow__edge--start', data?.ko && 'cp-flow__edge--ko', data?.route && 'cp-flow__edge--route', data?.ghost && 'cp-flow__edge--ghost'].filter(Boolean).join(' ')} />
      {data?.state === 'run' && <LinkLight path={path} />}
      {gated?.wait && gate && (
        <EdgeLabelRenderer>
          <div className="cp-flow__link-gate nodrag nopan" style={{ '--edge-x': `${gate.x}px`, '--edge-y': `${gate.y}px` } as CSSProperties}>
            <Gate member={gated} wait={gated.wait} live={run?.members.find((each) => each.memberId === gated.id)} linked />
          </div>
        </EdgeLabelRenderer>
      )}
      {manages && !run && !data?.ghost && !data?.route && !inviterOf(source) && !inviterOf(target) && target !== FLOW_ADD && (
        <EdgeLabelRenderer>
          <button type="button" className="cp-flow__insert nodrag nopan" data-lit={hovered === id || undefined} data-gated={!!gated || undefined} aria-label={t.teams.flow.insert} title={t.teams.flow.insert}
            style={{ '--edge-x': `${labelX}px`, '--edge-y': `${labelY}px` } as CSSProperties}
            onMouseEnter={() => setHovered(id)} onMouseLeave={() => setHovered(null)}
            onClick={() => { setAdding({ from: source, to: target }); setHovered(null); }}>
            <PlusIcon />
          </button>
        </EdgeLabelRenderer>
      )}
    </>
  );
}

function LinkLight({ path, back }: { path: string; back?: boolean }) {
  return <g className="cp-live__wire" data-back={back || undefined}><path className="cp-live__glow" pathLength={1} d={path} /><path className="cp-live__light" pathLength={1} d={path} /></g>;
}

/** A KO sends the work back: beside the cards, up to who takes it. */
function BackEdge({ id, source, target, selected, data }: EdgeProps) {
  const { draft } = useFlow();
  const nodes = useInternalNodes([FLOW_START, ...draft.members.map((member) => member.id)]);
  const judge = nodes.find((node) => node.id === source), taker = nodes.find((node) => node.id === target);
  if (!judge || !taker) return null;
  const given = draft.members.filter((member) => member.afterKo?.includes(source) && isDownstream(draft.members, member.id, source)).map((member) => member.id);
  const level = nodes.filter((node) => given.includes(node.id) && Math.abs(node.internals.positionAbsolute.y - taker.internals.positionAbsolute.y) < EDIT_SIZE.height);
  if (level.some((node) => node.internals.positionAbsolute.x > taker.internals.positionAbsolute.x)) return null;
  const right = (node: NonNullable<typeof judge>) => node.internals.positionAbsolute.x + (node.measured.width ?? NODE_SIZE.width);
  const middle = (node: NonNullable<typeof judge>) => node.internals.positionAbsolute.y + (node.measured.height ?? EDIT_SIZE.height) / 2;
  const [top, bottom] = [taker, judge].map((node) => node.internals.positionAbsolute.y).sort((a, b) => a - b);
  const between = nodes.filter((node) => node.internals.positionAbsolute.y >= top && node.internals.positionAbsolute.y <= bottom);
  const judges = draft.members.filter((member) => draft.members.some((other) => other.afterKo?.includes(member.id) && isDownstream(draft.members, other.id, member.id)));
  const before = judges.findIndex((member) => member.id === source);
  const side = Math.max(...between.map(right)) + 36 + before * 16;
  const start = [right(judge), middle(judge)] as const, end = [right(taker), middle(taker)] as const;
  const path = backPath({ from: source, lit: !!data?.lit, side, start, end });
  return (
    <>
      <BaseEdge id={id} path={path} className="cp-flow__edge--back" data-lit={data?.lit || undefined} data-selected={selected || undefined} />
      <path className="cp-live__arrow" data-lit={data?.lit || undefined} d={`M${end[0] + 10} ${end[1] - 4}l-5 4l5 4`} />
      {!!data?.lit && <LinkLight back path={path} />}
      <EdgeLabelRenderer><span className="cp-flow__back-name" style={{ '--edge-x': `${side}px`, '--edge-y': `${(start[1] + end[1]) / 2}px` } as CSSProperties}>{t.teams.live.ifKo}</span></EdgeLabelRenderer>
    </>
  );
}

export function ModelSelect({ value, onChange, empty, account }: { value: string; onChange: (model: string) => void; empty?: string; account?: string }) {
  const options = useModelOptions(account);
  return (
    <select value={value} aria-label={t.teams.model} onChange={(e) => onChange(e.target.value)}>
      {options.map(([model, label]) => <option key={model} value={model}>{!model && empty ? empty : label}</option>)}
      {value && !options.some(([model]) => model === value) && <option value={value}>{value}</option>}
    </select>
  );
}
