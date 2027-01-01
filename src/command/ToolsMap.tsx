import { useState } from 'react';
import type { CatalogTool } from '../../shared/tools.ts';
import { language, t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { type ShownTool, shownLogo, toolName } from '../state/tools.ts';
import { BrandMark, PlusIcon } from './Icons.tsx';
import { ToolLogo } from './ToolLogo.tsx';
import { isLocal, type Runner } from './ToolsTab.tsx';

const WIDTH = 720, HEIGHT = 176, TILE = 40, HUB_TILE = 56, EDGE = 8, STEP = 56;
const HUB = { x: WIDTH / 2, y: HEIGHT / 2 };
/** On each side, what says that there is more included. */
const MOST = 3;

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
const around = ({ x, y }: Spot, size = TILE) => ({ x: x - size / 2, y: y - size / 2, width: size, height: size });

/** The tools plugged into Snowkite and who uses them; those to connect take the places left, at the end of a dashed wire. */
export function ToolsMap({ tools, offered, runners, live, serves, onOpen, onNext }: {
  tools: readonly ShownTool[]; offered: readonly CatalogTool[]; runners: readonly Runner[]; live: (tool: ShownTool) => boolean; serves: (tool: ShownTool, runner: string) => boolean; onOpen: (key: string) => void; onNext: () => void;
}) {
  const logos = useSessions((s) => s.preferences.toolLogos);
  const words = t.addons.tools;
  // the order of when it was opened: what is turned on and off under it does not move it
  const [first] = useState(() => new Set(tools.filter(live).map(({ key }) => key)));
  const shown = [...tools].sort((a, b) => Number(first.has(b.key)) - Number(first.has(a.key))).slice(0, MOST - 1);
  const proposed = offered.slice(0, MOST - 1 - shown.length);
  const count = shown.length + proposed.length + 1, more = tools.length - shown.length;
  const drawn = runners.slice(0, runners.length > MOST ? MOST - 1 : MOST), left = runners.length - drawn.length;
  const users = drawn.length + (left ? 1 : 0);
  const wires = [
    ...shown.map((each, at) => ({ key: each.key, path: curve(toolSpot(at, count), HUB), on: live(each) })),
    ...proposed.map((each, at) => ({ key: each.id, path: curve(toolSpot(shown.length + at, count), HUB), on: false })),
    { key: 'next', path: curve(toolSpot(count - 1, count), HUB), on: false },
    ...drawn.map(({ id }, at) => ({ key: `runner:${id}`, path: curve(HUB, runnerSpot(at, users)), on: tools.some((each) => serves(each, id)) })),
    ...(left ? [{ key: 'others', path: curve(HUB, runnerSpot(users - 1, users)), on: false }] : []),
  ];
  return (
    <div className="cp-block cp-tools-map">
      <svg viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="group" aria-label={words.map}>
        {wires.map(({ key, path, on }) => <path key={key} className="cp-tools-map__wire" data-on={on || undefined} d={path} />)}
        {wires.filter(({ on }) => on).map(({ key, path }) => <path key={key} className="cp-tools-map__pulse" d={path} pathLength={100} />)}
        {shown.map((each, at) => {
          const name = toolName(each);
          return (
            <foreignObject key={each.key} {...around(toolSpot(at, count))}>
              <button type="button" className="cp-tools-map__node" title={name} aria-label={name} onClick={() => onOpen(each.key)}><ToolLogo logo={shownLogo(each, logos)} local={isLocal(each)} /></button>
            </foreignObject>
          );
        })}
        {proposed.map((each, at) => {
          const label = words.connectNamed(each.name[language]);
          return (
            <foreignObject key={each.id} {...around(toolSpot(shown.length + at, count))}>
              <button type="button" className="cp-tools-map__node" data-proposed title={label} aria-label={label} onClick={() => onOpen(each.id)}><ToolLogo logo={each.id} /></button>
            </foreignObject>
          );
        })}
        <foreignObject {...around(toolSpot(count - 1, count))}>
          <button type="button" className="cp-tools-map__node cp-tools-map__next" title={more > 0 ? words.others(more) : words.next} aria-label={more > 0 ? words.others(more) : words.next} onClick={onNext}>{more > 0 ? `+${more}` : <PlusIcon />}</button>
        </foreignObject>
        <foreignObject {...around(HUB, HUB_TILE)}>
          <span className="cp-tools-map__hub" aria-hidden="true"><BrandMark /></span>
        </foreignObject>
        {drawn.map(({ id, name, badge }, at) => (
          <foreignObject key={id} {...around(runnerSpot(at, users))}>
            <span className="cp-tools-map__account" title={name}>{badge}</span>
          </foreignObject>
        ))}
        {left > 0 && (
          <foreignObject {...around(runnerSpot(users - 1, users))}>
            <span className="cp-tools-map__node cp-tools-map__next" title={runners.slice(drawn.length).map(({ name }) => name).join(', ')}>+{left}</span>
          </foreignObject>
        )}
      </svg>
    </div>
  );
}
