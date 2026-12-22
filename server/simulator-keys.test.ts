import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { namedEvents, shortcutEvents, textEvents } from './simulator-keys.ts';

const usages = (text: string) => textEvents(text)?.filter((event) => event.type === 'down').map((event) => event.usage);

describe('the simulator’s keyboard', () => {
  it('types letters, digits and signs by their place on a US keyboard, with Shift where it takes it', () => {
    assert.deepEqual(usages('az'), [0x04, 0x1d]);
    assert.deepEqual(usages('A'), [0xe1, 0x04]);
    assert.deepEqual(usages('10!)'), [0x1e, 0x27, 0xe1, 0x1e, 0xe1, 0x27]);
    assert.deepEqual(usages(" -=[]\\;'`,./"), [0x2c, 0x2d, 0x2e, 0x2f, 0x30, 0x31, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38]);
    assert.deepEqual(usages('_?'), [0xe1, 0x2d, 0xe1, 0x38]);
    assert.deepEqual(usages('\n'), [0x28]);
  });

  it('releases every key it presses', () => {
    const events = textEvents('Ab?')!;
    for (const usage of new Set(events.map((event) => event.usage))) {
      assert.equal(events.filter((each) => each.usage === usage && each.type === 'down').length, events.filter((each) => each.usage === usage && each.type === 'up').length);
    }
  });

  it('leaves to the clipboard a text with a character it has not', () => {
    for (const text of ['été', 'ok 👍', '\0', '€']) assert.equal(textEvents(text), null, text);
  });

  it('presses the named keys and the shortcuts', () => {
    assert.deepEqual(namedEvents('Backspace'), [{ type: 'down', usage: 0x2a }, { type: 'up', usage: 0x2a }]);
    assert.deepEqual(shortcutEvents('v').map((event) => event.usage), [0xe3, 0x19, 0x19, 0xe3]);
  });
});
