import { readPreference, writePreference } from '../lib/preferences.ts';
import { modPlacementKey, NOT_PLACED, type ModPlacement } from './mods.ts';
import { outKey } from './out.ts';
import { useSessions } from './sessions.ts';

export const MOD_OPENINGS = ['page', 'beside', 'floating'] as const;
export type ModOpening = (typeof MOD_OPENINGS)[number];

const FLOATING_LEFT = 72, FLOATING_RIGHT = 24, FLOATING_TOP = 72;

const key = (id: string) => `mod-opening:${id}`;

export function modOpening(id: string): ModOpening {
  const kept = readPreference<string>(key(id), 'page');
  return MOD_OPENINGS.find((each) => each === kept) ?? 'page';
}

export function openModAs(id: string, how: ModOpening) {
  writePreference(key(id), how);
  const { openModPage, closeMod, openMod, outKeys, mods } = useSessions.getState();
  if (how === 'page') { openModPage(id); return; }
  openModPage(null);
  const out = outKeys.includes(outKey({ kind: 'mod', modId: id }));
  if (!out) closeMod(id);
  openMod(id);
  if (out || how === 'beside') return;
  const kept = readPreference<ModPlacement>(modPlacementKey(id), NOT_PLACED);
  const width = mods?.find((mod) => mod.id === id)?.width ?? 0;
  writePreference(modPlacementKey(id), { ...kept, folded: false, ...(kept.left === null ? { left: Math.max(FLOATING_LEFT, window.innerWidth - width - FLOATING_RIGHT), top: FLOATING_TOP } : {}) });
  useSessions.getState().undockMod(id);
}

export const openModAsUsual = (id: string) => openModAs(id, modOpening(id));

export const isModShown = (state: { openMods: readonly string[]; modPage: string | null }, id: string) => (state.modPage ? state.modPage === id : state.openMods.includes(id));

export function toggleMod(id: string) {
  const state = useSessions.getState();
  if (!isModShown(state, id)) openModAsUsual(id);
  else if (state.modPage) state.openModPage(null);
  else state.closeMod(id);
}
