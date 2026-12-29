// The files and folders "@" offers in a message field (shared/file-mentions.ts), asked of the server as the user types
// (see usePathMentions): only the answer to the latest question is kept, with the folder it was asked for.
import { create } from 'zustand';
import type { PathEntry } from '../../shared/file-mentions.ts';
import type { ClientMessage } from '../../shared/protocol.ts';
import { machineOf, placeOf } from './machines.ts';

/** Where "@" looks: a session's folder (its own, the server knows it), or the launcher's folder before its session exists. */
export type PathScope = { sessionId: string } | { cwd: string; machine?: string };

/** The machine that folder or that session is on; undefined: this computer. */
export function machineOfScope(scope: PathScope | undefined): string | undefined {
  if (!scope) return undefined;
  return 'sessionId' in scope ? (machineOf(scope.sessionId) ?? undefined) : scope.machine;
}

export const scopeKey = (scope: PathScope) => ('sessionId' in scope ? `session:${scope.sessionId}` : `folder:${placeOf(scope.machine, scope.cwd)}`);

/** The latest question sent: an answer to an older one, overtaken by what was typed since, is dropped. */
let asked: { id: number; scope: string; machine?: string } = { id: 0, scope: '' };

interface PathAnswers { latest: { scope: string; query: string; paths: PathEntry[] } | null }

export const usePathAnswers = create<PathAnswers>(() => ({ latest: null }));

export function askPaths(send: (message: ClientMessage) => boolean, scope: PathScope, query: string, filesOnly = false): void {
  asked = { id: asked.id + 1, scope: scopeKey(scope), machine: machineOfScope(scope) };
  send({ t: 'findPaths', id: asked.id, query, ...scope, ...(filesOnly ? { filesOnly } : {}) });
}

/** An answer (the 'paths' message), kept when it is for the latest question and from the computer asked (`machine`; undefined: this one). */
export function heardPaths(id: number, query: string, paths: PathEntry[], machine?: string): void {
  if (id === asked.id && machine === asked.machine) usePathAnswers.setState({ latest: { scope: asked.scope, query, paths } });
}
