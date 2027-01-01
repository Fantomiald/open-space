// Computer use: a session's agent uses the apps of the Mac. These are the types the server and the page share.
// What may be done is decided by server/drivers/src/computer/.

export interface ComputerApp {
  /** '' when macOS gives the app none */
  bundleId: string;
  name: string;
}

export type ComputerPhase = 'off' | 'missing' | 'installing' | 'ready' | 'waiting' | 'acting' | 'paused';

export type ComputerMissing = 'system' | 'install' | 'screen' | 'accessibility';

/**
 * Why a card asks: an app not agreed yet ('new'), or one that asks at each action: a password manager, System Settings,
 * a terminal, an automation tool, Snowkite itself, an app that runs code. 'files' is the Finder: agreed once, but it opens programs too.
 */
export type ComputerReason = 'new' | 'files' | 'passwords' | 'system' | 'terminal' | 'code' | 'automation' | 'atrium';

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
  /** 'allow' is for this action only */
  once: boolean;
  reason: ComputerReason;
  /** it may be agreed to for good: an ordinary app, alone to bear its identifier */
  always: boolean;
  /** with `once`: it may be agreed to for the session instead; not said by an older server */
  session?: boolean;
  asked: ComputerAsked;
}

export interface ComputerState {
  on: boolean;
  phase: ComputerPhase;
  app: ComputerApp | null;
  card: ComputerCard | null;
  /** the session that acts */
  holder: string | null;
  /** why the picture is withheld */
  hidden: 'password' | null;
  missing: ComputerMissing[];
  /** the program macOS gives the permissions to */
  host: string;
  failure?: string;
}

export type ComputerSupport = 'yes' | 'notMac' | 'oldMac';

/** `allow`: this action or this session, as its card says; `session`: this session, on a card with `session`; `always`: every session from now on, until taken back in Settings. */
export type ComputerAnswer = 'allow' | 'session' | 'always' | 'refuse';
