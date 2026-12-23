// The apps of the Mac, on the page: whether a session has the tab, which state its view shows, the steps of the guide and
// which session the bar at the top is about and where a click on it leads. No DOM.
import type { ComputerState, ComputerSupport } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import type { CommandPostState } from './sessions.ts';

/** Only a session the user opened, on Claude, in a trusted folder: the server refuses the switch to the others. */
export const maySwitch = (session: SessionInfo): boolean =>
  !session.machine && !session.trigger && !session.team && !session.spawned && !session.fromRun && !session.provider && !session.untrusted;

export const hasComputerTab = (support: ComputerSupport, session: SessionInfo): boolean => support !== 'notMac' && maySwitch(session);

export type ComputerViewKind = 'oldMac' | 'off' | 'setup' | 'live' | 'waiting' | 'paused' | 'hidden' | 'failure';

export function computerView(support: ComputerSupport, state: ComputerState | undefined): ComputerViewKind {
  if (support === 'oldMac') return 'oldMac';
  // the guide says its own failures, with what to do about them
  if (state?.on && (state.phase === 'missing' || state.phase === 'installing')) return 'setup';
  if (state?.failure) return 'failure';
  if (!state?.on) return 'off';
  if (state.phase === 'paused') return 'paused';
  // with a card, the session has the mouse: what it waits for is the answer
  if (state.phase === 'waiting' && !state.card) return 'waiting';
  return state.hidden ? 'hidden' : 'live';
}

export const phaseWord = (state: ComputerState): ComputerState['phase'] | 'asking' => (state.card && state.phase !== 'paused' ? 'asking' : state.phase);

/** What the tab of the Mac apps says from the other tabs: the agent acts there, or waits for the user (a card, the pause). */
export type ComputerSignal = 'quiet' | 'acting' | 'asks';
export function tabSignal(state: ComputerState | undefined): ComputerSignal {
  if (!state?.on) return 'quiet';
  if (state.card || state.phase === 'paused') return 'asks';
  return state.phase === 'acting' ? 'acting' : 'quiet';
}

export const showsPicture = (view: ComputerViewKind, state: ComputerState | undefined): boolean => (view === 'live' || view === 'paused') && !state?.hidden;

const STEPS = ['install', 'screen', 'accessibility'] as const;

export interface SetupStep {
  id: (typeof STEPS)[number];
  status: 'todo' | 'doing' | 'done';
  /** what it takes is shown, with its buttons */
  open: boolean;
}

export function setupSteps({ missing, phase }: ComputerState): SetupStep[] {
  // the permissions are asked of the driver: without it, nothing is known of them
  const noDriver = missing.includes('install');
  const done = (id: SetupStep['id']) => !noDriver && !missing.includes(id);
  const current = STEPS.find((id) => !done(id));
  return STEPS.map((id) => {
    if (done(id)) return { id, status: 'done', open: false };
    // the install is under way once asked for, a permission as soon as it is the next one to give
    const doing = id === 'install' ? phase === 'installing' : !noDriver && id === current;
    return { id, status: doing ? 'doing' : 'todo', open: id === current };
  });
}

/** Whether to ask `check` again: the user gives a permission in macOS's settings, which tells nobody. */
export const waitsForPermission = (state: ComputerState): boolean =>
  !state.failure && setupSteps(state).some((step) => step.id !== 'install' && step.status === 'doing');

/** The session the bar at the top is about: the one that asks, is paused or has the mouse. */
export function barSession(computers: Record<string, ComputerState>): string | null {
  const on = Object.entries(computers).filter(([, state]) => state.on);
  const found = on.find(([, state]) => state.card) ?? on.find(([, state]) => state.phase === 'paused') ?? on.find(([id, state]) => state.holder === id);
  return found?.[0] ?? null;
}

/** Whether the page shows this session's Mac apps now, with their own Stop. */
export const seesComputer = (state: Pick<CommandPostState, 'view' | 'settingsOpen' | 'selectedId' | 'panelView' | 'automataOpen' | 'teamsOpen' | 'recapOpen' | 'addons'>, sessionId: string): boolean =>
  state.view === 'focus' && !state.settingsOpen && !state.automataOpen && !state.teamsOpen && !state.recapOpen && !state.addons
  && state.selectedId === sessionId && state.panelView === 'computer';

/** The lines of a text to type, and which ones it ends with Return: in a terminal, those run. */
export function linesOf(text: string): { text: string; entered: boolean }[] {
  const lines = text.split('\n');
  return lines.map((line, index) => ({ text: line, entered: index < lines.length - 1 })).filter((line, index) => index < lines.length - 1 || line.text || !index);
}

const KEY_SIGNS: Record<string, string> = {
  cmd: '⌘', command: '⌘', shift: '⇧', option: '⌥', alt: '⌥', ctrl: '⌃', control: '⌃', return: '↵', enter: '↵', tab: '⇥', escape: 'Esc', esc: 'Esc',
  delete: '⌫', backspace: '⌫', up: '↑', down: '↓', left: '←', right: '→',
};
/** A chord as the keyboard shows it. */
export const keysOf = (chord: string): string[] => chord.split('+').map((part) => KEY_SIGNS[part.trim().toLowerCase()] ?? part.trim().toUpperCase());

/** A click on the bar: that session's Mac apps, whatever lies over the sessions. */
export function goToComputer(sessionId: string, store: () => CommandPostState): void {
  const sessions = store();
  sessions.openSettings(false);
  // the panel of a new session covers them on a narrow window
  sessions.closeLauncher();
  sessions.setView('focus');
  sessions.show(sessionId);
  // a session in a window of its own is shown there, not here
  if (store().selectedId === sessionId) sessions.showPanel('computer');
}
