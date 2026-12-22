// Computer use: a session's agent uses the apps of the Mac. These are the types the server and the page share.
// What may be done is decided by server/computer-gate.ts.

export interface ComputerApp {
  /** '' when macOS gives the app none */
  bundleId: string;
  name: string;
}

export type ComputerPhase = 'off' | 'missing' | 'installing' | 'ready' | 'waiting' | 'acting' | 'paused';

export type ComputerMissing = 'system' | 'npm' | 'install' | 'screen' | 'accessibility';

/**
 * Why a card asks: an app not agreed yet ('new'), or one that asks at each action: a password manager, System Settings,
 * a terminal, an automation tool, Atrium itself, an app macOS cannot identify.
 */
export type ComputerReason = 'new' | 'passwords' | 'system' | 'terminal' | 'automation' | 'atrium' | 'unidentified';

export interface ComputerCard {
  id: string;
  app: ComputerApp;
  /** allowed for this action only, never for the session */
  once: boolean;
  reason: ComputerReason;
}

export interface ComputerState {
  on: boolean;
  phase: ComputerPhase;
  app: ComputerApp | null;
  card: ComputerCard | null;
  /** the session that has the mouse */
  holder: string | null;
  /** why the picture is withheld */
  hidden: 'password' | null;
  missing: ComputerMissing[];
  /** the program macOS gives the permissions to */
  host: string;
  failure?: string;
}

export type ComputerSupport = 'yes' | 'notMac' | 'oldMac';

export type ComputerAnswer = 'allow' | 'refuse';
