// What this page may ask of the server: everything on a browser of this computer (no scope), and on a linked phone
// what the server says it may (hello.device.scope, then `deviceScope`, server/src/devices/linked/device_scope.rs). The page hides what is
// not allowed instead of showing buttons that end in a refusal; the server refuses it whatever the page shows. A phone
// the desktop gave full access is limited by nothing: it shows what a browser of this computer shows.
import { type DeviceScope, MASTER_ONLY_PREFERENCES } from '../../shared/devices.ts';
import type { ClientMessage, Preferences } from '../../shared/protocol.ts';

/** Whether this page is a linked device's (it has a scope): what is about the phone itself, its notifications, its layout. */
export const isDevice = (scope: DeviceScope | null): scope is DeviceScope => scope !== null;

/** Whether this page is held to its scope: a linked device's without full access. What only makes sense at the computer is not shown there. */
export const isLimited = (scope: DeviceScope | null): boolean => scope !== null && !scope.full;

const allows = (scope: DeviceScope | null, type: ClientMessage['t']) => scope === null || scope.full === true || scope.messages.includes(type);

/**
 * Whether this page may send a message of this type: always without a scope or with full access. `machine`: for a session
 * of a machine, what that machine lets this computer do, on top of the page's own scope.
 */
export const can = (scope: DeviceScope | null, type: ClientMessage['t'], machine: DeviceScope | null = null): boolean => allows(scope, type) && allows(machine, type);

/** Whether this page may change this setting (a `preferences` message carrying it): always without a scope; the devices' permissions never from a device. */
export function canSet(scope: DeviceScope | null, key: keyof Preferences): boolean {
  if (scope === null) return true;
  if (scope.full) return !(MASTER_ONLY_PREFERENCES as readonly string[]).includes(key);
  return can(scope, 'preferences') && scope.preferences.includes(key);
}

/**
 * The settings changed between `before` and `after` that this page may send, and only those: what was not changed is
 * never sent back, so a setting changed elsewhere meanwhile (another panel, another device) keeps its new value. On a
 * linked phone only the settings it may change; everything but the devices' permissions with full access.
 */
export function changedSettings(scope: DeviceScope | null, before: Preferences, after: Preferences): Partial<Preferences> {
  const changed = (Object.keys(after) as (keyof Preferences)[]).filter((key) => canSet(scope, key) && JSON.stringify(after[key]) !== JSON.stringify(before[key]));
  return Object.fromEntries(changed.map((key) => [key, after[key]])) as Partial<Preferences>;
}
