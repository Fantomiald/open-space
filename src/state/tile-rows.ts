export const TILE_WIDTH = 200;
export const TILE_GAP = 12;

export type TileRows = { beside: true } | { beside: false; rows: readonly number[] };

export function tileRows(count: number, room: number): TileRows {
  const across = Math.max(1, Math.floor((room + TILE_GAP) / (TILE_WIDTH + TILE_GAP)));
  if (across === 1) return { beside: false, rows: Array.from({ length: count }, () => 1) };
  if (count === 1 || (across === 2 && count % 2 === 1)) return { beside: true };
  const lines = Math.ceil(count / across), least = Math.floor(count / lines), more = count % lines;
  return { beside: false, rows: Array.from({ length: lines }, (_, line) => least + (line < more ? 1 : 0)) };
}
