import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { describe, it } from 'node:test';
import { filmsData } from '../../native/tools/tour-films.ts';
import { tour as en } from '../i18n/en/tour.ts';
import { tour as fr } from '../i18n/fr/tour.ts';
import { cameraAt, FACTORY, factoryPlan, type Film, HOLD, NIGHT_FILM, SEEN, SEEN_MOVING, TEMPO } from './page-tour.ts';
import { drawLive } from './team-live.ts';
import { type Piece, PIECE_FILMS, poseAt, toldBy } from './tour-films.ts';

const films = Object.entries(PIECE_FILMS).flatMap(([page, all]) => all.map((film, step) => ({ name: `${page} ${step + 1}`, film })));
const everyFilm: { name: string; film: Film }[] = [...films, ...[...FACTORY, NIGHT_FILM].map((film, step) => ({ name: `pipelines ${step + 1}`, film }))];
/** The corner of the frame its cross takes, with some air around it. */
const CROSS = 44;
type Box = readonly [left: number, top: number, right: number, bottom: number];

/** The instants the camera stands still, each just before it leaves again or the film ends. */
function rests({ camera, lasts }: Film): number[] {
  return camera.flatMap(([at, over], shot) => {
    const leaves = camera[shot + 1]?.[0] ?? lasts;
    return leaves - (at + over) > 0.05 || shot === camera.length - 1 ? [leaves - 0.01] : [];
  });
}

function seenAt(film: Film, seconds: number): Box {
  const { x, y, zoom } = cameraAt(film, seconds);
  const [wide, tall] = [SEEN.width / 2 / zoom, SEEN.height / 2 / zoom];
  return [x - wide, y - tall, x + wide, y + tall];
}

/** How far a box is from the nearest edge it is within, or null when it is wholly out of it. */
function marginIn([left, top, right, bottom]: Box, [inLeft, inTop, inRight, inBottom]: Box): number | null {
  if (right <= inLeft || left >= inRight || bottom <= inTop || top >= inBottom) return null;
  return Math.min(left - inLeft, top - inTop, inRight - right, inBottom - bottom);
}

const placed = (piece: Piece, seconds: number): Box => {
  const { x, y, scale } = poseAt(piece, seconds), [middle, center] = [piece.x + piece.w / 2 + x, piece.y + piece.h / 2 + y];
  return [middle - (piece.w / 2) * scale, center - (piece.h / 2) * scale, middle + (piece.w / 2) * scale, center + (piece.h / 2) * scale];
};
/** Near enough for Geist: its widest letters are rare. */
const longOf = (words: string, size: number) => words.length * size * 0.53;

function checks() {
  const wrong: string[] = [];
  return { wrong, told: (right: boolean, what: string) => { if (!right) wrong.push(what); } };
}

describe('the films of the tours', () => {
  it('keeps one pace: 3.8 to 4.9 s each, and about a second on what it came to show', () => {
    const { told, wrong } = checks();
    for (const { name, film } of everyFilm) {
      const real = film.lasts * TEMPO;
      told(real >= 3.8 && real <= 4.9, `${name}: ${real.toFixed(2)} s`);
    }
    assert.ok(HOLD * TEMPO >= 1 && HOLD * TEMPO <= 1.2);
    assert.deepEqual(wrong, []);
  });

  it('has something move at once, and is never still for half a second before its end', () => {
    const { told, wrong } = checks();
    for (const { name, film } of films) {
      const spans = [...film.camera.slice(1).map(([at, over]) => [at, at + over * SEEN_MOVING] as const), ...film.pieces.flatMap(toldBy)].filter(([, to]) => to > 0).sort((a, b) => a[0] - b[0]);
      told(spans[0][0] * TEMPO <= 0.15, `${name}: it starts at ${spans[0][0]}`);
      let until = spans[0][1];
      for (const [from, to] of spans) {
        told((from - until) * TEMPO <= 0.5, `${name}: still from ${until} to ${from}`);
        until = Math.max(until, to);
      }
    }
    assert.deepEqual(wrong, []);
  });

  it('leaves the time to read what goes again', () => {
    const { told, wrong } = checks();
    const all = (pieces: readonly Piece[], at = 0): [string, number][] => pieces.flatMap((piece): [string, number][] => {
      const comes = Math.max(at, piece.at ?? 0), goes = piece.until;
      return [...(piece.text && goes !== undefined ? [[piece.text, goes - comes] as [string, number]] : []), ...all(piece.kids ?? [], comes)];
    });
    for (const { name, film } of films) for (const [words, seconds] of all(film.pieces)) told(seconds * TEMPO >= 0.7, `${name}: ${words} for ${(seconds * TEMPO).toFixed(2)} s`);
    for (const [step, { beats }] of FACTORY.entries()) {
      for (const [at, role] of beats) {
        const next = beats.find((beat) => beat[1] === role && beat[0] > at);
        if (next) told((next[0] - at) * TEMPO >= 0.53, `pipelines ${step + 1}: ${role} at ${at}`);
      }
    }
    assert.deepEqual(wrong, []);
  });

  it('shows nothing cut by its frame while the camera is still', () => {
    const { told, wrong } = checks();
    for (const { name, film } of films) {
      for (const at of rests(film)) {
        const frame = seenAt(film, at), zoom = cameraAt(film, at).zoom;
        for (const piece of film.pieces) {
          if (piece.wire || piece.hand || poseAt(piece, at).opacity < 0.05) continue;
          const margin = marginIn(placed(piece, at), frame);
          told(margin === null || margin * zoom >= 8, `${name} at ${at.toFixed(2)}: ${JSON.stringify(placed(piece, at).map(Math.round))} is ${((margin ?? 0) * zoom).toFixed(0)} px from the edge of ${JSON.stringify(frame.map(Math.round))}`);
        }
      }
    }
    for (const [step, film] of FACTORY.entries()) {
      for (const at of rests(film)) {
        const plan = factoryPlan(step, at, (role) => ({ name: role })), { spots } = drawLive(plan, 'tour');
        const most = Math.max(0, ...plan.steps.map((agents) => agents.length)), left = 260 - (most * 206 + (most - 1) * 22) / 2;
        for (const [id, [x, y]] of spots) {
          const margin = marginIn([left + x, 92 + y, left + x + 206, 168 + y], seenAt(film, at));
          told(margin === null || margin * cameraAt(film, at).zoom >= 8, `pipelines ${step + 1} at ${at.toFixed(2)}: ${id}, ${margin}`);
        }
      }
    }
    assert.deepEqual(wrong, []);
  });

  it('leaves the cross that closes the tour alone while the camera is still', () => {
    const { told, wrong } = checks();
    for (const { name, film } of films) {
      for (const at of rests(film)) {
        const [, top, right] = seenAt(film, at), corner = CROSS / cameraAt(film, at).zoom;
        for (const piece of film.pieces) {
          if (piece.wire || piece.hand || poseAt(piece, at).opacity < 0.05) continue;
          told(marginIn(placed(piece, at), [right - corner, top, right, top + corner]) === null, `${name} at ${at.toFixed(2)}: ${JSON.stringify(placed(piece, at).map(Math.round))} is under the cross`);
        }
      }
    }
    assert.deepEqual(wrong, []);
  });

  it('keeps what a card holds away from its edges, in both languages', () => {
    const { told, wrong } = checks();
    const look = (name: string, piece: Piece) => {
      const isCard = (piece.fill || piece.edge) && piece.kids;
      for (const kid of piece.kids ?? []) {
        const words = kid.text ? [fr.film[kid.text], en.film[kid.text]] : kid.say ? [kid.say] : null;
        const size = kid.size ?? 13;
        for (const said of words ?? []) {
          told(longOf(said, size) <= kid.w + 2, `${name}: "${said}" is cut, ${longOf(said, size).toFixed(0)} in ${kid.w}`);
          if (isCard && kid.align === 'middle') told(kid.w - longOf(said, size) >= 10, `${name}: "${said}" touches its sides`);
        }
        const whole = kid.w >= piece.w - 2 || kid.grows || kid.hand || piece.clip;
        if (isCard && !whole) {
          const margin = marginIn([kid.x, kid.y, kid.x + kid.w, kid.y + kid.h], [0, 0, piece.w, piece.h]);
          const least = kid.fill && !kid.kids ? 2 : 4;
          told(margin !== null && margin >= least, `${name}: ${kid.text ?? kid.icon ?? kid.fill} is ${margin} from the edge of its card`);
        }
        look(name, kid);
      }
    };
    for (const { name, film } of films) look(name, { x: 0, y: 0, w: 0, h: 0, kids: film.pieces });
    assert.deepEqual(wrong, []);
  });

  it('ends on what it came to show, with no hand left there', () => {
    for (const { name, film } of films) {
      assert.ok(film.pieces.some((piece) => poseAt(piece, film.lasts).opacity === 1), name);
      assert.ok(film.pieces.every((piece) => !piece.hand || poseAt(piece, film.lasts).opacity === 0), name);
    }
  });

  it('brings a piece in, moves it and lets it go', () => {
    const piece: Piece = { x: 0, y: 0, w: 10, h: 10, at: 1, moves: [[2, 1, 50, 0, 2]], until: 4 };
    assert.deepEqual(poseAt(piece, 0.9), { x: 0, y: 14, scale: 1, opacity: 0, grown: 1 });
    assert.deepEqual(poseAt(piece, 1.5), { x: 0, y: 0, scale: 1, opacity: 1, grown: 1 });
    assert.deepEqual(poseAt(piece, 3), { x: 50, y: 0, scale: 2, opacity: 1, grown: 1 });
    assert.equal(poseAt(piece, 4.2).opacity, 0);
  });

  it('is the same in the app', () => {
    assert.equal(readFileSync(new URL('../../shared/tour-films-data.json', import.meta.url), 'utf8'), filmsData(), 'run node native/tools/tour-films.ts');
  });
});
