/**
 * The fibre: a light that runs round the edge of its parent while something works.
 * A fixed ring mask holds a conic gradient that turns by transform, so the compositor
 * animates it without restyling or repainting the page on every frame.
 * Its parent's stylesheet shows it and sets its colours (`--fibre-stops`) and pace (`--fibre-pace`).
 */
export function Fibre() {
  return <span className="cp-fibre" aria-hidden="true"><span className="cp-fibre__beam" /></span>;
}

/** The fibre's straight form: a short line of light that runs along the bottom edge of its parent. */
export function FibreLine() {
  return <span className="cp-fibre-line" aria-hidden="true"><span className="cp-fibre-line__beam" /></span>;
}
