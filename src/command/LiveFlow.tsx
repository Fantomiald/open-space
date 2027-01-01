import { type CSSProperties, useEffect, useRef, useState } from 'react';
import { t } from '../i18n/index.ts';
import { backPath, drawLive, linkPath, LIVE_SIZES, type LiveAgent, type LivePlan, type LiveSize, type LiveState } from '../state/team-live.ts';
import { AgentMark } from './AgentMark.tsx';
import { Fibre } from './Fibre.tsx';
import { AlertIcon, FailedIcon, HandIcon, ReadyIcon, StartingIcon } from './Icons.tsx';

const STATE_ICONS: Record<LiveState, (() => React.JSX.Element) | null> = { wait: null, work: StartingIcon, ok: ReadyIcon, ko: FailedIcon, go: HandIcon, ask: AlertIcon };

/** A light that runs along a line, over the line itself. */
function Wire({ path, state, back }: { path: string; state: string; back?: boolean }) {
  return (
    <g className="cp-live__wire" data-state={state} data-back={back || undefined}>
      <path className="cp-live__line" d={path} />
      {state === 'run' && <><path className="cp-live__glow" pathLength={1} d={path} /><path className="cp-live__light" pathLength={1} d={path} /></>}
    </g>
  );
}

/** What its parent leaves it, to draw itself smaller when it needs more. */
function useRoom() {
  const box = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState<{ width: number; height: number } | null>(null);
  useEffect(() => {
    if (!box.current) return;
    const observer = new ResizeObserver(([{ contentRect }]) => setRoom({ width: contentRect.width, height: contentRect.height }));
    observer.observe(box.current);
    return () => observer.disconnect();
  }, []);
  return { box, room };
}

/**
 * Agents at work: who waits for whom, and a light on the line to the one that just took over. It knows nothing of the
 * pipelines: the page, the cards and the tour all draw with it. The app has the same one (pipelines/live.rs).
 */
export function LiveFlow({ plan, size = 'page', label, least, onGo, onOpen }: { plan: LivePlan; size?: LiveSize; /** never drawn smaller than this: what is around it scrolls */ least?: number; /** said by a screen reader */ label?: string; onGo?: (id: string) => void; onOpen?: (id: string) => void }) {
  const { box, room } = useRoom();
  const { width, height, spots, links, backs } = drawLive(plan, size);
  const scale = room && width && height ? Math.min(1, room.width / width, room.height ? room.height / height : 1) : 1;
  const words = t.teams.live;
  return (
    <div className="cp-live" ref={box} data-size={size} role="group" aria-label={label ?? words.label} style={least ? { '--live-least-width': `${width * least}px`, '--live-least-height': `${height * least}px` } as CSSProperties : undefined}>
      <div className="cp-live__drawing" style={{ '--live-width': `${width}px`, '--live-height': `${height}px`, '--live-scale': scale } as CSSProperties}>
        <svg className="cp-live__wires" viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
          {links.map((link) => <Wire key={`${link.from}>${link.to}`} path={linkPath(link.points)} state={link.state} />)}
          {backs.map((back) => (
            <g key={back.from}>
              <Wire back path={backPath(back)} state={back.lit ? 'run' : 'rest'} />
              <path className="cp-live__arrow" data-lit={back.lit || undefined} d={`M${back.end[0] + 10} ${back.end[1] - 4}l-5 4l5 4`} />
            </g>
          ))}
        </svg>
        {backs.map((back) => <span key={back.from} className="cp-live__ko" style={{ '--live-x': `${back.side}px`, '--live-y': `${(back.start[1] + back.end[1]) / 2}px` } as CSSProperties}>{words.ifKo}</span>)}
        {plan.steps.flat().map((agent) => <LiveCard key={agent.id} agent={agent} size={size} at={spots.get(agent.id)!} onGo={onGo} onOpen={onOpen} />)}
      </div>
    </div>
  );
}

function LiveCard({ agent, size, at, onGo, onOpen }: { agent: LiveAgent; size: LiveSize; at: readonly [number, number]; onGo?: (id: string) => void; onOpen?: (id: string) => void }) {
  const words = t.teams.live;
  const state = agent.state ?? 'wait';
  const spot = { '--live-x': `${at[0]}px`, '--live-y': `${at[1]}px`, '--live-card': `${LIVE_SIZES[size].width}px`, '--live-tall': `${LIVE_SIZES[size].height}px` } as CSSProperties;
  const mark = <AgentMark name={agent.name} about={agent.about ?? [agent.role]} script={agent.script} size="md" />;
  if (size === 'mini') return <span className="cp-live__mini" data-state={state} style={spot} title={agent.name}>{mark}{state === 'work' && <Fibre />}</span>;
  const Icon = STATE_ICONS[state];
  const says = agent.says || (state === 'wait' ? words.waits : state === 'go' ? words.publish : '');
  return (
    <div className="cp-live__card" data-state={state} style={spot}>
      <div className="cp-live__who">
        {mark}
        <span><b>{agent.name}</b>{agent.role && <small>{agent.role}</small>}</span>
        {Icon && <i className="cp-live__state" role="img" aria-label={words.states[state]}><Icon /></i>}
      </div>
      <div className="cp-live__says"><span key={says} title={says}>{says}</span>{state === 'go' && <button type="button" className="cp-button cp-live__go" data-variant="primary" disabled={!onGo} onClick={() => onGo?.(agent.id)}>{words.go}</button>}{state === 'ask' && onOpen && <button type="button" className="cp-button cp-live__go" data-variant="primary" onClick={() => onOpen(agent.id)}>{t.teams.run.answer}</button>}</div>
      {onOpen && <button type="button" className="cp-live__open" aria-label={t.teams.flow.openOf(agent.name)} onClick={() => onOpen(agent.id)} />}
      {state === 'work' && <Fibre />}
    </div>
  );
}
