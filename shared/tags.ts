// The tags of a session (SessionInfo.tags): a few short labels the user puts on it to recognize it at a glance.

/** How long a tag may be, and how many a session may have. */
export const MAX_TAG = 24;
export const MAX_TAGS = 5;
/** The tags a name tag of the room shows before "+N". */
const ROOM_TAGS = 2;

const sameTag = (a: string, b: string) => a.toLocaleLowerCase() === b.toLocaleLowerCase();

/** A tag as compared with another one: trimmed, without case nor accents ("Pérso" and "perso" are one tag). */
export const foldTag = (tag: string) => tag.trim().normalize('NFD').replace(/\p{M}/gu, '').toLocaleLowerCase();

export const hasTag = (tags: readonly string[] | undefined, tag: string) => !!tags?.some((each) => foldTag(each) === foldTag(tag));

export interface TagsByHand { added?: string[]; removed?: string[] }

const MAX_TAGS_BY_HAND = 50;

export function tagsByHand(held: TagsByHand | undefined, before: readonly string[], after: readonly string[]): TagsByHand {
  const added = [...(held?.added ?? []).filter((tag) => hasTag(after, tag)), ...after.filter((tag) => !hasTag(before, tag) && !hasTag(held?.added, tag) && !hasTag(held?.removed, tag))];
  const removed = [...(held?.removed ?? []).filter((tag) => !hasTag(after, tag)), ...before.filter((tag) => !hasTag(after, tag) && !hasTag(held?.removed, tag))];
  return { ...(added.length ? { added: added.slice(-MAX_TAGS_BY_HAND) } : {}), ...(removed.length ? { removed: removed.slice(-MAX_TAGS_BY_HAND) } : {}) };
}

export function parseTagsByHand(raw: { added?: unknown; removed?: unknown }): TagsByHand {
  const list = (value: unknown) => (Array.isArray(value) ? value.filter((tag): tag is string => typeof tag === 'string' && !!tag.trim()).map((tag) => tag.trim().slice(0, MAX_TAG)).slice(-MAX_TAGS_BY_HAND) : []);
  const added = list(raw.added);
  const removed = list(raw.removed);
  return { ...(added.length ? { added } : {}), ...(removed.length ? { removed } : {}) };
}

/** `tags` tidied: trimmed, cut to MAX_TAG, the empty ones and the doubles (whatever their case) left out, MAX_TAGS at most. */
function tidy(tags: readonly string[]): string[] {
  const kept: string[] = [];
  for (const tag of tags.map((each) => each.trim().slice(0, MAX_TAG))) {
    if (tag && !kept.some((other) => sameTag(other, tag))) kept.push(tag);
  }
  return kept.slice(0, MAX_TAGS);
}

/** The tags written in a field or after /tag, separated by commas ("Pro, PDF"). */
export const parseTags = (text: string): string[] => tidy(text.split(','));

/** `current` with the tags written in `text` added after it. */
export const withTags = (current: readonly string[], text: string): string[] => tidy([...current, ...text.split(',')]);

/** `current` without `tag`, whatever its case. */
export const withoutTag = (current: readonly string[], tag: string): string[] => current.filter((each) => !sameTag(each, tag));

/** The tags of untrusted JSON (a stored session, a message of the page): its `tags`, or the single `tag` of older versions. */
export function storedTags(raw: { tags?: unknown; tag?: unknown }): string[] {
  if (Array.isArray(raw.tags)) return tidy(raw.tags.filter((tag): tag is string => typeof tag === 'string'));
  return typeof raw.tag === 'string' ? tidy([raw.tag]) : [];
}

/** What a name tag of the room shows of the tags: the first ones, and how many are left out. */
export function roomTags(tags: readonly string[]): { shown: string[]; more: number } {
  return { shown: tags.slice(0, ROOM_TAGS), more: Math.max(0, tags.length - ROOM_TAGS) };
}

export interface SavedTag { name: string; hint: string; hue?: number }

export const TAG_HUES = 12;
const isTagHue = (value: unknown): value is number => Number.isInteger(value) && (value as number) >= 0 && (value as number) < TAG_HUES;

export const MAX_SAVED_TAGS = 30;
export const MAX_TAG_HINT = 140;

export const TAG_FALLBACKS = ['suggest', 'none'] as const;
export type TagFallback = (typeof TAG_FALLBACKS)[number];

export function parseSavedTags(raw: unknown): SavedTag[] | undefined {
  if (!Array.isArray(raw)) return undefined;
  const kept: SavedTag[] = [];
  for (const entry of raw) {
    if (!entry || typeof entry !== 'object') continue;
    const { name, hint, hue } = entry as { name?: unknown; hint?: unknown; hue?: unknown };
    const tag = typeof name === 'string' ? name.trim().slice(0, MAX_TAG) : '';
    if (!tag || kept.some((other) => sameTag(other.name, tag))) continue;
    kept.push({ name: tag, hint: typeof hint === 'string' ? hint.trim().slice(0, MAX_TAG_HINT) : '', ...(isTagHue(hue) && { hue }) });
  }
  return kept.slice(0, MAX_SAVED_TAGS);
}

export function renamedTagsByHand(held: TagsByHand, from: string, to: string): TagsByHand | null {
  const added = renamedTags(held.added ?? [], from, to);
  const removed = renamedTags(held.removed ?? [], from, to);
  return added || removed ? { ...held, ...(added ? { added } : {}), ...(removed ? { removed } : {}) } : null;
}

export const isSavedTag = (saved: readonly SavedTag[], tag: string) => saved.some((each) => foldTag(each.name) === foldTag(tag));

export function usualTags(tagLists: readonly (readonly string[] | undefined)[], saved: readonly SavedTag[]): { name: string; count: number }[] {
  const counts = new Map<string, { name: string; count: number }>();
  for (const tag of tagLists.flatMap((tags) => tags ?? [])) {
    if (isSavedTag(saved, tag)) continue;
    const found = counts.get(foldTag(tag));
    if (found) found.count += 1;
    else counts.set(foldTag(tag), { name: tag, count: 1 });
  }
  return [...counts.values()].sort((a, b) => b.count - a.count);
}

export function renamedTags(tags: readonly string[], from: string, to: string): string[] | null {
  if (!tags.some((tag) => foldTag(tag) === foldTag(from))) return null;
  const seen = new Set<string>();
  return tidy(tags.map((tag) => (foldTag(tag) === foldTag(from) ? to : tag)).filter((tag) => !seen.has(foldTag(tag)) && seen.add(foldTag(tag))));
}

export const renamedSavedTags = (saved: readonly SavedTag[], from: string, to: string): SavedTag[] =>
  parseSavedTags(saved.map((tag) => (foldTag(tag.name) === foldTag(from) ? { ...tag, name: to } : tag))) ?? [];
