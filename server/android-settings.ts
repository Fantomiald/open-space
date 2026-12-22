// The settings of an Android emulator, to test an app: the same ones as a simulator's (server/simulator-settings.ts), read
// from the device and set through `adb`. What goes to the device's own shell is a word of ours, or whole in single quotes.
import path from 'node:path';
import { type Answer, isRoute, openableUrl, type Permission, placeOf, type SimulatorSettings, type SimulatorSettingsAction, type TextSize } from '../shared/simulator-settings.ts';
import type { Ran } from './simulators.ts';

/** Asks `adb` about one device. */
export type Adb = (args: readonly string[], timeout?: number) => Promise<Ran>;
/** a heavy file sent to the device */
export const SENT_MS = 5 * 60_000;

/** Android's text sizes, by the names of iOS's: a scale of the usual size. */
const SCALES: Partial<Record<TextSize, number>> = { small: 0.85, large: 1, 'extra-large': 1.15, 'extra-extra-large': 1.3, 'extra-extra-extra-large': 1.5, 'accessibility-medium': 1.8, 'accessibility-large': 2 };
export const ANDROID_SIZES = Object.keys(SCALES) as TextSize[];

const NAMES: Partial<Record<Permission, string[]>> = {
  camera: ['CAMERA'], microphone: ['RECORD_AUDIO'], photos: ['READ_MEDIA_IMAGES', 'READ_MEDIA_VIDEO', 'READ_MEDIA_VISUAL_USER_SELECTED', 'READ_EXTERNAL_STORAGE'], notifications: ['POST_NOTIFICATIONS'],
  location: ['ACCESS_FINE_LOCATION', 'ACCESS_COARSE_LOCATION'], contacts: ['READ_CONTACTS', 'WRITE_CONTACTS'], calendar: ['READ_CALENDAR', 'WRITE_CALENDAR'], motion: ['ACTIVITY_RECOGNITION'],
};
const FULL = (name: string) => `android.permission.${name}`;

/** For the device's shell, which reads the words of `adb shell` again. */
export const shellWord = (text: string) => `'${text.replaceAll("'", "'\\''")}'`;

/** What the user answered to an app, by `dumpsys package`: only the permissions it asks for. */
export function androidAnswers(dump: string): Partial<Record<Permission, Answer>> {
  const said = new Map([...dump.matchAll(/android\.permission\.(\w+): granted=(true|false)(?:, flags=\[([^\]]*)\])?/g)].map(([, name, granted, flags]) => [name, granted === 'true' ? 'granted' : /USER_SET|USER_FIXED/.test(flags ?? '') ? 'denied' : 'ask'] as const));
  return Object.fromEntries((Object.keys(NAMES) as Permission[]).flatMap((permission): [Permission, Answer][] => {
    const answers = NAMES[permission]!.flatMap((name) => said.get(name) ?? []);
    return answers.length ? [[permission, answers.includes('granted') ? 'granted' : answers.includes('denied') ? 'denied' : 'ask']] : [];
  }));
}

export async function readAndroid(adb: Adb, bundleId: string | null, place: string | null): Promise<SimulatorSettings> {
  const said = async (...args: string[]) => (await adb(['shell', ...args])).stdout.toString().trim();
  const [night, contrast, scale, permissions] = await Promise.all([said('cmd', 'uimode', 'night'), said('settings', 'get', 'secure', 'high_text_contrast_enabled'), said('settings', 'get', 'system', 'font_scale'), bundleId ? said('dumpsys', 'package', bundleId) : '']);
  const size = Number(scale) || 1;
  return {
    appearance: /yes/.test(night) ? 'dark' : /no/.test(night) ? 'light' : null, contrast: contrast === '1',
    textSize: ANDROID_SIZES.reduce((best, each) => (Math.abs(SCALES[each]! - size) < Math.abs(SCALES[best]! - size) ? each : best)), sizes: ANDROID_SIZES,
    place, bundleId, permissions: bundleId ? androidAnswers(permissions) : null,
  };
}

export async function setAndroid(adb: Adb, action: Exclude<SimulatorSettingsAction, { kind: 'erase' | 'read' }>, media: (upload: string) => string | null): Promise<void> {
  const must = async (...args: string[]) => {
    const done = await adb(args, args[0] === 'push' ? SENT_MS : undefined), said = done.stdout.toString();
    if (done.code || /^Error\b|^Exception\b/m.test(said)) throw new Error(done.stderr || said.trim().slice(0, 500) || `adb ${args[1]}`);
  };
  const shell = (...args: string[]) => must('shell', ...args);
  const answer = async (bundleId: string, permission: Permission, given: Answer) => {
    const names = NAMES[permission];
    if (!names) throw new Error('Android has no such permission');
    // an app asks for some of them only: refused for the others, one is enough
    const done = await Promise.all(names.map(async (name) => {
      if (given === 'ask') await adb(['shell', 'pm', 'clear-permission-flags', bundleId, FULL(name), 'user-set', 'user-fixed']);
      const { code, stdout, stderr } = await adb(['shell', 'pm', given === 'granted' ? 'grant' : 'revoke', bundleId, FULL(name)]);
      if (given === 'denied' && !code) await adb(['shell', 'pm', 'set-permission-flags', bundleId, FULL(name), 'user-set', 'user-fixed']);
      return code || /Exception/.test(`${stdout}${stderr}`) ? stderr || stdout.toString() : null;
    }));
    if (!done.includes(null)) throw new Error((done[0] ?? '').trim().split('\n')[0].slice(0, 300) || 'this app does not ask for it');
  };
  switch (action.kind) {
    case 'appearance': return shell('cmd', 'uimode', 'night', action.value === 'dark' ? 'yes' : 'no');
    case 'contrast': return shell('settings', 'put', 'secure', 'high_text_contrast_enabled', action.on ? '1' : '0');
    case 'textSize': {
      const scale = SCALES[action.value];
      if (!scale) throw new Error('Android has no such text size');
      return shell('settings', 'put', 'system', 'font_scale', String(scale));
    }
    case 'place': {
      const point = action.place === null || isRoute(action.place) ? null : placeOf(action.place);
      if (!point) throw new Error('unknown place');
      const [latitude, longitude] = point.split(',');
      return must('emu', 'geo', 'fix', longitude, latitude);
    }
    case 'permission': return answer(action.bundleId, action.permission, action.answer);
    case 'askAgain': {
      const asked = Object.keys(androidAnswers((await adb(['shell', 'dumpsys', 'package', action.bundleId])).stdout.toString())) as Permission[];
      for (const each of asked) await answer(action.bundleId, each, 'ask');
      return;
    }
    case 'notify': throw new Error('Android takes no notification from outside of the app');
    case 'open': {
      const url = openableUrl(action.url);
      if (!url) throw new Error('this link cannot be opened');
      return shell('am', 'start', '-W', '-a', 'android.intent.action.VIEW', '-d', shellWord(url));
    }
    case 'media': {
      const files = action.uploads.map(media);
      if (!files.length || files.some((file) => !file || /\.vcf$/i.test(file))) throw new Error('no picture nor video');
      for (const file of files as string[]) {
        const there = `/sdcard/Pictures/${path.basename(file).replace(/[^\w.-]/g, '_')}`;
        await must('push', file, there);
        await shell('content', 'call', '--uri', 'content://media', '--method', 'scan_file', '--arg', there);
      }
    }
  }
}
