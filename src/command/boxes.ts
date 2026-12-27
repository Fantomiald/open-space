import type { CSSProperties } from 'react';
import { PIP_MARGIN, type Surface } from '../state/pip.ts';
import type { Box } from '../state/room-frame.ts';

/**
 * A box of the stack as the variables its CSS places it with (components.css, .cp-stack[data-placed]). Its edges are
 * rounded rather than its size, so boxes side by side on half pixels keep their gap and the last one ends on the edge.
 */
export const boxVariables = ({ left, top, width, height }: Box) => {
  const x = Math.round(left), y = Math.round(top);
  return { '--x': `${x}px`, '--y': `${y}px`, '--w': `${Math.round(left + width) - x}px`, '--h': `${Math.round(top + height) - y}px` } as CSSProperties;
};

/** The page for the floating windows (mods, the browser out of its window): they stay under the header, which may wrap. */
export function floatingSurface(): Surface {
  const head = document.querySelector('.cp-header');
  const header = head && !head.hasAttribute('data-rail') ? head.getBoundingClientRect().bottom : 0;
  const banner = document.querySelector('.cp-aquarium')?.getBoundingClientRect(), above = document.querySelector('.cp-app')?.getAttribute('data-aquarium') === 'top';
  const bottom = banner?.height && !above ? banner.top : window.innerHeight, top = banner?.height && above ? Math.max(header, banner.bottom) : header;
  return { width: window.innerWidth, height: Math.round(bottom), top: Math.round(top) + PIP_MARGIN };
}
