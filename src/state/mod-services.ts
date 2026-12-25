// What stands between a mod and the service it works with (shared/mods.ts MOD_SERVICES), as its page and the dialog that
// connects it (ModConnect.tsx) both show it.
import type { ModAnswer, ModInfo } from '../../shared/mods.ts';

/** `connect`: the user has not connected it yet; `computer`: a linked phone, where nothing connects. */
export type ConnectionProblem = 'connect' | 'computer';
export interface Connection { service: ModInfo['connection']; connected: boolean; problem: ConnectionProblem | null;
  /** `account`: its calls go through a connection of the Tools page (OpenSpace.call); `keys`: its page has keys of its own (OpenSpace.env) */
  through: 'account' | 'keys' }

export function connectionOf(mod: Pick<ModInfo, 'connection' | 'connected' | 'uses'>, here: boolean): Connection {
  const problem = !here ? 'computer' : mod.connected ? null : 'connect';
  return { service: mod.connection, connected: !problem, problem, through: mod.uses ? 'account' : 'keys' };
}

const waiting = new Map<string, (answer: ModAnswer) => void>();

/** Waits for the server's answer to the call `id` of a mod's page. */
export function awaitModAnswer(id: string, heard: (answer: ModAnswer) => void) {
  waiting.set(id, heard);
  return () => { waiting.delete(id); };
}

export function heardModAnswer(id: string, answer: ModAnswer) {
  const heard = waiting.get(id);
  waiting.delete(id);
  heard?.(answer);
}
