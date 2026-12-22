// What the user, or the agent, sets on a session's simulator to test an app (server/simulator-settings.ts).

/** iOS's text sizes, by simctl's names, the smallest first; the last five are those of its accessibility settings. */
export const TEXT_SIZES = [
  'extra-small', 'small', 'medium', 'large', 'extra-large', 'extra-extra-large', 'extra-extra-extra-large',
  'accessibility-medium', 'accessibility-large', 'accessibility-extra-large', 'accessibility-extra-extra-large', 'accessibility-extra-extra-extra-large',
] as const;
export type TextSize = (typeof TEXT_SIZES)[number];

/** The permissions simctl can answer for an app; the camera is not among them. */
export const PERMISSIONS = ['photos', 'location', 'contacts', 'calendar', 'reminders', 'microphone', 'motion', 'media-library'] as const;
/** Those only an Android device answers for. */
export const ANDROID_PERMISSIONS = ['camera', 'notifications'] as const;
export const ALL_PERMISSIONS = [...PERMISSIONS, ...ANDROID_PERMISSIONS] as const;
export type Permission = (typeof ALL_PERMISSIONS)[number];
/** `ask`: iOS asks again the next time the app needs it */
export const ANSWERS = ['ask', 'granted', 'denied'] as const;
export type Answer = (typeof ANSWERS)[number];

/** Where the device may be: a city, or a way it goes along (simctl's own). */
export const CITIES = { paris: '48.8566,2.3522', london: '51.5074,-0.1278', newYork: '40.7128,-74.006', sanFrancisco: '37.7749,-122.4194', tokyo: '35.6762,139.6503' } as const;
export const ROUTES = ['City Run', 'City Bicycle Ride', 'Freeway Drive'] as const;
export type City = keyof typeof CITIES;

export interface SimulatorSettings {
  /** null: this iOS has no such setting */
  appearance: 'light' | 'dark' | null;
  contrast: boolean | null;
  textSize: TextSize | null;
  /** the sizes this device has, all of them when none is told */
  sizes?: TextSize[];
  /** "lat,lon" or a route, null when none was set from here */
  place: string | null;
  /** the app the permissions and the notifications are for */
  bundleId: string | null;
  permissions: Partial<Record<Permission, Answer>> | null;
}

export type SimulatorSettingsAction =
  | { kind: 'read'; bundleId?: string }
  | { kind: 'appearance'; value: 'light' | 'dark' }
  | { kind: 'contrast'; on: boolean }
  | { kind: 'textSize'; value: TextSize }
  | { kind: 'place'; place: string | null }
  | { kind: 'permission'; bundleId: string; permission: Permission; answer: Answer }
  | { kind: 'askAgain'; bundleId: string }
  | { kind: 'notify'; bundleId: string; payload: string }
  | { kind: 'open'; url: string }
  | { kind: 'media'; uploads: string[] }
  | { kind: 'erase' };

/** What a push notification may weigh, for iOS. */
export const MAX_PAYLOAD = 4096;
export const MAX_URL = 2000;
export const MAX_MEDIA = 20;
/** What the photo library and the contacts of a device take. */
export const MEDIA = /\.(?:jpe?g|png|heic|gif|mp4|mov|m4v|vcf)$/i;

/** "45.18, 5.72" as simctl takes it, or null when it is no place on Earth. */
export function placeOf(text: string): string | null {
  const [latitude, longitude, ...more] = text.split(',').map((part) => part.trim());
  const plain = /^-?\d{1,3}(?:\.\d{1,10})?$/;
  if (more.length || !plain.test(latitude ?? '') || !plain.test(longitude ?? '')) return null;
  return Math.abs(Number(latitude)) <= 90 && Math.abs(Number(longitude)) <= 180 ? `${latitude},${longitude}` : null;
}

export const isRoute = (place: string) => (ROUTES as readonly string[]).includes(place);

/** A web address or a link of an app; never a file of the computer, nor anything a command could read as an option. */
export function openableUrl(text: string): string | null {
  const url = text.trim();
  if (!url || url.length > MAX_URL || /[\s\0]/.test(url)) return null;
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(url)?.[1].toLowerCase();
  return scheme && scheme !== 'file' && scheme !== 'javascript' && scheme !== 'data' ? url : null;
}

/** A notification iOS takes: an object with its `aps`, light enough; its text as sent, or null. */
export function pushPayload(text: string): string | null {
  if (new TextEncoder().encode(text).length > MAX_PAYLOAD) return null;
  try {
    const payload = JSON.parse(text) as { aps?: unknown } | null;
    return payload && typeof payload === 'object' && !Array.isArray(payload) && payload.aps && typeof payload.aps === 'object' ? text : null;
  } catch { return null; }
}
