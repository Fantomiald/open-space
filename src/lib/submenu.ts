export interface Box { left: number; right: number; top: number }
export interface Size { width: number; height: number }
export type SubmenuSide = 'right' | 'left';

/**
 * Where a submenu opens beside its item: on the right when it fits, else on the left, else on the side with more room,
 * kept inside the window; its top at the item's, raised when it would pass the bottom.
 */
export function submenuPlace(item: Box, size: Size, view: Size, gap = 4): { left: number; top: number; side: SubmenuSide } {
  const fitsRight = item.right + gap + size.width <= view.width - gap;
  const fitsLeft = item.left - gap - size.width >= gap;
  const side: SubmenuSide = fitsRight ? 'right' : fitsLeft ? 'left' : view.width - item.right >= item.left ? 'right' : 'left';
  const wanted = side === 'right' ? item.right + gap : item.left - gap - size.width;
  const left = Math.max(gap, Math.min(wanted, view.width - gap - size.width));
  const top = Math.max(gap, Math.min(item.top - gap, view.height - gap - size.height));
  return { left, top, side };
}

export interface Point { x: number; y: number }

export function menuPlace(at: Point, size: Size, view: Size, edge = 8): { left: number; top: number } {
  const left = at.x + size.width <= view.width - edge ? at.x : at.x - size.width;
  const top = at.y + size.height <= view.height - edge ? at.y : view.height - edge - size.height;
  return { left: Math.max(edge, Math.min(left, view.width - edge - size.width)), top: Math.max(edge, top) };
}
