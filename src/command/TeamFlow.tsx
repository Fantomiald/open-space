import { BaseEdge, type Connection, type Edge, type FinalConnectionState, type EdgeChangeset, type EdgeProps, EdgeLabelRenderer, getBezierPath, Handle, type Node, type NodeChangeset, type NodeProps, Panel, Position, ReactFlow, useReactFlow } from '@xyflow/react';
import { type CSSProperties, createContext, type ReactNode, type RefObject, useContext, useEffect, useMemo, useRef, useState } from 'react';
import type { LibraryAgent } from '../../shared/agents.ts';
import { canRelaunch, LEAD, type TeamInput, type TeamMember, type TeamRun } from '../../shared/teams.ts';
import { NO_RESTRICT, type TriggerRestrict } from '../../shared/triggers.ts';
import { LinesField } from './AutomataDialog.tsx';
import { t } from '../i18n/index.ts';
import { models } from '../state/labels.ts';
import { useSessions } from '../state/sessions.ts';
import { FLOW_ADD, FLOW_START, flowSpots, freeName, linkAfter, newMember, placeMember, withAgent, withoutMember } from '../state/teams.ts';
import { agentOf, blankAgent, freeAgentName } from '../state/agents.ts';
import { chibiHead } from '../room/chibi.ts';
import { CloseIcon, DuplicateIcon, ExternalLinkIcon, LockIcon, MaximizeIcon, MinusIcon, PlayIcon, PlusIcon, RedoIcon, RemoveIcon, ResetIcon, UndoIcon } from './Icons.tsx';
import { shortcut } from '../lib/platform.ts';
import { useCan } from './useCan.ts';
import { Switch } from './Switch.tsx';

interface Flow {
  draft: TeamInput;
  change: (next: TeamInput) => void;
  face: (name: string, agent?: string) => string;
  manages: boolean;
  open: string | null;
  setOpen: (id: string | null) => void;
  run: TeamRun | null;
  onAgent: (id: string) => void;
  history: { undo: () => void; redo: () => void; canUndo: boolean; canRedo: boolean };
  children?: ReactNode;
}

interface FlowState extends Flow {
  picking: boolean;
  setPicking: (next: boolean | ((current: boolean) => boolean)) => void;
}

const FlowContext = createContext<FlowState | null>(null);
const useFlow = () => useContext(FlowContext)!;

const FIT_PADDING = { top: 32, right: 32, bottom: 64, left: 32 };

const nodeTypes = { agent: AgentNode, lead: LeadNode, start: StartNode, add: AddNode };
const edgeTypes = { link: LinkEdge };

export function TeamFlow(props: Flow) {
  const { draft, change, manages, run } = props;
  const words = t.teams.flow;
  const built = useMemo(() => {
    const spots = flowSpots(draft);
    return [
      { id: FLOW_START, type: 'start', position: spots.get(FLOW_START)!, data: {}, draggable: manages, deletable: false, selectable: false },
      { id: LEAD, type: 'lead', position: spots.get(LEAD)!, data: {}, deletable: false, draggable: manages },
      ...draft.members.map((member) => ({ id: member.id, type: 'agent', position: spots.get(member.id)!, data: {}, deletable: manages, draggable: manages })),
      ...(manages && draft.members.length === 0 ? [{ id: FLOW_ADD, type: 'add', position: spots.get(FLOW_ADD)!, data: {}, draggable: false, deletable: false, selectable: false }] : []),
    ] satisfies Node[];
  }, [draft, manages]);
  const [nodes, setNodes] = useState<Node[]>(built);
  useEffect(() => {
    setNodes((previous) => built.map((node) => {
      const old = previous.find((each) => each.id === node.id);
      return old ? { ...old, ...node, position: old.dragging ? old.position : node.position, selected: old.selected } : node;
    }));
  }, [built]);

  const [picked, setPicked] = useState<string | null>(null);
  const [picking, setPicking] = useState(false);
  const canvas = useRef<HTMLDivElement>(null);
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
      if (edge) { done(); setPicked(null); return; }
      if (flow.open) { done(); flow.setOpen(null); return; }
      if (shown.some((node) => node.selected)) { done(); setNodes((current) => current.map((node) => (node.selected ? { ...node, selected: false } : node))); }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [manages]);
  const edges = useMemo<Edge[]>(() => (manages && draft.members.length === 0 ? [{ id: `${FLOW_START}>${FLOW_ADD}`, source: FLOW_START, target: FLOW_ADD, type: 'link', deletable: false, selectable: false, data: { start: true } }] : draft.members.flatMap((member) => {
    const live = run?.members.find((each) => each.memberId === member.id);
    const flowing = live?.step === 'started';
    const from = member.after.length ? member.after : [FLOW_START];
    return from.map((source) => {
      const id = `${source}>${member.id}`;
      return { id, source, target: member.id, type: 'link', animated: flowing, selected: picked === id, deletable: manages && source !== FLOW_START, selectable: manages && source !== FLOW_START, data: { start: source === FLOW_START } };
    });
  })), [draft, run, picked, manages]);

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
  const connect = (connection: Connection) => {
    const next = linkAfter(draft, connection.source, connection.target);
    if (next) change(next);
  };

  return (
    <FlowContext.Provider value={{ ...props, picking, setPicking }}>
      <section className="cp-flow" aria-label={words.label}>
        <div className="cp-flow__canvas" ref={canvas} onKeyDown={(event) => {
          const id = event.key === 'Enter' && event.target instanceof HTMLElement ? event.target.closest<HTMLElement>('.react-flow__node')?.dataset.id : undefined;
          if (manages && id && id !== FLOW_START) props.setOpen(id);
        }}>
          <ReactFlow
            nodes={nodes} edges={edges} nodeTypes={nodeTypes} edgeTypes={edgeTypes}
            onNodesChange={onNodesChange} onEdgesChange={onEdgesChange} onConnect={connect}
            isValidConnection={(connection) => linkAfter(draft, connection.source, connection.target) !== null}
            onNodeDragStop={(_, node) => change(placeMember(draft, node.id, { x: Math.round(node.position.x), y: Math.round(node.position.y) }))}
            nodesConnectable={manages} deleteKeyCode={manages ? ['Backspace', 'Delete'] : null} snapToGrid snapGrid={[20, 20]}
            fitView fitViewOptions={{ padding: FIT_PADDING, maxZoom: 1 }} minZoom={0.3} maxZoom={1.5} panOnScroll zoomOnScroll={false} zoomOnPinch zoomOnDoubleClick={false}
            proOptions={{ hideAttribution: true }} connectionRadius={28}
            onConnectEnd={(event, state) => dropped(canvas.current, event, state)}
            onNodeClick={(_, node) => { if (manages && node.id !== FLOW_START) props.setOpen(node.id); }}
            onPaneClick={() => props.setOpen(null)}
          >
            <FlowTools canvas={canvas} />
            {props.children && <Panel position="top-left" className="cp-flow__run">{props.children}</Panel>}
          </ReactFlow>
        </div>
        {manages && <Inspector />}
      </section>
    </FlowContext.Provider>
  );
}

const isTyping = (target: HTMLElement | null) => !!target && (target.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName));

function duplicated(team: TeamInput, source: TeamMember) {
  const copy = { ...source, ...newMember(team, freeName(team, source.name)), ...(source.agent ? { agent: source.agent } : {}), job: source.job, command: source.command, prompt: source.prompt, model: source.model, effort: source.effort, after: [...source.after], afterAny: source.afterAny, afterYou: source.afterYou, spot: source.spot ? { x: source.spot.x + 40, y: source.spot.y + 100 } : undefined };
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

function commandHint(member: TeamMember, agents: readonly LibraryAgent[]) {
  const agent = agentOf(agents, member.agent);
  const skill = agent?.skills[0];
  return agent && skill ? t.teams.flow.commandOf(agent.name, skill) : t.teams.agentCommandPlaceholder;
}

function dropped(element: HTMLElement | null, event: MouseEvent | TouchEvent, state: FinalConnectionState) {
  if (!element || state.isValid || !state.fromNode || state.fromHandle?.type !== 'source' || state.toNode) return;
  const point = 'changedTouches' in event ? event.changedTouches[0] : event;
  element.dispatchEvent(new CustomEvent('flow-drop', { detail: { from: state.fromNode.id, x: point.clientX, y: point.clientY } }));
}

function unlink(team: TeamInput, ids: readonly string[]): TeamInput {
  const pairs = ids.map((id) => id.split('>'));
  return { ...team, members: team.members.map((member) => ({ ...member, after: member.after.filter((other) => !pairs.some(([from, to]) => from === other && to === member.id)) })) };
}

function FlowTools({ canvas }: { canvas: RefObject<HTMLDivElement | null> }) {
  const { draft, change, manages, setOpen, history, picking, setPicking } = useFlow();
  const { fitView, zoomIn, zoomOut, screenToFlowPosition } = useReactFlow();
  const words = t.teams.flow;
  useEffect(() => {
    const element = canvas.current;
    if (!element || !manages) return;
    const drop = (event: Event) => {
      const detail = (event as CustomEvent<{ from: string; x: number; y: number }>).detail;
      const spot = screenToFlowPosition({ x: detail.x, y: detail.y });
      const member = { ...newMember(draft, t.teams.newAgent(draft.members.length + 1)), spot: { x: Math.round(spot.x), y: Math.round(spot.y - 28) } };
      const added = { ...draft, members: [...draft.members, member] };
      change(linkAfter(added, detail.from, member.id) ?? added);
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
      if (fitted || entry.contentRect.width < 1 || entry.contentRect.height < 1) return;
      fitted = true;
      frame = requestAnimationFrame(() => fitView({ padding: FIT_PADDING, maxZoom: 1 }));
    });
    observer.observe(element);
    return () => { observer.disconnect(); cancelAnimationFrame(frame); };
  }, [canvas, fitView]);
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
        <button type="button" className="cp-icon-button" aria-label={words.fit} title={words.fit} onClick={() => fitView({ padding: FIT_PADDING, maxZoom: 1, duration: 200 })}><MaximizeIcon /></button>
      </Panel>
      {manages && !linked && draft.members.length > 1 && <Panel position="bottom-left" className="cp-flow__hint">{words.hint}</Panel>}
    </>
  );
}

function AgentMenu({ close }: { close: () => void }) {
  const { draft, change, setOpen } = useFlow();
  const agents = useSessions((s) => s.agents);
  const words = t.teams.flow;
  const add = (agent: { id: string; name: string } | null) => {
    if (agent) {
      const { team, id } = withAgent(draft, agent);
      change(team);
      setOpen(id);
    } else {
      const member = newMember(draft, freeName(draft, t.teams.newAgent(draft.members.length + 1)));
      change({ ...draft, members: [...draft.members, member] });
      setOpen(member.id);
    }
    close();
  };
  const create = () => {
    const made = blankAgent(freeAgentName(agents, t.teams.agents.newName));
    if (useSessions.getState().saveAgent(made)) add(made);
  };
  return (
    <div className="cp-flow__menu nodrag nopan" role="menu" aria-label={words.pick}>
      {agents.map((agent) => (
        <button key={agent.id} type="button" role="menuitem" onClick={() => add(agent)}>
          <img src={chibiHead(agent.look)} alt="" width={24} height={24} />
          <span><b>{agent.name}</b>{agent.role && <small>{agent.role}</small>}</span>
        </button>
      ))}
      <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={create}><PlusIcon /><span><b>{words.newAgent}</b><small>{words.newAgentHint}</small></span></button>
      <button type="button" role="menuitem" className="cp-flow__menu-plain" onClick={() => add(null)}><PlusIcon /><span><b>{words.noAgent}</b><small>{words.noAgentHint}</small></span></button>
    </div>
  );
}

function Inspector() {
  const { draft, change, face, open, setOpen, onAgent } = useFlow();
  const agents = useSessions((s) => s.agents);
  const words = t.teams;
  if (!open) return null;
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
          <div className="cp-flow__field"><span>{words.model}</span><ModelSelect value={member.model} onChange={(model) => edit({ model })} empty={chosen ? words.flow.modelOf(chosen.name) : undefined} /></div>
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
            <div className="cp-flow__switch"><span>{words.flow.askFirst}</span><Switch checked={member.afterYou} label={words.flow.askFirst} onChange={(afterYou) => edit({ afterYou })} /></div>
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
  const words = t.teams.flow;
  return (
    <div className="cp-flow__start">
      <PlayIcon />
      <span><b>{words.start}</b><small>{words.startHint}</small></span>
      <Handle type="source" position={Position.Right} className="cp-flow__handle" />
    </div>
  );
}

function LeadNode({ selected }: NodeProps) {
  const { draft, face, open, manages } = useFlow();
  const words = t.teams;
  const lead = draft.lead;
  const expanded = open === LEAD;
  return (
    <div className="cp-flow__node" data-lead="true" data-selected={selected || undefined} data-open={expanded || undefined} title={manages && !expanded ? words.flow.nodeHint : undefined}>
      <div className="cp-flow__card">
        <img src={face(lead.name)} alt="" width={36} height={36} />
        <span className="cp-flow__text"><b>{lead.name || words.flow.lead}</b><small>{lead.name ? words.flow.lead : words.flow.unnamed}</small></span>
      </div>
    </div>
  );
}

function AgentNode({ id, selected }: NodeProps) {
  const { draft, face, open, run, manages } = useFlow();
  const agents = useSessions((s) => s.agents);
  const { approveTeamMember, relaunchTeamMember, show, openTeams } = useSessions.getState();
  const relaunches = useCan('relaunchTeamMember');
  const words = t.teams;
  const member = draft.members.find((each) => each.id === id);
  if (!member) return null;
  const live = run?.members.find((each) => each.memberId === id);
  const expanded = open === id;
  const waitsGo = member.afterYou && (!live || ((live.step === 'waiting' || live.step === 'ready') && !live.approved));
  const anyMark = member.afterAny && member.after.length > 1;
  return (
    <div className="cp-flow__node" data-selected={selected || undefined} data-open={expanded || undefined} data-step={live?.step} title={manages && !expanded ? words.flow.nodeHint : undefined}>
      <Handle type="target" position={Position.Left} className="cp-flow__handle" title={manages ? words.flow.linkTo : undefined} />
      {(waitsGo || anyMark) && (
        <span className="cp-flow__marks">
          {anyMark && <span className="cp-flow__any-mark" title={words.flow.any}>{words.flow.anyMark}</span>}
          {waitsGo && <span className="cp-flow__lock" title={words.flow.waitsGo}><LockIcon /></span>}
        </span>
      )}
      <div className="cp-flow__card">
        <img src={face(member.name, member.agent)} alt="" width={36} height={36} />
        <span className="cp-flow__text">
          <span className="cp-flow__title">
            <b>{member.name}</b>
            {live && <span className="cp-flow__step" data-step={live.step}>{words.run.steps[live.step]}</span>}
          </span>
          <small>{jobOf(member, agents) || words.flow.noJob}</small>
          {member.command && <code title={`/${member.command}`}>/{member.command}</code>}
        </span>
        {live && run && !run.ended && relaunches && canRelaunch(live) && <button type="button" className="cp-button nodrag" data-variant="primary" title={t.teams.salon.relaunch(member.name)} onClick={(event) => { event.stopPropagation(); relaunchTeamMember(run.id, id); }}><ResetIcon />{words.flow.relaunch}</button>}
        {live?.step === 'ready' && run && <button type="button" className="cp-button nodrag" data-variant="primary" onClick={(event) => { event.stopPropagation(); approveTeamMember(run.id, id); }}>{words.flow.go}</button>}
        {live?.sessionId && <button type="button" className="cp-icon-button nodrag" aria-label={words.flow.openOf(member.name)} title={words.flow.openOf(member.name)} onClick={(event) => { event.stopPropagation(); openTeams(false); show(live.sessionId!); }}><ExternalLinkIcon /></button>}
      </div>
      <Handle type="source" position={Position.Right} className="cp-flow__handle" title={manages ? words.flow.linkFrom : undefined} />
    </div>
  );
}

function LinkEdge({ id, sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition, selected, data }: EdgeProps) {
  const { draft, change, manages } = useFlow();
  const [path, labelX, labelY] = getBezierPath({ sourceX, sourceY, targetX, targetY, sourcePosition, targetPosition });
  return (
    <>
      <BaseEdge id={id} path={path} className={data?.start ? 'cp-flow__edge cp-flow__edge--start' : 'cp-flow__edge'} />
      {selected && manages && (
        <EdgeLabelRenderer>
          <button type="button" className="cp-icon-button cp-flow__unlink nodrag nopan" aria-label={t.teams.flow.unlink} title={t.teams.flow.unlink}
            style={{ '--edge-x': `${labelX}px`, '--edge-y': `${labelY}px` } as CSSProperties} onClick={() => change(unlink(draft, [id]))}>
            <CloseIcon />
          </button>
        </EdgeLabelRenderer>
      )}
    </>
  );
}

export function ModelSelect({ value, onChange, empty }: { value: string; onChange: (model: string) => void; empty?: string }) {
  const options = models();
  return (
    <select value={value} aria-label={t.teams.model} onChange={(e) => onChange(e.target.value)}>
      {options.map(([model, label]) => <option key={model} value={model}>{!model && empty ? empty : label}</option>)}
      {value && !options.some(([model]) => model === value) && <option value={value}>{value}</option>}
    </select>
  );
}
