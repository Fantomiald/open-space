// Whether this page may send a message, or change a setting: always on a browser of this computer, on a linked phone
// what its scope allows (src/state/scope.ts). What it may not do is hidden, not shown to end in a refusal.
import type { ClientMessage, Preferences } from '../../shared/protocol.ts';
import { can, canSet, isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';

/** `session`: the one acted on, whose machine has a say too (a machine not heard yet refuses on its own). */
type Acted = { machine?: string } | undefined;
const allowed = (s: ReturnType<typeof useSessions.getState>, type: ClientMessage['t'], session: Acted) =>
  can(s.scope, type, session?.machine ? s.machines[session.machine]?.scope : null);

export const useCan = (type: ClientMessage['t'], session?: Acted) => useSessions((s) => allowed(s, type, session));
/** Whether this page is a linked device's held to its scope (src/state/scope.ts isLimited). */
export const useIsLimited = () => useSessions((s) => isLimited(s.scope));
export const useCanSet = (key: keyof Preferences) => useSessions((s) => canSet(s.scope, key));
/** The same, outside a component (a menu built on the spot, a shortcut). */
export const canNow = (type: ClientMessage['t'], session?: Acted) => allowed(useSessions.getState(), type, session);
