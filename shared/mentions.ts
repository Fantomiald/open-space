// "@Name" in a message: another session named, by its name or its tag, which the page shows as such and the server
// introduces to Claude.

import { fold } from './search.ts';

export interface Mention { start: number; end: number; name: string }

type Candidate = { name: string; lower: string };
const indexes = new WeakMap<readonly string[], ReadonlyMap<string, readonly Candidate[]>>();

/**
 * The names by their first letter, longest first: made once for a names array, which must not change afterwards.
 * Every piece of every message is searched, and sorting thousands of names each time took most of the screen's time.
 */
function byFirstLetter(names: readonly string[]): ReadonlyMap<string, readonly Candidate[]> {
  let index = indexes.get(names);
  if (!index) {
    const made = new Map<string, Candidate[]>();
    for (const name of [...new Set(names.filter(Boolean))].sort((a, b) => b.length - a.length)) {
      const lower = name.toLowerCase();
      const same = made.get(lower[0]);
      if (same) same.push({ name, lower });
      else made.set(lower[0], [{ name, lower }]);
    }
    indexes.set(names, made);
    index = made;
  }
  return index;
}

/** The names that may be written after the "@" at `at`, longest first. */
const after = (text: string, at: number, names: readonly string[]) => byFirstLetter(names).get((text[at + 1] ?? '').toLowerCase()[0]) ?? [];

/** Whether the "@" at `at` is followed by this name, in any case. */
const isWritten = (text: string, at: number, { name, lower }: Candidate) => text.slice(at + 1, at + 1 + name.length).toLowerCase() === lower;

/** Every name written after an "@" of `text`, whatever stands around it: what findMentions can find in any part of it. */
export function writtenNames(text: string, names: readonly string[]): string[] {
  const written = new Set<string>();
  for (let at = text.indexOf('@'); at !== -1; at = text.indexOf('@', at + 1)) {
    for (const candidate of after(text, at, names)) {
      if (isWritten(text, at, candidate)) written.add(candidate.name);
    }
  }
  return [...written];
}

const NAME_CHAR = /[\p{L}\p{N}_-]/u;
const BEFORE_AT = /[\p{L}\p{N}._-]/u;
/** After a name, what makes it a path instead ("@src/app.ts", "@README.md"): a separator, or a dot then a name. */
const PATH_GOES_ON = /^(?:[/\\]|\.[\p{L}\p{N}_-])/u;

/**
 * The sessions named in `text` by "@" and their name, in any case: the longest name that fits wins ("@Ana Lou" over
 * "@Ana"), and an "@" inside a word (an email), a name going on ("@Anabelle" for Ana) or a path that starts like a
 * name ("@src/app.ts" for a session named src, see shared/file-mentions.ts) is none.
 */
export function findMentions(text: string, names: readonly string[]): Mention[] {
  const found: Mention[] = [];
  for (let at = text.indexOf('@'); at !== -1; at = text.indexOf('@', at + 1)) {
    if (at > 0 && BEFORE_AT.test(text[at - 1])) continue;
    const name = after(text, at, names).find((candidate) => {
      const end = at + 1 + candidate.name.length;
      return isWritten(text, at, candidate) && !(end < text.length && NAME_CHAR.test(text[end])) && !PATH_GOES_ON.test(text.slice(end, end + 2));
    })?.name;
    if (name) { found.push({ start: at, end: at + 1 + name.length, name }); at += name.length; }
  }
  return found;
}

/** What "@" can name a session by: its name, and each of its tags. */
export function mentionNames(sessions: Iterable<{ name: string; title?: string; tags?: readonly string[] }>): string[] {
  return [...sessions].flatMap((session) => [session.name, session.title ?? '', ...(session.tags ?? [])]).filter(Boolean);
}

/** Whether a mention found by findMentions names this session, by its name or one of its tags. */
export function isNamedBy(mention: string, session: { name: string; title?: string; tags?: readonly string[] }): boolean {
  const wanted = mention.toLowerCase();
  return session.name.toLowerCase() === wanted || session.title?.toLowerCase() === wanted || !!session.tags?.some((tag) => tag.toLowerCase() === wanted);
}

/**
 * The "@" being typed where the caret is ("va voir @Li"): where it starts, what follows it up to the caret, and where it
 * ends, else null. A quoted path (`@"my no`) takes its spaces, and ends after its closing quote when one follows the
 * caret in the same word (`@"my docs/|"`). A session's name takes its spaces too, as long as one of `names` goes on that way.
 */
export function mentionAt(text: string, caret: number, names: readonly string[] = []): { start: number; end: number; typed: string } | null {
  const before = text.slice(0, caret);
  const quoted = /(?:^|[\s(])@("[^"\n]*)$/.exec(before);
  if (quoted) {
    const closing = /^[^"\s]*"/.exec(text.slice(caret));
    return { start: caret - quoted[1].length - 1, end: caret + (closing?.[0].length ?? 0), typed: quoted[1] };
  }
  const match = /(?:^|[\s(])@([^\s@]*)$/.exec(before) ?? /(?:^|[\s(])@([^\s@"][^\n@]*)$/.exec(before);
  if (!match || (/\s/.test(match[1]) && !namesGoOn(names, match[1]))) return null;
  return { start: caret - match[1].length - 1, end: caret, typed: match[1] };
}

/** Whether what is typed after an "@", spaces included ("Pull req"), is still part of a session's name, and not a whole one followed by a space. */
function namesGoOn(names: readonly string[], typed: string): boolean {
  const wanted = fold(typed).folded;
  const folded = names.map((name) => fold(name).folded);
  return folded.some((name) => name.includes(wanted)) && !folded.includes(wanted.trimEnd());
}
