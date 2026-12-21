/** The index a dragged row goes to when dropped before or after the row at `index`, once taken out of its place `from`. */
export function dropIndex(from: number, index: number, after: boolean): number {
  const target = after ? index + 1 : index;
  return from >= 0 && from < target ? target - 1 : target;
}
