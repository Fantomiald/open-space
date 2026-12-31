import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { type ShownTool, shownLogo, toolName } from '../state/tools.ts';
import { BrandMark, PlusIcon } from './Icons.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { isLocal, type Runner } from './ToolsTab.tsx';

const WIDTH = 720, HEIGHT = 176, TILE = 40, HUB_TILE = 56, EDGE = 8, STEP = 56;
const HUB = { x: WIDTH / 2, y: HEIGHT / 2 };
const MAX_TOOLS = 2, MAX_RUNNERS = 3;

interface Spot { x: number; y: number }

const curve = (from: Spot, to: Spot) => {
  const middle = (from.x + to.x) / 2;
  return `M${from.x} ${from.y}C${middle} ${from.y} ${middle} ${to.y} ${to.x} ${to.y}`;
};

const spot = (x: number, at: number, count: number): Spot => {
  const step = count > 1 ? Math.min(STEP, (HEIGHT - TILE - 2 * EDGE) / (count - 1)) : 0;
  return { x, y: HEIGHT / 2 + (at - (count - 1) / 2) * step };
};
const toolSpot = (at: number, count: number) => spot(TILE, at, count);
const runnerSpot = (at: number, count: number) => spot(WIDTH - TILE, at, count);

export function ToolsMap({ tools, runners, live, serves, onOpen, onNext }: { tools: readonly ShownTool[]; runners: readonly Runner[]; live: (tool: ShownTool) => boolean; serves: (tool: ShownTool, runner: string) => boolean; onOpen: (key: string) => void; onNext: () => void }) {
  const logos = useSessions((s) => s.preferences.toolLogos);
  const drawn = runners.slice(0, MAX_RUNNERS);
  const words = t.addons.tools;
  const shown = [...tools].sort((a, b) => Number(live(b)) - Number(live(a))).slice(0, MAX_TOOLS);
  const count = shown.length + 1;
  const wires = [
    ...shown.map((each, at) => ({ key: each.key, path: curve(toolSpot(at, count), HUB), on: live(each) })),
    { key: 'next', path: curve(toolSpot(count - 1, count), HUB), on: false },
    ...drawn.map(({ id }, at) => ({ key: `runner:${id}`, path: curve(HUB, runnerSpot(at, drawn.length)), on: shown.some((each) => serves(each, id)) })),
  ];
  const next = toolSpot(count - 1, count);
  return (
    <div className="cp-block cp-tools-map">
      <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="group" aria-label={words.map}>
        {wires.map(({ key, path, on }) => <path key={key} className="cp-tools-map__wire" data-on={on || undefined} d={path} />)}
        {wires.filter(({ on }) => on).map(({ key, path }) => <path key={key} className="cp-tools-map__pulse" d={path} pathLength={100} />)}
        {shown.map((each, at) => {
          const spot = toolSpot(at, count), name = toolName(each);
          return (
            <foreignObject key={each.key} x={spot.x - TILE / 2} y={spot.y - TILE / 2} width={TILE} height={TILE}>
              <button type="button" className="cp-tools-map__node" title={name} aria-label={name} onClick={() => onOpen(each.key)}><ToolLogo logo={shownLogo(each, logos)} local={isLocal(each)} /></button>
            </foreignObject>
          );
        })}
        <foreignObject x={next.x - TILE / 2} y={next.y - TILE / 2} width={TILE} height={TILE}>
          <button type="button" className="cp-tools-map__node cp-tools-map__next" title={words.next} aria-label={words.next} onClick={onNext}><PlusIcon /></button>
        </foreignObject>
        <foreignObject x={HUB.x - HUB_TILE / 2} y={HUB.y - HUB_TILE / 2} width={HUB_TILE} height={HUB_TILE}>
          <span className="cp-tools-map__hub" aria-hidden="true"><BrandMark /></span>
        </foreignObject>
        {drawn.map(({ id, name, badge }, at) => {
          const spot = runnerSpot(at, drawn.length);
          return (
            <foreignObject key={id} x={spot.x - TILE / 2} y={spot.y - TILE / 2} width={TILE} height={TILE}>
              <span className="cp-tools-map__account" title={name}>{badge}</span>
            </foreignObject>
          );
        })}
      </svg>
    </div>
  );
}
