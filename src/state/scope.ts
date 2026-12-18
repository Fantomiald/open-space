// What this page may ask of the server: everything on a browser of this computer (no scope), and on a linked phone
// what the server says it may (hello.device.scope, then `deviceScope`, server/device-scope.ts). The page hides what is
// not allowed instead of showing buttons that end in a refusal; the server refuses it whatever the page shows. A phone
// the desktop gave full access is limited by nothing: it shows what a browser of this computer shows.
import { type DeviceScope, MASTER_ONLY_PREFERENCES } from '../../shared/devices.ts';
import type { ClientMessage, Preferences } from '../../shared/protocol.ts';

/** Whether this page is a linked device's (it has a scope): what is about the phone itself, its notifications, its layout. */
export const isDevice = (scope: DeviceScope | null): scope is DeviceScope => scope !== null;

/** Whether this page is held to its scope: a linked device's without full access. What only makes sense at the computer is not shown there. */
export const isLimited = (scope: DeviceScope | null): boolean => scope !== null && !scope.full;

/** Whether this page may send a message of this type: always without a scope or with full access. */
export const can = (scope: DeviceScope | null, type: ClientMessage['t']): boolean => scope === null || scope.full === true || scope.messages.includes(type);

/** Whether this page may change this setting (a `preferences` message carrying it): always without a scope; the devices' permissions never from a device. */
export function canSet(scope: DeviceScope | null, key: keyof Preferences): boolean {
  if (scope === null) return true;
  if (scope.full) return !(MASTER_ONLY_PREFERENCES as readonly string[]).includes(key);
  return can(scope, 'preferences') && scope.preferences.includes(key);
}

/**
 * The settings changed between `before` and `after` that this page may send: on a linked phone only those it may change,
 * the others being its own copy (it never sends them back); everything changed without a scope; everything but the
 * devices' permissions with full access.
 */
export function changedSettings(scope: DeviceScope | null, before: Preferences, after: Preferences): Partial<Preferences> {
  if (scope === null) return after;
  if (scope.full) {
    return Object.fromEntries(Object.entries(after).filter(([key]) => !(MASTER_ONLY_PREFERENCES as readonly string[]).includes(key))) as Partial<Preferences>;
  }
  const changed = (Object.keys(after) as (keyof Preferences)[]).filter((key) => canSet(scope, key) && JSON.stringify(after[key]) !== JSON.stringify(before[key]));
  return Object.fromEntries(changed.map((key) => [key, after[key]])) as Partial<Preferences>;
}
