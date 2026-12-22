// The apps of the Mac in a session's panel (ComputerView): whether a session has the tab, and which state to show. Pure.
import type { ComputerState, ComputerSupport } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';

/** Only a session the user opened, on Claude, in a trusted folder: the server refuses the switch to the others. */
export const maySwitch = (session: SessionInfo): boolean =>
  !session.trigger && !session.team && !session.spawned && !session.fromRun && !session.provider && !session.untrusted;

export const hasComputerTab = (support: ComputerSupport, session: SessionInfo): boolean => support !== 'notMac' && maySwitch(session);

export type ComputerViewKind = 'oldMac' | 'off' | 'setup' | 'live' | 'waiting' | 'paused' | 'hidden' | 'failure';

export function computerView(support: ComputerSupport, state: ComputerState | undefined): ComputerViewKind {
  if (support === 'oldMac') return 'oldMac';
  if (state?.failure) return 'failure';
  if (!state?.on) return 'off';
  if (state.phase === 'missing' || state.phase === 'installing') return 'setup';
  if (state.phase === 'paused' || state.phase === 'waiting') return state.phase;
  return state.hidden ? 'hidden' : 'live';
}

export const showsPicture = (view: ComputerViewKind, state: ComputerState | undefined): boolean => (view === 'live' || view === 'paused') && !state?.hidden;
