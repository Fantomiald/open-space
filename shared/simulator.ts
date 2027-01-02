// The iOS simulator each session may run (see server/simulators.ts): what the page shows of it and what the user does in it.

/** The lane of a session's simulator among its floating pictures (src/command/BrowserPip.tsx): no browser of Snowkite's. */
export const SIMULATOR_LANE = 97;

/** The devices a session may have side by side: each takes about 4 GB of memory (measured on iOS 27.3). */
export const MAX_SIMULATORS = 3;
/** Which device of a session: its own (0), which its app is launched on, or one put beside it. The key of the simulators, in the server and in the page. */
export const simulatorId = (sessionId: string, place = 0) => (place ? `${sessionId}.${place}` : sessionId);
export const sessionOfSimulator = (id: string) => id.split('.')[0];
export const placeOfSimulator = (id: string) => Number(id.split('.')[1] ?? 0);
/** The devices of a session among those running, its own first. */
export const simulatorsOf = (ids: readonly string[], sessionId: string) => ids.filter((id) => sessionOfSimulator(id) === sessionId).sort((a, b) => placeOfSimulator(a) - placeOfSimulator(b));

/** Whether this computer runs simulators: ready, Xcode to install, not a Mac, or a Mac without Apple Silicon (serve-sim is arm64 only). */
export type SimulatorSupport = 'ready' | 'noXcode' | 'notMac' | 'intel';

export type SimulatorOrientation = 'portrait' | 'landscape_left';

/** The folds of an iPhone Duo, as serve-sim names them: closed shows its outer screen, the others the inner one. */
export const SIMULATOR_FOLDS = ['closed', 'book', 'open'] as const;
export type SimulatorFold = (typeof SIMULATOR_FOLDS)[number];
/** The fold nearest to the angle of its hinge: 0, 130 and 180 degrees are the three. */
export const foldAt = (degrees: number): SimulatorFold => (degrees < 65 ? 'closed' : degrees < 155 ? 'book' : 'open');

/** The picture a page asks for: sharp, light for a slow connection, or light only once it falls behind. */
export const PICTURE_QUALITIES = ['auto', 'sharp', 'light'] as const;
export type PictureQuality = (typeof PICTURE_QUALITIES)[number];
/** Closes the video of a page that falls behind, which then asks for the light one. */
export const TOO_LATE_CODE = 4001;

/** Before the name of an Android emulator, in the place of an iOS device's identifier. */
export const AVD_PREFIX = 'avd:';
/** A device's identifier, as simctl gives it, or an Android emulator's name: the only forms that ever become an argument of their commands ("all" is one of simctl's too). */
export const SIMULATOR_UDID = /^(?:[0-9A-F]{8}(?:-[0-9A-F]{4}){3}-[0-9A-F]{12}|avd:[A-Za-z0-9][A-Za-z0-9._-]{0,99})$/;
export const isAndroid = (udid: string) => udid.startsWith(AVD_PREFIX);

/** Whether this computer runs Android emulators: ready, no SDK, or an SDK without its emulator. */
export type AndroidSupport = 'ready' | 'noSdk' | 'noEmulator';


export interface SimulatorDevice {
  udid: string;
  name: string;
  /** "iOS 27.3", "Android 16" */
  version: string;
  /** none for an iOS device */
  platform?: 'android';
  /** a phone's shape, or a tablet's */
  family: 'iphone' | 'ipad';
  /** it cannot start: the system image to install, gone or not whole */
  broken?: string;
  booted: boolean;
  /** the session it belongs to, when one holds it */
  sessionId: string | null;
  /** the last one a session started */
  last: boolean;
}

/** Why a simulator does not show: iOS did not answer in time, simctl refused, no picture came, or the device went off. */
export type SimulatorFailure = 'timeout' | 'boot' | 'picture' | 'off';

/** What the agent does in it, by its tool's action, shown next to its pointer. */
export type SimulatorAct = 'touch' | 'swipe' | 'type' | 'home' | 'back' | 'rotate' | 'fold' | 'screenshot' | 'elements' | 'wait';

export interface SimulatorState {
  udid: string;
  name: string;
  version: string;
  platform?: 'android';
  family: 'iphone' | 'ipad';
  phase: 'starting' | 'live' | 'failed';
  /** while it starts: made blank if asked, iOS booting, then its first picture */
  step: 'erase' | 'boot' | 'picture';
  since: number;
  /** booted by Snowkite, which shuts it down when the session rests; one already on is left on */
  owned: boolean;
  failure?: { reason: SimulatorFailure; detail: string };
  orientation: SimulatorOrientation;
  /** how an iPhone Duo is folded; none for any other device */
  fold?: SimulatorFold;
  /** the pixels of the screen shown, upright; null before its first picture */
  size: { width: number; height: number } | null;
  /** where the agent last touched, as fractions of the screen as shown; `touches` counts them, so that a view sees each new one */
  pointer: { x: number; y: number; touches: number } | null;
  /** the agent at work in it, null a few seconds after its last action */
  act: SimulatorAct | null;
  /** its screen being filmed, since when; simctl takes a moment to start, and to finish the file */
  film: { phase: 'starting' | 'on' | 'ending'; since: number } | null;
  /** the last film, kept until it is thrown away or the device goes; `id`: another one for each */
  video: { id: string; ms: number; size: number } | null;
}

/** The longest film, stopped there on its own. */
export const MAX_FILM_MS = 10 * 60_000;

/** Something on the screen, as iOS tells it to VoiceOver: its place in fractions of the screen as shown. */
export interface ScreenElement {
  type: string;
  role: string;
  label: string;
  value: string;
  /** false: a person acts on it, and VoiceOver has nothing to call it */
  named: boolean;
  enabled: boolean;
  x: number; y: number; width: number; height: number;
}

export type SimulatorAction =
  /** `beside`: next to the session's own device rather than in its place */
  | { kind: 'start' | 'copy'; udid: string; beside?: true }
  | { kind: 'rotate'; to?: SimulatorOrientation }
  | { kind: 'fold'; to: SimulatorFold }
  | { kind: 'point'; x: number; y: number; pick: boolean }
  | { kind: 'stop' | 'home' | 'back' | 'devices' | 'check' | 'elements' | 'film' | 'cut' | 'dropVideo' | SimulatorButton };

/** The other buttons of the device, and its list of open apps. */
export const SIMULATOR_BUTTONS = ['lock', 'appSwitcher', 'volumeUp', 'volumeDown'] as const;
export type SimulatorButton = (typeof SIMULATOR_BUTTONS)[number];

/** The keys sent by name; any other text goes as text, whatever the keyboard it was typed on. */
export const SIMULATOR_KEYS = ['Enter', 'Escape', 'Backspace', 'Delete', 'Tab', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'] as const;
export type SimulatorKey = (typeof SIMULATOR_KEYS)[number];

/** What the user does over the picture: x and y as fractions of the screen as shown (turned or not). */
export type SimulatorInput =
  | { kind: 'touch'; type: 'begin' | 'move' | 'end'; x: number; y: number }
  /** two fingers, the second one mirrored about the middle of the screen */
  | { kind: 'pinch'; type: 'begin' | 'move' | 'end'; x: number; y: number }
  | { kind: 'wheel'; x: number; y: number; dx: number; dy: number }
  | { kind: 'key'; key: SimulatorKey }
  | { kind: 'shortcut'; letter: string }
  | { kind: 'text'; text: string };

/** The buttons that go to every device of a session at once, when its gestures do. */
export const SHARED_BUTTONS = ['home', 'back', 'rotate', 'lock', 'appSwitcher', 'volumeUp', 'volumeDown'] as const;

/** The longest text typed or pasted at once. */
export const MAX_SIMULATOR_TEXT = 10_000;

/** A point of the screen as shown, on the upright screen the simulator reads. */
export function uprightPoint(orientation: SimulatorOrientation, x: number, y: number): { x: number; y: number } {
  return orientation === 'landscape_left' ? { x: y, y: 1 - x } : { x, y };
}

/** A move over the screen as shown, on the upright screen. */
export function uprightDelta(orientation: SimulatorOrientation, dx: number, dy: number): { dx: number; dy: number } {
  return orientation === 'landscape_left' ? { dx: dy, dy: -dx } : { dx, dy };
}
