import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { DeviceScope } from '../../shared/devices.ts';
import { dashboardsClosed, dashboardsShown } from './dashboards-shown.ts';

const mods = [{ id: 'weather' }];
const dashboards = [{ id: 'd1', name: 'Mine', tiles: [] }];
const phone = { full: false, messages: [], preferences: [] } as unknown as DeviceScope;

test('the dashboards are shown once there is a mod or a dashboard', () => {
  assert.equal(dashboardsShown({ scope: null, mods: [], preferences: {} }), false);
  assert.equal(dashboardsShown({ scope: null, mods: [], preferences: { dashboards: [] } }), false);
  assert.equal(dashboardsShown({ scope: null, mods, preferences: {} }), true);
  assert.equal(dashboardsShown({ scope: null, mods: [], preferences: { dashboards } }), true);
});

test('a limited phone needs a mod, a dashboard is not enough', () => {
  assert.equal(dashboardsShown({ scope: phone, mods: [], preferences: { dashboards } }), false);
  assert.equal(dashboardsShown({ scope: phone, mods, preferences: {} }), true);
});

test('the open page is left only once the mods are known', () => {
  assert.equal(dashboardsClosed({ scope: null, mods: null, preferences: {} }), false);
  assert.equal(dashboardsClosed({ scope: null, mods: [], preferences: {} }), true);
  assert.equal(dashboardsClosed({ scope: null, mods, preferences: {} }), false);
  assert.equal(dashboardsClosed({ scope: phone, mods: null, preferences: {} }), true);
});
