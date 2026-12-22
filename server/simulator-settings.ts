// The settings of a session's simulator, to test an app: read from the device each time, since the user changes them in iOS
// too, and set through simctl. The user and the agent set the same ones.
import path from 'node:path';
import { type Answer, isRoute, openableUrl, type Permission, PERMISSIONS, placeOf, pushPayload, type SimulatorSettings, type SimulatorSettingsAction, TEXT_SIZES } from '../shared/simulator-settings.ts';
import { isAndroid } from '../shared/simulator.ts';
import { type Adb, readAndroid, setAndroid } from './android-settings.ts';
import type { Run } from './simulators.ts';

const XCRUN = '/usr/bin/xcrun';
const SQLITE = '/usr/bin/sqlite3';
const PLUTIL = '/usr/bin/plutil';
/** iOS's own names of the permissions, in the device's database; the location has a file of its own. */
const SERVICES: Partial<Record<string, Permission>> = {
  kTCCServicePhotos: 'photos', kTCCServiceAddressBook: 'contacts', kTCCServiceCalendar: 'calendar', kTCCServiceReminders: 'reminders',
  kTCCServiceMicrophone: 'microphone', kTCCServiceMotion: 'motion', kTCCServiceMediaLibrary: 'media-library',
};
const VERBS: Record<Answer, string> = { ask: 'reset', granted: 'grant', denied: 'revoke' };

export interface SimulatorSettingsDeps {
  run: Run;
  /** where Xcode keeps the devices */
  devices: string;
  liveDevice: (sessionId: string) => string | null;
  /** asks `adb` about an Android emulator live in a session */
  adb?: (udid: string) => Adb;
  /** the app launched in the session, for whom no other is named */
  appOf: (sessionId: string) => string | null;
  /** a file sent by the page, null when it is unknown or no picture, video nor contact */
  media: (upload: string) => string | null;
  /** blanks the session's device, and starts it again */
  erase: (sessionId: string) => Promise<void>;
  onState: (sessionId: string, settings: SimulatorSettings) => void;
}

/** What iOS answered to an app, as the device's database holds it ("kTCCServicePhotos|2" a line) and its location file. */
export function answersOf(rows: string, location: string): Partial<Record<Permission, Answer>> {
  const answers = Object.fromEntries(PERMISSIONS.map((permission) => [permission, 'ask'])) as Record<Permission, Answer>;
  for (const row of rows.split('\n')) {
    const [service, value] = row.trim().split('|');
    const permission = SERVICES[service];
    if (permission) answers[permission] = Number(value) >= 2 ? 'granted' : 'denied';
  }
  const allowed = Number(location.trim() || Number.NaN);
  if (allowed === 1) answers.location = 'denied';
  else if (allowed > 1) answers.location = 'granted';
  return answers;
}

export class SimulatorSettingsControl {
  private readonly deps: SimulatorSettingsDeps;
  /** where each device was put: simctl does not say it */
  private readonly places = new Map<string, string>();

  /** what each session asked last: the next thing waits for it, so that the last one asked is the last one done and told */
  private readonly queues = new Map<string, Promise<unknown>>();

  constructor(deps: SimulatorSettingsDeps) { this.deps = deps; }

  act(sessionId: string, action: SimulatorSettingsAction): Promise<SimulatorSettings> {
    const mine = (this.queues.get(sessionId) ?? Promise.resolve()).then(() => this.apply(sessionId, action));
    const over = mine.catch(() => {}).then(() => { if (this.queues.get(sessionId) === over) this.queues.delete(sessionId); });
    this.queues.set(sessionId, over);
    return mine;
  }

  /** Does what is asked, then tells the settings as they are, refused or not: the page shows nothing the device did not take. */
  private async apply(sessionId: string, action: SimulatorSettingsAction): Promise<SimulatorSettings> {
    const udid = this.device(sessionId);
    const failed = await (action.kind === 'erase' ? this.deps.erase(sessionId).then(() => { this.places.delete(udid); }) : this.set(udid, action)).then(() => null, (error: unknown) => ({ error }));
    if (failed && !this.deps.liveDevice(sessionId)) throw failed.error;
    const settings = await this.read(sessionId, 'bundleId' in action ? action.bundleId : undefined);
    this.deps.onState(sessionId, settings);
    if (failed) throw failed.error;
    return settings;
  }

  private async set(udid: string, action: Exclude<SimulatorSettingsAction, { kind: 'erase' }>): Promise<void> {
    if (isAndroid(udid)) {
      if (action.kind === 'read') return;
      await setAndroid(this.adb(udid), action, this.deps.media);
      if (action.kind === 'place' && action.place !== null) this.places.set(udid, action.place);
      return;
    }
    switch (action.kind) {
      case 'read': return;
      case 'appearance': return this.simctl(['ui', udid, 'appearance', action.value]);
      case 'contrast': return this.simctl(['ui', udid, 'increase_contrast', action.on ? 'enabled' : 'disabled']);
      case 'textSize': return this.simctl(['ui', udid, 'content_size', action.value]);
      case 'place': return this.goTo(udid, action.place);
      case 'permission': return this.simctl(['privacy', udid, VERBS[action.answer], action.permission, action.bundleId]);
      case 'askAgain': return this.simctl(['privacy', udid, 'reset', 'all', action.bundleId]);
      case 'notify': {
        const payload = pushPayload(action.payload);
        if (!payload) throw new Error('this is no notification');
        return this.simctl(['push', udid, action.bundleId, '-'], payload);
      }
      case 'open': {
        const url = openableUrl(action.url);
        if (!url) throw new Error('this link cannot be opened');
        return this.simctl(['openurl', udid, url]);
      }
      case 'media': {
        const files = action.uploads.map((upload) => this.deps.media(upload));
        if (!files.length || files.some((file) => !file)) throw new Error('no picture, video nor contact');
        return this.simctl(['addmedia', udid, ...files as string[]]);
      }
    }
  }

  private adb(udid: string): Adb {
    if (!this.deps.adb) throw new Error('no Android here');
    return this.deps.adb(udid);
  }

  private async goTo(udid: string, place: string | null) {
    const point = place !== null && !isRoute(place) ? placeOf(place) : place;
    if (place !== null && !point) throw new Error('unknown place');
    await this.simctl(point === null ? ['location', udid, 'clear'] : isRoute(point) ? ['location', udid, 'run', point] : ['location', udid, 'set', point]);
    if (point === null) this.places.delete(udid);
    else this.places.set(udid, point);
  }

  async read(sessionId: string, app?: string): Promise<SimulatorSettings> {
    const udid = this.device(sessionId);
    const bundleId = app ?? this.deps.appOf(sessionId);
    if (isAndroid(udid)) return readAndroid(this.adb(udid), bundleId, this.places.get(udid) ?? null);
    const option = async (name: string) => (await this.deps.run(XCRUN, ['simctl', 'ui', udid, name])).stdout.toString().trim();
    const [appearance, contrast, size, permissions] = await Promise.all([option('appearance'), option('increase_contrast'), option('content_size'), bundleId ? this.answers(udid, bundleId) : null]);
    return {
      appearance: appearance === 'light' || appearance === 'dark' ? appearance : null,
      contrast: contrast === 'enabled' ? true : contrast === 'disabled' ? false : null,
      textSize: TEXT_SIZES.find((each) => each === size) ?? null,
      place: this.places.get(udid) ?? null, bundleId, permissions,
    };
  }

  /** An app's identifier holds letters, digits, dots and dashes only (BUNDLE_ID): it goes in the query as it is. */
  private async answers(udid: string, bundleId: string) {
    const library = path.join(this.deps.devices, udid, 'data', 'Library');
    const [rows, location] = await Promise.all([
      this.deps.run(SQLITE, ['-readonly', path.join(library, 'TCC', 'TCC.db'), `select service, auth_value from access where client = '${bundleId}'`]),
      this.deps.run(PLUTIL, ['-extract', `i${bundleId.replaceAll('.', '\\.')}:.Authorization`, 'raw', '-o', '-', path.join(library, 'Caches', 'locationd', 'clients.plist')]),
    ]);
    if (rows.code) return null;
    return answersOf(rows.stdout.toString(), location.code === 0 ? location.stdout.toString() : '');
  }

  private device(sessionId: string): string {
    const udid = this.deps.liveDevice(sessionId);
    if (!udid) throw new Error('no simulator is live in this session');
    return udid;
  }

  private async simctl(args: readonly string[], input?: string) {
    const done = await this.deps.run(XCRUN, ['simctl', ...args], { input, timeout: 60_000 });
    if (done.code) throw new Error(done.stderr || `simctl ${args[0]}`);
  }
}
