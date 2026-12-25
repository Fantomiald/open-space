import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { visibleEvents } from './cuts.ts';
import type { LoggedEvent, OfficeEvent } from './protocol.ts';

const log = (...events: OfficeEvent[]): LoggedEvent[] => events.map((ev, i) => ({ seq: i + 1, at: i, ev }));
const ask = (text: string): OfficeEvent => ({ k: 'start', text });
const shown = (events: LoggedEvent[]) => visibleEvents(events).map(({ ev }) => (ev.k === 'start' ? ev.text : ev.k));

describe('visibleEvents', () => {
  it('hands back the same list when nothing was cut', () => {
    const events = log(ask('a'), ask('b'));
    assert.equal(visibleEvents(events), events);
  });

  it('hides what a rewind took out, and shows it again once undone', () => {
    const events = log(ask('a'), ask('b'), ask('c'), { k: 'cut', why: 'rewind', from: 2, to: 3 });
    assert.deepEqual(shown(events), ['a', 'cut']);
    assert.deepEqual(shown([...events, { seq: 5, at: 5, ev: { k: 'uncut', of: 4 } }]), ['a', 'b', 'c']);
  });

  it('undoes a second rewind without bringing back what the first one hid', () => {
    const events = log(ask('a'), ask('b'), ask('c'), { k: 'cut', why: 'rewind', from: 3, to: 3 }, { k: 'cut', why: 'rewind', from: 2, to: 4 }, { k: 'uncut', of: 5 });
    assert.deepEqual(shown(events), ['a', 'b', 'cut']);
  });

  it('goes from one version of an answer to the other', () => {
    const events = log(ask('q'), { k: 'say', who: 'chef', text: 'one' }, { k: 'cut', why: 'retry', from: 1, to: 2 }, ask('q'), { k: 'say', who: 'chef', text: 'two' });
    const says = (list: LoggedEvent[]) => visibleEvents(list).flatMap(({ ev }) => (ev.k === 'say' ? [ev.text] : []));
    assert.deepEqual(says(events), ['two']);
    const first: LoggedEvent[] = [...events, { seq: 6, at: 6, ev: { k: 'cut', why: 'version', from: 4, to: 5 } }, { seq: 7, at: 7, ev: { k: 'uncut', of: 3 } }];
    assert.deepEqual(says(first), ['one']);
  });
});
