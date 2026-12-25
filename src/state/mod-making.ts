import type { ModInfo } from '../../shared/mods.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { isRunning } from './labels.ts';

const STARTING_MS = 60_000;
const SHOWN_AFTER_STOP_MS = 24 * 60 * 60_000;
const LONGER = 1.5;

export interface Making {
  step: 0 | 1 | 2;
  state: 'working' | 'asking' | 'stopped';
  session: SessionInfo | null;
}

type Made = Pick<ModInfo, 'draft' | 'folder' | 'description' | 'making'>;

export function makingOf(mod: Made, sessions: readonly SessionInfo[], now: number): Making | null {
  const { making } = mod;
  if (!mod.draft || !making) return null;
  const session = sessions.filter((each) => !each.machine && each.cwd === mod.folder).sort((a, b) => b.createdAt - a.createdAt)[0] ?? null;
  const step = making.written ? 2 : mod.description ? 1 : 0;
  if (!session) return now - making.at < STARTING_MS ? { step, state: 'working', session } : null;
  if (session.state === 'perm') return { step, state: 'asking', session };
  if (isRunning(session)) return { step, state: 'working', session };
  return now - making.at < SHOWN_AFTER_STOP_MS ? { step, state: 'stopped', session } : null;
}

export function usualTime(mods: readonly Pick<ModInfo, 'madeIn'>[]): number | null {
  const times = mods.flatMap(({ madeIn }) => madeIn ?? []).sort((a, b) => a - b);
  return times.length ? times[Math.floor((times.length - 1) / 2)] : null;
}

export function paceOf(step: Making['step'], elapsed: number, usual: number | null): 'almost' | 'longer' | 'usual' | 'usually' {
  if (usual !== null && elapsed > usual * LONGER) return 'longer';
  if (step === 2) return 'almost';
  return usual === null ? 'usually' : 'usual';
}

export function askedBy(session: SessionInfo): string | null {
  const prompt = session.permissions[0];
  return prompt ? prompt.questions?.[0]?.question ?? (prompt.detail || prompt.tool) : null;
}
