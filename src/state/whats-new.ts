export const RELEASES = ['2.11'] as const;
export type Release = (typeof RELEASES)[number];

export const captureOf = (release: string) => `/whats-new/${release}.webp`;

/** "1.30.1" → [1, 30]; nothing for a version that is not one. */
function minorOf(version: string): readonly [number, number] | null {
  const match = /^(\d+)\.(\d+)/.exec(version);
  return match ? [Number(match[1]), Number(match[2])] : null;
}

const compare = (a: readonly [number, number], b: readonly [number, number]) => a[0] - b[0] || a[1] - b[1];

/**
 * The release to tell at this start: the latest one up to the version running, once, if the window was not closed on
 * it already (`seen`: the version it was last closed on, missing if never). Only that one, even after several updates:
 * the older ones are in the release notes.
 */
export function releaseToShow(current: string, seen: string | null, releases: readonly string[] = RELEASES): string | null {
  const now = minorOf(current);
  if (!now) return null;
  const latest = releases.find((release) => { const at = minorOf(release); return at !== null && compare(at, now) <= 0; });
  if (!latest) return null;
  const last = seen === null ? null : minorOf(seen);
  return last && compare(minorOf(latest)!, last) <= 0 ? null : latest;
}

export interface PatchNotes { version: string; items: string[] }
export interface MinorNotes { minor: string; patches: PatchNotes[] }

export function parseChangelog(text: string, upTo?: string): MinorNotes[] {
  const minors: MinorNotes[] = [];
  let patch: PatchNotes | null = null;
  for (const line of text.split('\n')) {
    const heading = /^##\s+(\d+\.\d+\.\d+)/.exec(line);
    if (heading) {
      const version = heading[1];
      const minor = version.split('.').slice(0, 2).join('.');
      patch = { version, items: [] };
      const last = minors.at(-1);
      if (last?.minor === minor) last.patches.push(patch);
      else minors.push({ minor, patches: [patch] });
      continue;
    }
    if (!patch || line.startsWith('#') || !line.trim()) continue;
    if (/^\s+\S/.test(line) && patch.items.length > 0) patch.items[patch.items.length - 1] += ` ${line.trim()}`;
    else patch.items.push(line.replace(/^-\s+/, '').trim());
  }
  const limit = upTo === undefined ? null : minorOf(upTo);
  return limit ? minors.filter(({ minor }) => compare(minorOf(minor)!, limit) <= 0) : minors;
}
