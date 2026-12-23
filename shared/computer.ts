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
 * a terminal, an automation tool, Atrium itself, an app that runs code, an app macOS cannot identify. 'files' is the Finder: agreed once, but it opens programs too.
 */
export type ComputerReason = 'new' | 'files' | 'passwords' | 'system' | 'terminal' | 'code' | 'automation' | 'atrium' | 'unidentified';

/** What the agent wants to do, as its card says it. A click is in the pixels of a picture of this size. */
export type ComputerAsked =
  | { kind: 'open' | 'look' }
  | { kind: 'type'; text: string }
  | { kind: 'press'; keys: string }
  | { kind: 'click'; button: 'left' | 'right' | 'middle'; double: boolean; at?: { x: number; y: number; width: number; height: number } }
  | { kind: 'scroll'; direction: 'up' | 'down' | 'left' | 'right' };

export interface ComputerCard {
  id: string;
  app: ComputerApp;
  /** allowed for this action only, never for the session */
  once: boolean;
  reason: ComputerReason;
  /** it may be agreed to for good: an ordinary app, alone to bear its identifier */
  always: boolean;
  asked: ComputerAsked;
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

/** `allow`: this action or this session, as its card says; `always`: every session from now on, until taken back in Settings. */
export type ComputerAnswer = 'allow' | 'always' | 'refuse';
