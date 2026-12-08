const GHOST_FILTER = 'grayscale(1) brightness(0.4)';

const sprites = new WeakMap<HTMLCanvasElement, HTMLCanvasElement>();
const colours = new Map<string, string>();
let sample: CanvasRenderingContext2D | null = null;

export function ghostOf(sprite: HTMLCanvasElement): HTMLCanvasElement {
  let ghost = sprites.get(sprite);
  if (!ghost) {
    ghost = document.createElement('canvas');
    ghost.width = sprite.width;
    ghost.height = sprite.height;
    const context = ghost.getContext('2d')!;
    context.filter = GHOST_FILTER;
    context.drawImage(sprite, 0, 0);
    sprites.set(sprite, ghost);
  }
  return ghost;
}

export function ghostColour(colour: string): string {
  let ghost = colours.get(colour);
  if (ghost !== undefined) return ghost;
  if (!sample) {
    const canvas = document.createElement('canvas');
    canvas.width = 1;
    canvas.height = 1;
    sample = canvas.getContext('2d', { willReadFrequently: true })!;
  }
  sample.filter = 'none';
  sample.fillStyle = colour;
  const normal = String(sample.fillStyle);
  const channels = normal.startsWith('#')
    ? [1, 3, 5].map((at) => Number.parseInt(normal.slice(at, at + 2), 16))
    : (normal.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number);
  const alpha = normal.startsWith('#') ? 1 : Number((normal.match(/[\d.]+/g) ?? [])[3] ?? 1);
  sample.clearRect(0, 0, 1, 1);
  sample.fillStyle = `rgb(${channels.join(' ')})`;
  sample.filter = GHOST_FILTER;
  sample.fillRect(0, 0, 1, 1);
  const [red, green, blue] = sample.getImageData(0, 0, 1, 1).data;
  ghost = alpha === 1 ? `rgb(${red} ${green} ${blue})` : `rgb(${red} ${green} ${blue} / ${alpha})`;
  colours.set(colour, ghost);
  return ghost;
}
