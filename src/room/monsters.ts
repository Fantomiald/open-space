import { MONSTER_INK as INK, PEOPLE_INK } from '../design/people-palette.ts';
import type { Species } from '../../shared/look.ts';
import { shadedBall, tones, type Tones } from './pixel-art.ts';

type Paint = (x: number, y: number, width: number, height: number, colour: string) => void;
type Dot = (x: number, y: number, colour: string) => void;

const OWN_EYES: ReadonlySet<Species> = new Set(['cyclops', 'alien', 'frog']);
const OWN_EARS: ReadonlySet<Species> = new Set(['goblin', 'bat', 'alien', 'slime', 'octopus', 'frog', 'dino', 'unicorn']);
export const speciesEyes = (species: Species | undefined) => !!species && OWN_EYES.has(species);
export const speciesEars = (species: Species | undefined) => !!species && OWN_EARS.has(species);

const mirror = (x: number) => 16 - x;

export function paintSpeciesBehind(R: Paint, P: Dot, species: Species, skin: Tones, up: number, back: boolean) {
  const horn = tones(INK.horn);
  switch (species) {
    case 'imp':
      for (const side of [1, -1]) {
        const x = (value: number, width: number) => (side === 1 ? value : mirror(value + width));
        R(x(4, 2), up, 2, 2, side === 1 ? horn.base : horn.shade); R(x(3, 2), -1 + up, 2, 1, horn.base); P(x(3, 1), -2 + up, horn.light);
      }
      break;
    case 'alien':
      for (const [from, tip] of [[5, 4], [11, 12]] as const) {
        P(from, up, skin.shade); P(from, -1 + up, skin.shade); P(tip, -2 + up, skin.shade);
        shadedBall((x, y, colour) => P(x, y, colour), tip, -3.6 + up, 1.3, 1.3, tones(INK.glow));
      }
      break;
    case 'bat':
      for (const side of [1, -1]) {
        const rows: readonly (readonly [number, number, number])[] = [[-4, 3, 1], [-3, 3, 2], [-2, 2, 4], [-1, 2, 4], [0, 2, 5], [1, 3, 4]];
        for (const [y, from, width] of rows) {
          const left = side === 1 ? from : mirror(from + width);
          R(left, y + up, width, 1, side === 1 ? skin.base : skin.shade);
        }
        if (!back) { R(side === 1 ? 3 : 11, -1 + up, 2, 2, INK.inner); P(side === 1 ? 3 : 12, -2 + up, INK.inner); }
      }
      break;
    case 'unicorn':
      for (const [y, x, width] of [[0, 8, 2], [-1, 8, 2], [-2, 9, 1], [-3, 9, 1], [-4, 9, 1]] as const) R(x, y + up, width, 1, y % 2 ? INK.gold : INK.goldShade);
      for (const [x, y, colour] of [[3, 1, INK.inner], [2, 3, INK.mane], [1, 5, INK.inner], [1, 7, INK.mane]] as const) shadedBall((px, py, c) => P(px, py, c), x, y + up, 1.8, 1.6, tones(colour));
      break;
    case 'dino':
      for (const [x, y] of [[4, 0], [7, -1], [10, 0]] as const) { R(x, y + up, 3, 1, skin.dark); R(x + 1, y - 1 + up, 1, 1, skin.dark); P(x + 1, y - 2 + up, skin.shade); }
      break;
    case 'goblin':
      for (const side of [1, -1]) {
        const x = (value: number, width: number) => (side === 1 ? value : mirror(value + width));
        R(x(-1, 3), 6 + up, 3, 2, skin.base); R(x(-2, 2), 5 + up, 2, 1, skin.base); P(x(-3, 1), 4 + up, skin.base);
        if (!back && side === 1) R(0, 6 + up, 2, 1, skin.shade);
      }
      break;
    case 'frog':
      for (const x of [5, 11]) shadedBall((px, py, colour) => P(px, py, colour), x, 1 + up, 2.4, 2.2, skin);
      break;
    default:
  }
}

export function paintSpeciesFace(R: Paint, P: Dot, species: Species, skin: Tones, up: number, blinking: boolean) {
  const marks: Partial<Record<Species, readonly (readonly [number, number, 'shade' | 'light' | 'dark'])[]>> = {
    imp: [[4, 3, 'shade'], [12, 3, 'shade'], [3, 9, 'light'], [13, 9, 'light']],
    cyclops: [[4, 3, 'shade'], [5, 2, 'shade'], [12, 10, 'shade'], [3, 9, 'shade'], [13, 4, 'light']],
    alien: [[8, 2, 'light'], [7, 3, 'light'], [4, 10, 'shade'], [12, 10, 'shade']],
    goblin: [[4, 3, 'shade'], [12, 4, 'dark'], [3, 10, 'shade'], [13, 9, 'shade']],
    threeEyes: [[4, 9, 'shade'], [13, 9, 'shade'], [5, 3, 'light']],
    slime: [[11, 2, 'light'], [12, 3, 'light'], [5, 9, 'shade'], [13, 7, 'shade']],
    bat: [[4, 9, 'shade'], [12, 9, 'shade'], [7, 3, 'dark'], [9, 3, 'dark']],
    yeti: [[4, 9, 'shade'], [12, 9, 'shade']],
    octopus: [[5, 2, 'shade'], [9, 1, 'shade'], [12, 3, 'shade'], [4, 4, 'light'], [10, 3, 'light']],
    unicorn: [[4, 9, 'shade'], [12, 9, 'shade']],
    frog: [[4, 5, 'shade'], [12, 5, 'shade'], [7, 4, 'dark'], [10, 4, 'dark'], [3, 10, 'shade'], [13, 11, 'shade']],
    dino: [[4, 3, 'shade'], [5, 4, 'shade'], [11, 3, 'shade'], [12, 4, 'shade'], [3, 10, 'shade'], [13, 10, 'shade'], [8, 2, 'shade']],
  };
  for (const [x, y, tone] of marks[species] ?? []) P(x, y + up, skin[tone]);
  if (species !== 'alien' && species !== 'frog') { P(4, 9 + up, INK.inner); P(13, 9 + up, INK.inner); }
  const fangs = () => { R(8, 10 + up, 4, 1, PEOPLE_INK.mouth); P(8, 11 + up, INK.fang); P(11, 11 + up, INK.fang); };
  switch (species) {
    case 'imp': fangs(); break;
    case 'bat': fangs(); break;
    case 'cyclops':
      if (blinking) { R(7, 7 + up, 4, 1, PEOPLE_INK.pupil); break; }
      R(7, 5 + up, 4, 3, PEOPLE_INK.eyeWhite); R(8, 4 + up, 2, 5, PEOPLE_INK.eyeWhite); R(9, 5 + up, 2, 3, PEOPLE_INK.pupil); P(9, 5 + up, INK.shine);
      break;
    case 'alien':
      if (blinking) { R(5, 7 + up, 3, 1, INK.eye); R(10, 7 + up, 3, 1, INK.eye); break; }
      for (const x of [5, 10]) { R(x, 5 + up, 3, 3, INK.eye); P(x + (x === 5 ? 0 : 1), 5 + up, INK.shine); }
      break;
    case 'goblin': P(10, 11 + up, INK.fang); break;
    case 'threeEyes':
      if (!blinking) { R(8, 1 + up, 3, 3, PEOPLE_INK.eyeWhite); R(9, 2 + up, 2, 2, PEOPLE_INK.pupil); }
      else R(8, 3 + up, 3, 1, PEOPLE_INK.pupil);
      break;
    case 'slime':
      R(7, -1 + up, 2, 1, skin.base); P(8, -2 + up, skin.light); R(4, 2 + up, 2, 1, skin.light);
      R(3, 11 + up, 1, 3, skin.base); P(3, 14 + up, skin.shade); R(12, 12 + up, 1, 2, skin.base); P(12, 14 + up, skin.shade);
      break;
    case 'yeti': {
      const fur = tones(INK.horn);
      for (const [x, y] of [[3, 1], [6, -0.3], [9.5, -0.6], [13, 0.8]] as const) shadedBall((px, py, colour) => P(px, py, colour), x, y + up, 1.8, 1.6, fur);
      R(1, 8 + up, 2, 3, fur.base); R(14, 8 + up, 2, 3, fur.shade);
      break;
    }
    case 'octopus':
      for (const [x, out] of [[1, -1], [14, 1]] as const) {
        R(x, 8 + up, 2, 4, skin.base); R(x + (out < 0 ? 0 : 1), 12 + up, 1, 2, skin.base); P(x + (out < 0 ? -1 : 2), 13 + up, skin.base); P(x + (out < 0 ? -1 : 2), 12 + up, skin.shade);
        P(x + (out < 0 ? 1 : 0), 9 + up, INK.inner); P(x + (out < 0 ? 1 : 0), 11 + up, INK.inner);
      }
      break;
    case 'frog':
      for (const x of [4, 10]) {
        if (blinking) R(x, 1 + up, 3, 1, PEOPLE_INK.pupil);
        else { R(x, 0 + up, 3, 2, PEOPLE_INK.eyeWhite); P(x + 2, 1 + up, PEOPLE_INK.pupil); P(x + 2, 0 + up, PEOPLE_INK.pupil); }
      }
      R(5, 9 + up, 7, 1, PEOPLE_INK.mouth); P(4, 8 + up, PEOPLE_INK.mouth); P(12, 8 + up, PEOPLE_INK.mouth);
      break;
    case 'dino': P(12, 8 + up, skin.dark); P(14, 8 + up, skin.dark); break;
    default:
  }
}

export function paintSpeciesBack(R: Paint, P: Dot, species: Species, skin: Tones, up: number) {
  switch (species) {
    case 'yeti': {
      const fur = tones(INK.horn);
      for (const [x, y] of [[3, 1], [6, -0.3], [9.5, -0.6], [13, 0.8]] as const) shadedBall((px, py, colour) => P(px, py, colour), x, y + up, 1.8, 1.6, fur);
      R(1, 8 + up, 2, 3, fur.shade); R(14, 8 + up, 2, 3, fur.base);
      break;
    }
    case 'slime': R(7, -1 + up, 2, 1, skin.base); P(8, -2 + up, skin.light); break;
    default:
  }
}
