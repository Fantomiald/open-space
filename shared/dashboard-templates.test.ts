import assert from 'node:assert/strict';
import { readdirSync } from 'node:fs';
import test from 'node:test';
import { mods as words } from '../src/i18n/fr/mods.ts';
import { DASHBOARD_TEMPLATES, fillTemplate } from './dashboard-templates.ts';
import { compact } from './dashboard-grid.ts';
import { parseDashboards } from './dashboards.ts';

const SHIPPED = readdirSync(new URL('../public/mod-catalog/', import.meta.url));

test('each template is named, of mods of the catalogue, and laid out as the grid keeps it', () => {
  assert.deepEqual(words.dashboards.templates.map(({ id }) => id), Object.keys(DASHBOARD_TEMPLATES));
  for (const [id, tiles] of Object.entries(DASHBOARD_TEMPLATES)) {
    assert.ok(tiles.every(({ mod }) => SHIPPED.includes(mod)), id);
    assert.deepEqual(parseDashboards([{ id, name: id, tiles }]), [{ id, name: id, tiles }]);
    assert.deepEqual(compact([...tiles]), tiles, id);
  }
});

test('a template takes the mods installed and says which are missing', () => {
  const tile = (mod: string, x: number) => ({ mod, x, y: 0, w: 4, h: 4 });
  const mods = [{ id: 'sentry-2', catalog: { id: 'sentry' } }, { id: 'kanban', catalog: null }];
  const filled = fillTemplate([tile('sentry', 0), tile('kanban', 4), tile('gone', 8)], mods, [{ id: 'sentry' }, { id: 'kanban' }]);
  assert.deepEqual(filled, { tiles: [tile('sentry-2', 0)], missing: ['kanban'] });
});
