// The devices a session's simulator is picked from (SimulatorView). Pure functions.
import type { AppKind } from '../../shared/simulator-app.ts';
import { IS_MAC } from '../lib/platform.ts';
import { type AndroidSupport, SIMULATOR_KEYS, type SimulatorDevice, type SimulatorInput, type SimulatorSupport } from '../../shared/simulator.ts';

export type PhonePlatform = 'ios' | 'android';
export const platformOf = ({ platform }: { platform?: 'android' }): PhonePlatform => platform ?? 'ios';

export interface DeviceGroup { version: string | null; devices: SimulatorDevice[] }

/** The devices of a platform, or of both, whose name or version holds every word typed: those on first (`version` null), then the others by iOS, the newest first. */
export function deviceGroups(devices: readonly SimulatorDevice[], query: string, platform: PhonePlatform | 'all' = 'all'): DeviceGroup[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = devices.filter((device) => (platform === 'all' || platformOf(device) === platform) && words.every((word) => `${device.name} ${device.version}`.toLowerCase().includes(word)));
  const on = found.filter((device) => device.booted || device.sessionId);
  const off = found.filter((device) => !on.includes(device));
  const versions = [...new Set(off.map((device) => device.version))];
  return [...(on.length ? [{ version: null, devices: on }] : []), ...versions.map((version) => ({ version, devices: off.filter((device) => device.version === version) }))];
}

/** The device offered at once: the last one used, else the newest iPhone; never one that is another session's or was turned on elsewhere, nor one its app does not run on. */
export function proposedDevice(devices: readonly SimulatorDevice[], kind?: AppKind): SimulatorDevice | null {
  const needed = kind === 'xcode' ? 'ios' : kind === 'gradle' ? 'android' : null;
  const free = devices.filter((device) => (!needed || platformOf(device) === needed) && !device.sessionId && !device.booted && !device.broken);
  return free.find((device) => device.last) ?? free.find((device) => device.family === 'iphone') ?? free[0] ?? null;
}

/** What to install before an app shows here: nothing once a system it runs on is ready; else the nearest one, Android's where Apple's cannot be. */
export function missingFor(kind: AppKind | undefined, ios: SimulatorSupport, android: AndroidSupport): Exclude<SimulatorSupport | AndroidSupport, 'ready'> | null {
  const onIos = kind !== 'gradle', onAndroid = kind !== 'xcode';
  if ((onIos && ios === 'ready') || (onAndroid && android === 'ready')) return null;
  if (onIos && ios !== 'ready' && (!onAndroid || ios === 'noXcode')) return ios;
  return android === 'ready' ? null : android;
}

/** Where the pointer is on the screen as shown, held to its edges: a drag may end outside of it. */
export function screenFraction(box: { left: number; top: number; width: number; height: number }, pointer: { clientX: number; clientY: number }): { x: number; y: number } {
  const within = (value: number) => (Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0);
  return { x: within((pointer.clientX - box.left) / box.width), y: within((pointer.clientY - box.top) / box.height) };
}

/** What a key pressed over the screen sends, or null: Shift+Tab leaves the screen, as nothing else does from the keyboard, and ⌘V comes as a paste, with the text of the computer's clipboard. */
export function keyInput(event: { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean }, mac = IS_MAC): SimulatorInput | null {
  if ((mac ? event.ctrlKey : event.metaKey) || (event.shiftKey && event.key === 'Tab')) return null;
  const letter = event.key.toLowerCase();
  const typesSign = !mac && event.ctrlKey && event.altKey && [...event.key].length === 1 && !/^[a-z0-9]$/i.test(event.key);
  if ((event.metaKey || event.ctrlKey) && !typesSign) return !event.altKey && /^[a-z]$/.test(letter) && letter !== 'v' ? { kind: 'shortcut', letter } : null;
  const key = SIMULATOR_KEYS.find((each) => each === event.key);
  if (key) return { kind: 'key', key };
  return [...event.key].length === 1 ? { kind: 'text', text: event.key } : null;
}

export function typedChange(before: string, after: string): { erased: number; typed: string } {
  const old = [...before], now = [...after];
  let same = 0;
  while (same < old.length && old[same] === now[same]) same++;
  return { erased: old.length - same, typed: now.slice(same).join('') };
}

/** "0:14", "12:05": how long a film runs. */
export const filmTime = (ms: number) => `${Math.floor(ms / 60_000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, '0')}`;
