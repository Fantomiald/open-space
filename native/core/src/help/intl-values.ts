// Writes intl-values.json: what the page shows for made up times and numbers, in French and English, for the Rust
// formats to be held to. From the root of the repository:
//
//   TZ=Europe/Paris node native/core/src/help/intl-values.ts
import { writeFileSync } from 'node:fs';
import * as page from '../../../../src/lib/format.ts';
import { setLanguage } from '../../../../src/i18n/index.ts';

let seed = 7;
/** The same made up values each run. */
const random = () => {
  seed = (seed * 48_271) % 2_147_483_647;
  return seed / 2_147_483_647;
};
/** Any size from a thousandth to a thousand billions, with a few decimals. */
const amount = () => Number((random() * 10 ** Math.floor(random() * 15 - 2)).toFixed(Math.floor(random() * 5)));

const EDGES = [0, 0.0001, 0.001, 0.005, 0.009, 0.01005, 1.005, 1.25, 2.5, 9.995, 999, 999.6, 999.95, 1000, 1050, 9999, 10_000, 99_999, 999_949, 999_950, 1_000_000, 999_999_999, 1_000_000_000, 1e12, 1.5e15];
const numbers = [...EDGES, ...Array.from({ length: 200 - EDGES.length }, amount)];
const times = [new Date(2026, 0, 1, 0, 0).getTime(), new Date(2026, 2, 29, 3, 30).getTime(), ...Array.from({ length: 198 }, () => Math.floor(1_600_000_000_000 + random() * 300_000_000_000))];

const cases = (['fr', 'en'] as const).map((language) => {
  setLanguage(language);
  return {
    language,
    numbers: numbers.map((value) => [
      value, page.formatShortCount(Math.floor(value)), page.formatSize(Math.floor(value)), page.formatDollars(value), page.formatDollars(value, true),
      page.formatTokens(Math.floor(value)), page.formatPercent(value > 100 ? value % 1 : value),
    ]),
    times: (['auto', '12h', '24h'] as const).flatMap((format) => {
      page.setClockFormat(format);
      return times.map((at) => [at, format, page.formatClock(at), page.formatLogTime(at), page.formatHour(at), page.formatDay(at), new Date(at).toLocaleDateString(language === 'fr' ? 'fr-FR' : 'en-US', { weekday: 'long' })]);
    }),
  };
});
writeFileSync(new URL('intl-values.json', import.meta.url), `${JSON.stringify(cases)}\n`);
