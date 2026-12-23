// How long the launches of an app took on this computer, to tell how long the next one will. A build from nothing takes
// minutes and one after a change seconds: a launch is compared with those of its kind only.
import { readFileSync, writeFileSync } from 'node:fs';
import type { PastLaunch } from '../shared/simulator-app.ts';
import { asArray, asJson, asNumber } from './json.ts';

const KEPT_LAUNCHES = 6;
const MAX_APPS = 200;
/** from how many files on, a launch thought to be short is seen to build the whole app (its products were cleared) */
const MANY_FILES = 50;
/** up to how many files a launch never builds a whole app: one built before its times were kept */
const FEW_FILES = 2;

export class LaunchTimes {
  private readonly file: string | undefined;
  private readonly known: Map<string, PastLaunch[]>;

  constructor(file?: string) {
    this.file = file;
    this.known = read(file);
  }

  /** Whether an app was ever launched: the first time builds it whole. */
  knows(app: string): boolean { return this.known.has(app); }

  /** The last launch like the one under way, which compiled at least as many files as it has by now; null when there is none. */
  usual(app: string, whole: boolean, built: number): PastLaunch | null {
    const latest = (kind: boolean) => this.known.get(app)?.findLast((each) => each.whole === kind && each.built >= built) ?? null;
    if (whole) return latest(true) ?? this.longest(app, true);
    return latest(false) ?? (built > MANY_FILES ? latest(true) : null) ?? this.longest(app, false);
  }

  private longest(app: string, whole: boolean): PastLaunch | null {
    return this.known.get(app)?.filter((each) => each.whole === whole).reduce<PastLaunch | null>((most, each) => (!most || each.built > most.built ? each : most), null) ?? null;
  }

  /** Whether a launch built the whole app, from what it compiled next to the others: `thought` before it did. */
  private wasWhole(app: string, { built, whole: thought }: PastLaunch): boolean {
    if (built <= MANY_FILES) return thought && built > FEW_FILES;
    return built * 2 >= Math.max(...(this.known.get(app) ?? []).map((each) => each.built), 0);
  }

  /** Keeps a launch that went through, those thought whole until it compiled far more no longer being so; throws when the file cannot be written. */
  add(app: string, told: PastLaunch) {
    const launch = { ...told, whole: this.wasWhole(app, told) };
    const before = (this.known.get(app) ?? []).map((each) => (launch.whole && each.built * 2 < launch.built ? { ...each, whole: false } : each));
    const kept = [...before, launch];
    // the oldest of its kind goes: a day of small changes does not forget how long the whole app takes
    const extra = kept.filter((each) => each.whole === launch.whole).length > KEPT_LAUNCHES / 2 ? kept.findIndex((each) => each.whole === launch.whole) : -1;
    if (extra >= 0) kept.splice(extra, 1);
    this.known.delete(app);
    this.known.set(app, kept);
    for (const oldest of [...this.known.keys()].slice(0, Math.max(0, this.known.size - MAX_APPS))) this.known.delete(oldest);
    if (this.file) writeFileSync(this.file, JSON.stringify(Object.fromEntries(this.known)), { mode: 0o600 });
  }
}

function read(file: string | undefined): Map<string, PastLaunch[]> {
  if (!file) return new Map();
  try {
    return new Map(Object.entries(asJson(JSON.parse(readFileSync(file, 'utf8')))).map(([app, launches]) => [app, asArray(launches).map(asJson).map((each) => ({ ms: asNumber(each.ms), built: asNumber(each.built), whole: each.whole === true })).filter((each) => each.ms > 0)]));
  } catch { return new Map(); }
}
