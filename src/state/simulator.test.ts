import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { uprightDelta, uprightPoint, type SimulatorDevice } from '../../shared/simulator.ts';
import { deviceGroups, keyInput, proposedDevice, screenFraction } from './simulator.ts';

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
    const key = (name: string, held = {}) => keyInput({ key: name, metaKey: false, ctrlKey: false, shiftKey: false, ...held });
    assert.deepEqual(key('Enter'), { kind: 'key', key: 'Enter' });
    assert.deepEqual(key('Tab'), { kind: 'key', key: 'Tab' });
    assert.deepEqual(key('é'), { kind: 'text', text: 'é' });
    assert.deepEqual(key('a', { metaKey: true }), { kind: 'shortcut', letter: 'a' });
    for (const [name, held] of [['v', { metaKey: true }], ['Shift', {}], ['Dead', {}], ['c', { ctrlKey: true }], ['Tab', { shiftKey: true }]] as const) assert.equal(key(name, held), null, name);
  });
});
