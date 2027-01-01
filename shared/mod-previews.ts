// The pictures of the catalogue's mods take the colours of the style in use. Each is drawn in three planes, one under the
// other: what a red, a green and a blue pixel of a plane weigh is how much of one of these colours is there, already times
// how opaque it is. `native/app/src/screens/mods/page/picture.rs` reads the same.

/** The colours the planes are made of, by the names the page gives them. */
export const PREVIEW_PLANES = [
  ['--color-text', '--color-text-muted', '--menu-solid'],
  ['--tone-reply', '--tone-permission', '--tone-error'],
  ['--tone-work', '--chart-8', '--chart-3'],
] as const;

/** Of one plane, in pixels. */
export const PREVIEW_SIZE = { width: 960, height: 600 };

/** The pixels to show: `planes` is the picture read as RGBA, `colors` the nine of `PREVIEW_PLANES` in their order. */
export function paintPreview(planes: Uint8ClampedArray, colors: readonly (readonly [number, number, number])[]): Uint8ClampedArray<ArrayBuffer> {
  const size = PREVIEW_SIZE.width * PREVIEW_SIZE.height;
  const painted = new Uint8ClampedArray(size * 4);
  for (let at = 0; at < size; at++) {
    let red = 0, green = 0, blue = 0, weight = 0;
    for (let index = 0; index < colors.length; index++) {
      const share = planes[(Math.floor(index / 3) * size + at) * 4 + (index % 3)]!;
      if (!share) continue;
      const color = colors[index]!;
      red += share * color[0]; green += share * color[1]; blue += share * color[2]; weight += share;
    }
    if (weight) painted.set([red / weight, green / weight, blue / weight, weight], at * 4);
  }
  return painted;
}
