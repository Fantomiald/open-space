// Whether this page may send a message, or change a setting: always on a browser of this computer, on a linked phone
// what its scope allows (src/state/scope.ts). What it may not do is hidden, not shown to end in a refusal.
import type { ClientMessage, Preferences } from '../../shared/protocol.ts';
import { can, canSet, isLimited } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';

export const useCan = (type: ClientMessage['t']) => useSessions((s) => can(s.scope, type));
/** Whether this page is a linked device's held to its scope (src/state/scope.ts isLimited). */
export const useIsLimited = () => useSessions((s) => isLimited(s.scope));
export const useCanSet = (key: keyof Preferences) => useSessions((s) => canSet(s.scope, key));
/** The same, outside a component (a menu built on the spot, a shortcut). */
export const canNow = (type: ClientMessage['t']) => can(useSessions.getState().scope, type);
