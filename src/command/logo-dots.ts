export const SAILS = [
  'M11.626 12.982C11.231 13.01 11.071 13.317 11.103 13.678C11.956 23.352 12.946 33.015 13.579 42.707C13.79 45.944 13.963 49.184 14.084 52.426C14.125 53.519 14.159 54.613 14.187 55.707C14.203 56.3 14.198 56.899 14.228 57.492C14.291 58.028 14.945 58.18 15.251 57.742C18.34 53.304 21.29 48.773 24.067 44.133C25.415 41.881 26.712 39.593 27.937 37.271C29.479 34.347 30.932 31.385 32.283 28.368C33.752 25.087 35.033 21.724 36.185 18.319C36.981 15.966 37.684 13.57 38.274 11.157C38.526 10.128 38.765 9.096 38.993 8.061C39.075 7.687 39.214 7.069 39.286 6.626C39.329 6.174 38.865 5.861 38.462 6.072C34.075 8.551 29.401 10.474 24.508 11.679C21.997 12.298 19.432 12.669 16.856 12.872C15.633 12.969 14.406 13 13.18 13.005C12.662 13.008 12.144 12.979 11.626 12.982Z',
  'M18.822 55.091C18.503 55.617 19.103 56.188 19.613 55.844C26.68 50.719 33.961 45.903 41.295 41.171C43.826 39.539 46.363 37.914 48.895 36.284C49.717 35.755 50.539 35.226 51.359 34.695C51.8 34.41 52.254 34.135 52.684 33.835C52.935 33.635 52.976 33.29 52.781 33.037C49.151 28.634 46.233 23.658 44.343 18.264C43.995 17.271 43.668 16.271 43.376 15.26C43.201 14.657 43.057 14.045 42.883 13.443C42.7 12.935 42.014 12.933 41.828 13.44C40.686 16.907 39.386 20.313 37.909 23.652C35.029 30.157 31.55 36.383 27.71 42.367C25.843 45.277 23.889 48.132 21.872 50.94C21.19 51.889 20.501 52.832 19.806 53.771C19.512 54.167 19.124 54.66 18.822 55.091Z',
];
export const LIGHT_AT = 2.1;
export const LOGO_DONE = 2.6;

const GRID = 64;
const MARK_HEIGHT = 52;
const STEP = 1.573;
const SAMPLE = 0.37;
const TINTS = 14;
const FULL_TURN = Math.PI * 2;

export interface LogoDot { x: number; y: number; cover: number; late: number; far: number; turn: number }
export interface LogoPlace { x: number; y: number; height: number }

const clamp = (value: number) => Math.min(1, Math.max(0, value));
const smooth = (value: number) => { const at = clamp(value); return at * at * (3 - 2 * at); };
const between = (from: number, to: number, at: number) => from + (to - from) * at;
const noise = (seed: number) => { const mixed = Math.sin(seed * 127.1 + 11.7) * 43758.5453; return mixed - Math.floor(mixed); };

export function logoDots(covers: (x: number, y: number) => boolean): LogoDot[] {
  const dots: LogoDot[] = [];
  for (let y = STEP / 2; y < GRID; y += STEP) {
    for (let x = STEP / 2; x < GRID; x += STEP) {
      let inside = 0;
      for (let across = -2; across <= 2; across++) for (let down = -2; down <= 2; down++) if (covers(x + across * SAMPLE, y + down * SAMPLE)) inside++;
      const index = dots.length;
      if (inside) dots.push({ x, y, cover: inside / 25, late: noise(index), far: noise(index + 900), turn: noise(index + 1900) * FULL_TURN });
    }
  }
  return dots;
}

export function createLogoDots(canvas: HTMLCanvasElement) {
  const context = canvas.getContext('2d')!;
  const mark = new Path2D(SAILS.join(' '));
  const dots = logoDots((x, y) => context.isPointInPath(mark, x, y));
  const style = getComputedStyle(canvas);
  const [ink, far, solid] = ['--intro-dot', '--intro-dot-far', '--intro-solid'].map((name) => style.getPropertyValue(name).trim());
  const tints = Array.from({ length: TINTS }, (_, tint) => `color-mix(in srgb, ${far} ${Math.round(tint / (TINTS - 1) * 100)}%, ${ink})`);

  const dot = (x: number, y: number, radius: number, light: number, farness: number) => {
    if (light <= 0.01 || radius <= 0.05) return;
    context.globalAlpha = Math.min(1, light);
    context.fillStyle = tints[Math.round(farness * (TINTS - 1))];
    context.beginPath();
    context.arc(x, y, radius, 0, FULL_TURN);
    context.fill();
  };

  const fillMark = (edge: number, left: number, top: number, scale: number) => {
    const fill = context.createLinearGradient(0, edge, 0, edge + 21);
    fill.addColorStop(0, `color-mix(in srgb, ${solid} 0%, transparent)`);
    fill.addColorStop(0.5, `color-mix(in srgb, ${solid} 45%, transparent)`);
    fill.addColorStop(1, solid);
    context.save();
    context.globalAlpha = 1;
    context.translate(left, top);
    context.scale(scale, scale);
    context.fillStyle = fill;
    context.fill(mark);
    context.restore();
  };

  return (seconds: number, place: LogoPlace) => {
    const width = canvas.clientWidth, height = canvas.clientHeight, density = Math.min(2, devicePixelRatio);
    if (canvas.width !== Math.round(width * density) || canvas.height !== Math.round(height * density)) {
      canvas.width = Math.round(width * density);
      canvas.height = Math.round(height * density);
    }
    context.setTransform(density, 0, 0, density, 0, 0);
    context.clearRect(0, 0, width, height);
    const scale = place.height / MARK_HEIGHT, left = place.x - GRID / 2 * scale, top = place.y - GRID / 2 * scale;
    const rise = smooth((seconds - LIGHT_AT) / (LOGO_DONE - LIGHT_AT)), edge = between(65.4, -19.7, rise);
    for (const each of dots) {
      const kept = 1 - smooth((each.y - edge - 5) / 13.6);
      if (!kept) continue;
      const landed = smooth((seconds - 0.1 - each.late * 0.5) / 1.3);
      const away = (1 - landed) * (0.25 + 0.75 * each.far) * width * 0.55, angle = each.turn + (1 - landed) * 1.4;
      const wave = 0.5 + 0.5 * Math.sin(each.y * 0.178 + each.x * 0.113 - seconds * 2.6 + each.late * 1.6);
      const glow = each.cover ** 1.3 * (0.34 + 0.66 * wave * between(0.6, 1, each.far));
      const radius = between(0.8 + each.late * 0.8, (0.148 + 0.605 * glow) * scale, landed) * kept;
      const light = clamp((seconds - each.late * 0.3) * 2) * between(0.5, between(0.25, 1, glow), landed) * kept;
      dot(left + each.x * scale + Math.cos(angle) * away, top + each.y * scale + Math.sin(angle) * away * 0.6, radius, light, 1 - smooth((landed - 0.8) / 0.2));
    }
    if (rise) fillMark(edge, left, top, scale);
  };
}
