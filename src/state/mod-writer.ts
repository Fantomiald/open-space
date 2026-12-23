import type { ModInfo } from '../../shared/mods.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { writerEnd, type Writer } from './team-writer.ts';

export interface ModWriter extends Writer { modId: string | null }

export const newModWriter = (request: string): ModWriter => ({ request, modId: null, sessionId: null, step: 'writing' });

export function withMods(writer: ModWriter | null, mods: readonly Pick<ModInfo, 'id' | 'draft'>[]): ModWriter | null {
  if (!writer?.modId) return writer;
  const mod = mods.find((each) => each.id === writer.modId);
  if (!mod) return null;
  return mod.draft || writer.step === 'done' ? writer : { ...writer, step: 'done' };
}

export function withSession(writer: ModWriter | null, previous: SessionInfo | undefined, session: SessionInfo): ModWriter | null {
  if (writer?.step !== 'writing' || writer.sessionId !== session.id) return writer;
  const end = writerEnd(previous, session);
  return end ? { ...writer, step: end === 'failed' ? 'failed' : 'unchanged' } : writer;
}
