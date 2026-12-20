import { DAYLIGHT, type DaylightName, type DaylightStage } from '../design/aquarium-palette.ts';

export interface Daylight {
  stage: DaylightName;
  tint: [number, number, number];
  glow: [number, number, number];
  rays: number;
  depth: number;
  activity: number;
  plankton: number;
}

const LIGHT_THEME_LIFT = 0.4;

const channels = (color: string): [number, number, number] => {
  const n = Number.parseInt(color.slice(1), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
};
const mix = (a: number, b: number, u: number): number => a + (b - a) * u;

export function hourOf(date: Date): number {
  return date.getHours() + date.getMinutes() / 60 + date.getSeconds() / 3600;
}

export function daylight(hour: number, lightTheme = false, stages: readonly DaylightStage[] = DAYLIGHT): Daylight {
  const h = ((hour % 24) + 24) % 24;
  let index = stages.length - 1;
  for (let i = 0; i < stages.length; i++) if (stages[i].hour <= h) index = i;
  const from = stages[index];
  const to = stages[(index + 1) % stages.length];
  const span = (to.hour - from.hour + 24) % 24 || 24;
  const passed = (h - from.hour + 24) % 24;
  const linear = Math.min(1, passed / span);
  const u = linear * linear * (3 - 2 * linear);
  const tintFrom = channels(from.tint), tintTo = channels(to.tint);
  const glowFrom = channels(from.glow), glowTo = channels(to.glow);
  const lift = lightTheme ? LIGHT_THEME_LIFT : 0;
  const tint = [0, 1, 2].map((c) => mix(mix(tintFrom[c], tintTo[c], u) / 255, 1, lift)) as Daylight['tint'];
  const glow = [0, 1, 2].map((c) => mix(glowFrom[c], glowTo[c], u)) as Daylight['glow'];
  return {
    stage: u < 0.5 ? from.name : to.name,
    tint,
    glow,
    rays: mix(from.rays, to.rays, u),
    depth: mix(from.depth, to.depth, u) * (1 - lift),
    activity: mix(from.activity, to.activity, u),
    plankton: mix(from.plankton, to.plankton, u) * (1 - lift),
  };
}
