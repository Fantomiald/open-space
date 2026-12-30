import type { ModInfo } from '../../shared/mods.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { isRunning } from './labels.ts';

const STARTING_MS = 60_000;

export interface BannerChange { id: string; text: string; at: number }

export const writerOf = (mod: Pick<ModInfo, 'folder'>, sessions: readonly SessionInfo[]) =>
  sessions.filter((each) => !each.machine && each.cwd === mod.folder).sort((a, b) => b.createdAt - a.createdAt)[0] ?? null;

export function isChanging(change: BannerChange | null, session: SessionInfo | null, now: number): boolean {
  if (session && isRunning(session)) return true;
  if (!change || (session && session.stateSince >= change.at)) return false;
  return now - change.at < STARTING_MS;
}
