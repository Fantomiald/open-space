import assert from 'node:assert/strict';
import test from 'node:test';
import { DAYLIGHT } from '../design/aquarium-palette.ts';
import { daylight, hourOf } from './daylight.ts';

test('each stage is reached exactly at its hour', () => {
  for (const stage of DAYLIGHT) {
    const light = daylight(stage.hour);
    assert.equal(light.stage, stage.name);
    assert.equal(light.rays, stage.rays);
    assert.equal(light.activity, stage.activity);
  }
});

test('the day has more than two stages, in order', () => {
  assert.ok(DAYLIGHT.length >= 6);
  for (let i = 1; i < DAYLIGHT.length; i++) assert.ok(DAYLIGHT[i].hour > DAYLIGHT[i - 1].hour);
});

test('noon is brighter and livelier than deep night', () => {
  const noon = daylight(13);
  const night = daylight(2);
  assert.ok(noon.tint.every((c, i) => c > night.tint[i]));
  assert.ok(noon.rays > night.rays);
  assert.ok(noon.activity > night.activity);
  assert.ok(night.plankton > noon.plankton);
});

test('transitions are gradual, never a jump', () => {
  let previous = daylight(0);
  for (let minute = 1; minute <= 24 * 60; minute++) {
    const next = daylight(minute / 60);
    assert.ok(Math.abs(next.rays - previous.rays) < 0.02, `rays jump at minute ${minute}`);
    assert.ok(Math.abs(next.depth - previous.depth) < 0.03, `depth jump at minute ${minute}`);
    for (let i = 0; i < 3; i++) assert.ok(Math.abs(next.tint[i] - previous.tint[i]) < 0.01, `tint jump at minute ${minute}`);
    previous = next;
  }
});

test('the cycle wraps around midnight', () => {
  assert.deepEqual(daylight(24), daylight(0));
  assert.deepEqual(daylight(-1), daylight(23));
  assert.equal(daylight(0).stage, 'evening');
});

test('between two stages the values sit between them', () => {
  const dawn = DAYLIGHT.find((s) => s.name === 'dawn')!;
  const morning = DAYLIGHT.find((s) => s.name === 'morning')!;
  const light = daylight((dawn.hour + morning.hour) / 2);
  assert.ok(light.rays > dawn.rays && light.rays < morning.rays);
});

test('a light theme keeps the night readable', () => {
  const dark = daylight(2);
  const light = daylight(2, true);
  assert.ok(light.tint.every((c, i) => c > dark.tint[i]));
  assert.ok(light.depth > dark.depth);
  assert.equal(daylight(13, true).tint[0], 1);
});

test('hourOf reads the local time', () => {
  assert.equal(hourOf(new Date(2026, 11, 20, 19, 30)), 19.5);
});
