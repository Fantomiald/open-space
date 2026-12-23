// The phones of the sessions, iOS and Android: one place to ask, whichever of the two engines holds the device
// (server/simulators.ts, server/emulators.ts). A session may have both side by side.
import type http from 'node:http';
import type { WebSocket } from 'ws';
import { isAndroid, type PictureQuality, placeOfSimulator, sessionOfSimulator, type SimulatorAction, type SimulatorDevice, type SimulatorFold, type SimulatorInput, type SimulatorState, simulatorsOf } from '../shared/simulator.ts';
import type { Emulators } from './emulators.ts';
import type { Simulators } from './simulators.ts';

export class Phones {
  readonly ios: Simulators;
  readonly android: Emulators;

  private readonly onGone: (sessionId: string) => void;

  /** `onGone`: a session's device left for one that could not take its place. */
  constructor(ios: Simulators, android: Emulators, onGone: (sessionId: string) => void) { this.ios = ios; this.android = android; this.onGone = onGone; }

  /** Whether a session may have a device here at all. */
  get ready(): boolean { return this.ios.support === 'ready' || this.android.support === 'ready'; }

  private of(sessionId: string): Simulators | Emulators { return this.android.has(sessionId) ? this.android : this.ios; }
  private taking(udid: string): Simulators | Emulators { return isAndroid(udid) ? this.android : this.ios; }

  states(): Record<string, SimulatorState> { return { ...this.ios.states(), ...this.android.states() }; }

  async devices(): Promise<SimulatorDevice[]> {
    const listed = await Promise.all([this.ios.support === 'ready' ? this.ios.devices() : [], this.android.devices().catch(() => [])]);
    return listed.flat();
  }

  async check() { await Promise.all([this.ios.check(), this.android.check()]); }

  async act(sessionId: string, action: SimulatorAction) {
    switch (action.kind) {
      case 'start': if (action.beside) await this.startBeside(sessionId, action.udid); else await this.start(sessionId, action.udid); return;
      case 'copy': return this.taking(action.udid).act(sessionId, action);
      case 'check': return this.check();
      case 'devices': case 'elements': return;
      case 'stop': return this.stop(sessionId);
      default: return this.of(sessionId).act(sessionId, action);
    }
  }

  /** The device takes the place of the session's, the other kind's included: only that one goes, those beside stay. */
  async start(sessionId: string, udid: string) {
    const engine = this.taking(udid), other = engine === this.ios ? this.android : this.ios;
    if (other.has(sessionId)) {
      const device = (await engine.devices()).find((each) => each.udid === udid);
      if (!device || device.broken) throw new Error('unknown device');
      if (device.sessionId) throw new Error('this device is used by another session');
      if (!other.has(sessionId)) return;
    }
    await this.instead(sessionId, this.taking(udid), (engine) => engine.start(sessionId, udid));
  }

  /** One of the engines takes the session's place from the other, a start still under way there included. The page is told only once, by the new device: an empty place would call off the launch that waits for it. */
  private async instead<T>(sessionId: string, engine: Simulators | Emulators, take: (engine: Simulators | Emulators) => Promise<T>): Promise<T> {
    const other = engine === this.ios ? this.android : this.ios, had = other.has(sessionId);
    const leaving = other.stopOne(sessionId, true);
    try { return await take(engine); } finally {
      if (had && !engine.has(sessionId) && !other.has(sessionId)) this.onGone(sessionId);
      await leaving;
    }
  }

  startBeside(sessionId: string, udid: string) { return this.taking(udid).startBeside(sessionId, udid); }

  /** The session's device, started if it has none: of the kind asked for, whatever it has. */
  async ensure(sessionId: string, kind?: 'ios' | 'android'): Promise<string> {
    const engine = kind === 'android' ? this.android : kind === 'ios' ? this.ios : this.android.has(sessionId) || this.ios.support !== 'ready' ? this.android : this.ios;
    return this.instead(sessionId, engine, (each) => each.ensure(sessionId));
  }

  liveOf(sessionId: string): string[] { return simulatorsOf([...this.ios.liveOf(sessionId), ...this.android.liveOf(sessionId)], sessionId); }
  async stopAll(sessionId: string) { await Promise.all([this.ios.stopAll(sessionId), this.android.stopAll(sessionId)]); }
  async stop(sessionId: string) { await (placeOfSimulator(sessionId) ? this.of(sessionId).stopOne(sessionId) : this.stopAll(sessionOfSimulator(sessionId))); }

  erase(sessionId: string) { return this.of(sessionId).erase(sessionId); }
  stream(sessionId: string, socket: WebSocket, quality?: PictureQuality) { return this.of(sessionId).stream(sessionId, socket, quality); }
  watch(sessionId: string, res: http.ServerResponse) { return this.of(sessionId).watch(sessionId, res); }
  input(sessionId: string, input: SimulatorInput) { return this.of(sessionId).input(sessionId, input); }
  capture(sessionId: string) { return this.of(sessionId).capture(sessionId); }
  film(sessionId: string) { return this.of(sessionId).film(sessionId); }
  elements(sessionId: string) { return this.of(sessionId).elements(sessionId); }

  touch(sessionId: string, x: number, y: number, ms?: number) { return this.of(sessionId).touch(sessionId, x, y, ms); }
  swipe(sessionId: string, from: { x: number; y: number }, to: { x: number; y: number }, ms?: number) { return this.of(sessionId).swipe(sessionId, from, to, ms); }
  write(sessionId: string, text: string) { return this.of(sessionId).write(sessionId, text); }
  button(sessionId: string, button: 'home' | 'rotate' | 'back') { return button === 'back' ? this.android.button(sessionId, button) : this.of(sessionId).button(sessionId, button); }
  foldAndWait(sessionId: string, to: SimulatorFold) { return this.of(sessionId).foldAndWait(sessionId, to); }
  look(sessionId: string) { return this.of(sessionId).look(sessionId); }
  agentSize(sessionId: string) { return this.of(sessionId).agentSize(sessionId); }
  listElements(sessionId: string) { return this.of(sessionId).listElements(sessionId); }
  touchElement(sessionId: string, ref: string, long: boolean) { return this.of(sessionId).touchElement(sessionId, ref, long); }
  settle(sessionId: string) { return this.of(sessionId).settle(sessionId); }

  shutdown() { this.ios.shutdown(); this.android.shutdown(); }
}
