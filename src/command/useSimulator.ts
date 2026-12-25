// Whether a session's window offers its iOS simulator (SimulatorView).
import type { SessionInfo } from '../../shared/protocol.ts';
import { useSessions } from '../state/sessions.ts';
import { useCan } from './useCan.ts';

/** Its folder holds an iOS app, or it has a simulator already; a linked phone, which only watches, needs one to watch. Never a machine's session: a folder of the same path here is not its own. */
export function useHasSimulator(session: SessionInfo | undefined): boolean {
  const drives = useCan('simulator');
  return useSessions((s) => !!session && !session.machine && (!!s.simulators[session.id] || (drives && s.iosFolders.includes(session.cwd))));
}
