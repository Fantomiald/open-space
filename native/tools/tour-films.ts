// Writes shared/tour-films-data.json, the films of the tours as the native window reads them, from
// src/state/tour-films.ts and page-tour.ts, which stay their only source.
//
//   node native/tools/tour-films.ts
import { writeFileSync } from 'node:fs';
import { DELIVERED, FACTORY, GO, NIGHT, NIGHT_FILM, nightComes, PARTS, TEMPO, turnOf, WRITTEN } from '../../src/state/page-tour.ts';
import { PIECE_FILMS } from '../../src/state/tour-films.ts';

const bare = <T extends { cues: readonly number[] }>({ cues: _cues, ...film }: T) => film;
export const filmsData = () => `${JSON.stringify({
  tempo: TEMPO,
  pieces: Object.fromEntries(Object.entries(PIECE_FILMS).map(([page, films]) => [page, films.map(bare)])),
  lines: FACTORY.map(bare), night: bare(NIGHT_FILM), rows: NIGHT, nightComes: NIGHT.map((_, row) => nightComes(row)), nightTurns: NIGHT.map((_, row) => turnOf(row)),
  parts: PARTS, written: WRITTEN, go: GO, delivered: DELIVERED,
})}\n`;

if (import.meta.main) writeFileSync(new URL('../../shared/tour-films-data.json', import.meta.url), filmsData());
