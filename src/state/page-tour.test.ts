import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { cameraAt, climbed, cueAt, FACTORY, factoryPlan, type Film, GO, NIGHT, NIGHT_FILM, nightPlan, readToursSeen, takeTour, type TourPage } from './page-tour.ts';

const words = (role: string, said: unknown) => ({ name: role, says: said === null ? '' : String(said) });
const states = (step: number, seconds: number) => Object.fromEntries(factoryPlan(step, seconds, words).steps.flat().map((agent) => [agent.id, agent.state]));
const films: readonly Film[] = [...FACTORY, NIGHT_FILM];

describe('the tours of the pages', () => {
  it('keeps the pages seen, without what it does not know', () => {
    assert.deepEqual(readToursSeen(['mods', 'moon']), ['mods']);
    assert.deepEqual(readToursSeen({}), []);
  });

  it('shows by itself once: skipped or closed, it never comes back, even after a reload', () => {
    let kept = '[]';
    const browser = () => ({ read: () => JSON.parse(kept) as unknown, write: (pages: TourPage[]) => { kept = JSON.stringify(pages); } });
    assert.equal(takeTour('mods', browser()), true);
    for (let visit = 0; visit < 3; visit++) assert.equal(takeTour('mods', browser()), false);
    assert.equal(takeTour('tools', browser()), true, 'another page has its own');
    assert.deepEqual(JSON.parse(kept), ['mods', 'tools']);
  });

  it('has an agent change, or the camera move, at once and all along', () => {
    for (const [at, film] of films.entries()) {
            const works = film === NIGHT_FILM ? [] : FACTORY[at].beats.filter((beat) => beat[2] === 'work').map(([from, role]) => [from, FACTORY[at].beats.find((beat) => beat[1] === role && beat[0] > from)?.[0] ?? film.lasts] as const);
      const moves = [...film.camera.slice(1).map(([from, over]) => [from, from + over * 0.6] as const), ...works, ...film.cues.map((cue) => [cue, cue + 0.3] as const), ...(film === FACTORY[3] ? [[GO.hand, GO.hand + GO.reaches] as const] : [])].sort((a, b) => a[0] - b[0]);
      assert.ok(moves[0][0] === 0, `${at}: its start`);
      let until = 0;
      for (const [from, to] of moves) { assert.ok(from - until <= 0.45, `${at}: still from ${until} to ${from}`); until = Math.max(until, to); }
    }
  });

  it('starts close, draws back, and ends where the last shot says', () => {
    for (const { camera, lasts } of films) {
      const film = { camera, lasts, cues: [] };
      const [, , x, y, zoom] = camera.at(-1)!;
      const end = cameraAt(film, lasts);
      assert.ok(Math.abs(end.x - x) < 1 && Math.abs(end.y - y) < 1 && Math.abs(end.zoom - zoom) < 0.01);
      assert.ok(cameraAt(film, 0).zoom > Math.min(...camera.map((shot) => shot[4])));
    }
  });

  it('has two agents at work at the same time within half a second', () => {
    assert.deepEqual(states(1, 0), { lead: 'ok' });
    assert.deepEqual(states(1, 0.7), { lead: 'ok', screen: 'work', server: 'work' });
    assert.deepEqual(states(1, 2.7), { lead: 'ok', screen: 'ok', server: 'ok', review: 'work' });
  });

  it('sends a refusal back, then lets the work through', () => {
    assert.equal(states(2, 0.8).review, 'ko');
    assert.equal(states(2, 1.4).server, 'work');
    assert.deepEqual(states(2, 3.5), { lead: 'ok', screen: 'ok', server: 'ok', review: 'ok' });
  });

  it('waits for the go before it ships', () => {
    assert.equal(states(3, 1.6).ship, 'go');
    assert.equal(states(3, 1.7).ship, 'ok');
  });

  it('runs six lines at night, each at its own pace, and counts what they ship', () => {
    assert.equal(NIGHT.length, 6);
    const state = (row: number, seconds: number) => nightPlan(row, seconds, (role) => role).steps.flat().map((agent) => agent.state).join();
    assert.equal(state(1, 0), 'work,wait,wait,wait');
    assert.equal(state(1, 1.6), 'ok,ok,ok,ok');
    assert.equal(climbed(23, 0.3, 2.6, 0), 0);
    assert.equal(climbed(23, 0.3, 2.6, 3), 23);
  });

  it('is drawn again only when something comes', () => {
    assert.equal(cueAt(FACTORY[3], 1.6), 1.5);
    assert.equal(cueAt(FACTORY[3], 0), 0);
  });
});
