import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { uprightDelta, uprightPoint, type SimulatorDevice } from '../../shared/simulator.ts';
import { pinches } from '../lib/platform.ts';
import { deviceGroups, keyInput, typedChange, missingFor, proposedDevice, screenFraction } from './simulator.ts';

const device = (name: string, more: Partial<SimulatorDevice> = {}): SimulatorDevice => ({ udid: name, name, version: 'iOS 27.3', family: 'iphone', booted: false, sessionId: null, last: false, ...more });

describe('the devices to pick from', () => {
  const devices = [device('iPhone 18 Pro'), device('iPhone 17', { booted: true }), device('iPhone 17 Pro', { version: 'iOS 26.5' })];

  it('puts those on first, then the others by iOS', () => {
    assert.deepEqual(deviceGroups(devices, '').map((group) => [group.version, group.devices.map((each) => each.name)]), [[null, ['iPhone 17']], ['iOS 27.3', ['iPhone 18 Pro']], ['iOS 26.5', ['iPhone 17 Pro']]]);
  });

  it('finds by name and iOS, whatever the order of the words', () => {
    assert.deepEqual(deviceGroups(devices, ' 26 pro').flatMap((group) => group.devices.map((each) => each.name)), ['iPhone 17 Pro']);
    assert.deepEqual(deviceGroups(devices, 'pixel'), []);
  });

  it('offers the last one used, else the newest iPhone, never one already on or taken', () => {
    assert.equal(proposedDevice([device('iPad mini', { family: 'ipad' }), device('iPhone Air')])?.name, 'iPhone Air');
    assert.equal(proposedDevice([device('iPhone Air'), device('iPad mini', { family: 'ipad', last: true })])?.name, 'iPad mini');
    assert.equal(proposedDevice([device('a', { last: true, sessionId: 's2' }), device('b', { booted: true }), device('c')])?.name, 'c');
    assert.equal(proposedDevice([]), null);
  });
});

describe('the user’s hand on the screen', () => {
  it('gives fractions of the screen, held to its edges', () => {
    const box = { left: 100, top: 50, width: 200, height: 400 };
    assert.deepEqual(screenFraction(box, { clientX: 150, clientY: 250 }), { x: 0.25, y: 0.5 });
    assert.deepEqual(screenFraction(box, { clientX: 0, clientY: 900 }), { x: 0, y: 1 });
    assert.deepEqual(screenFraction({ ...box, width: 0 }, { clientX: 100, clientY: 50 }), { x: 0, y: 0 });
  });

  it('reads the turned screen on the upright one', () => {
    assert.deepEqual(uprightPoint('portrait', 0.2, 0.3), { x: 0.2, y: 0.3 });
    assert.deepEqual(uprightPoint('landscape_left', 0, 0), { x: 0, y: 1 });
    assert.deepEqual(uprightPoint('landscape_left', 1, 0), { x: 0, y: 0 });
    assert.deepEqual(uprightDelta('landscape_left', 0, 0.5), { dx: 0.5, dy: -0 });
  });

  it('sends keys by name, text as it reads, and leaves ⌘V to the paste', () => {
    const key = (name: string, held = {}) => keyInput({ key: name, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...held }, true);
    assert.deepEqual(key('Enter'), { kind: 'key', key: 'Enter' });
    assert.deepEqual(key('Tab'), { kind: 'key', key: 'Tab' });
    assert.deepEqual(key('é'), { kind: 'text', text: 'é' });
    assert.deepEqual(key('a', { metaKey: true }), { kind: 'shortcut', letter: 'a' });
    for (const [name, held] of [['v', { metaKey: true }], ['Shift', {}], ['Dead', {}], ['c', { ctrlKey: true }], ['Tab', { shiftKey: true }]] as const) assert.equal(key(name, held), null, name);
  });
});

describe('the devices of both systems', () => {
  const device = (name: string, more: Partial<SimulatorDevice> = {}): SimulatorDevice => ({ udid: name, name, version: 'iOS 27.3', family: 'iphone', booted: false, sessionId: null, last: false, ...more });
  const android = { platform: 'android', version: 'Android 16' } as const;
  const all = [device('iPhone 18', { last: true }), device('Vide', { ...android, broken: 'system-images;android-36;default;arm64-v8a' }), device('Pixel', android)];

  it('are proposed for the app that runs on them, one that cannot start never is', () => {
    assert.deepEqual([undefined, 'xcode', 'gradle', 'expo'].map((kind) => proposedDevice(all, kind as AppKind)?.name), ['iPhone 18', 'iPhone 18', 'Pixel', 'iPhone 18']);
    assert.equal(proposedDevice(all.slice(0, 2), 'gradle'), null);
  });

  it('are asked for by what the app needs, and Android where Apple’s cannot be', () => {
    assert.deepEqual([missingFor('gradle', 'ready', 'noSdk'), missingFor('gradle', 'notMac', 'noEmulator'), missingFor('gradle', 'notMac', 'ready')], ['noSdk', 'noEmulator', null]);
    assert.deepEqual([missingFor('xcode', 'notMac', 'ready'), missingFor('xcode', 'ready', 'noSdk')], ['notMac', null]);
    assert.deepEqual([missingFor('expo', 'notMac', 'noSdk'), missingFor('expo', 'noXcode', 'noSdk'), missingFor(undefined, 'intel', 'ready')], ['noSdk', 'noXcode', null]);
  });

  it('are shown together or one system at a time', () => {
    const names = (platform?: 'ios' | 'android') => deviceGroups(all, '', platform).flatMap((group) => group.devices.map((each) => each.name));
    assert.deepEqual([names(), names('ios'), names('android')], [['iPhone 18', 'Vide', 'Pixel'], ['iPhone 18'], ['Vide', 'Pixel']]);
  });
});

it('says what a phone’s keyboard changed in its field', () => {
  assert.deepEqual(typedChange('', 'é'), { erased: 0, typed: 'é' });
  assert.deepEqual(typedChange('bonjou', 'bonjour'), { erased: 0, typed: 'r' });
  assert.deepEqual(typedChange('teh', 'the '), { erased: 2, typed: 'he ' });
  assert.deepEqual(typedChange('ok👍', 'ok'), { erased: 1, typed: '' });
});

it('takes Ctrl for its shortcuts on Windows and Linux, and leaves AltGr its signs', () => {
  const key = (name: string, held = {}) => keyInput({ key: name, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...held }, false);
  assert.deepEqual(key('a', { ctrlKey: true }), { kind: 'shortcut', letter: 'a' });
  assert.equal(key('v', { ctrlKey: true }), null, 'comes as a paste');
  assert.equal(key('a', { metaKey: true }), null);
  assert.deepEqual(key('@', { ctrlKey: true, altKey: true }), { kind: 'text', text: '@' });
  assert.equal(key('a', { ctrlKey: true, altKey: true }), null);
});

it('pinches with Option on a Mac, with Ctrl elsewhere', () => {
  const option = { altKey: true, ctrlKey: false }, control = { altKey: false, ctrlKey: true };
  assert.deepEqual([pinches(option, true), pinches(control, true), pinches(option, false), pinches(control, false)], [true, false, false, true]);
});
