// The dashboards ready to make (src/command/DashboardsHome.tsx), of mods of the catalogue alone: what each holds and where.
// Their names are words of the page (`mods.dashboards.templates`). The app has the same ones
// (native/core/src/rules/dashboard_templates.rs).
import type { CatalogMod } from './mods.ts';
import type { DashboardTile } from './dashboards.ts';

/** `mod`: the id of an entry of the catalogue, whatever the one installed from it is called. */
export const DASHBOARD_TEMPLATES: Record<string, readonly DashboardTile[]> = {
  day: [
    { mod: 'github', x: 0, y: 0, w: 7, h: 11 }, { mod: 'sentry', x: 7, y: 0, w: 5, h: 11 },
    { mod: 'kanban', x: 0, y: 11, w: 7, h: 11 }, { mod: 'costs', x: 7, y: 11, w: 5, h: 11 },
  ],
  release: [{ mod: 'sentry', x: 0, y: 0, w: 6, h: 22 }, { mod: 'github', x: 6, y: 0, w: 6, h: 11 }, { mod: 'kanban', x: 6, y: 11, w: 6, h: 11 }],
  health: [{ mod: 'sentry', x: 0, y: 0, w: 6, h: 11 }, { mod: 'github', x: 6, y: 0, w: 6, h: 11 }, { mod: 'linear', x: 0, y: 11, w: 12, h: 11 }],
  agents: [{ mod: 'costs', x: 0, y: 0, w: 7, h: 22 }, { mod: 'github', x: 7, y: 0, w: 5, h: 22 }],
  sprint: [{ mod: 'jira', x: 0, y: 0, w: 12, h: 12 }, { mod: 'gitlab', x: 0, y: 12, w: 12, h: 10 }],
  watch: [{ mod: 'sentry', x: 0, y: 0, w: 8, h: 22 }, { mod: 'kanban', x: 8, y: 0, w: 4, h: 22 }],
};

export interface Installed { id: string; catalog: { id: string } | null }

/** Its tiles with the mods installed, and the entries still to install. An entry the catalogue no longer has is left out. */
export function fillTemplate(tiles: readonly DashboardTile[], mods: readonly Installed[], catalog: readonly Pick<CatalogMod, 'id'>[]) {
  const held = (entry: string) => mods.find((mod) => mod.catalog?.id === entry)?.id;
  return {
    tiles: tiles.flatMap((tile) => { const id = held(tile.mod); return id ? [{ ...tile, mod: id }] : []; }),
    missing: tiles.map((tile) => tile.mod).filter((entry) => !held(entry) && catalog.some((each) => each.id === entry)),
  };
}
