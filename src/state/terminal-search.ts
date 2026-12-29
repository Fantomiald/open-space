import { fold, foldQuery } from '../../shared/search.ts';

const ACCENTED = [[0xc0, 0x24f], [0x1e00, 0x1eff]] as const;
let accented: Map<string, string> | null = null;

function accentedLetters(): Map<string, string> {
  if (accented) return accented;
  accented = new Map();
  for (const [from, to] of ACCENTED) {
    for (let code = from; code <= to; code++) {
      const letter = String.fromCharCode(code);
      const { folded } = fold(letter);
      if (folded.length === 1 && folded !== letter) accented.set(folded, (accented.get(folded) ?? '') + letter);
    }
  }
  return accented;
}

export function searchPattern(query: string): string {
  const letters = accentedLetters();
  return [...foldQuery(query)].map((character) => {
    const own = character.replace(/[\\^$.*+?()[\]{}|/-]/, '\\$&');
    const others = letters.get(character);
    return others ? `[${own}${others}][\\u0300-\\u036f]*` : own;
  }).join('');
}

export interface TerminalFound { index: number; count: number }

export const FOUND_LIMIT = 1000;

export function foundStatus({ index, count }: TerminalFound, words: { none: string; position: (index: number, count: number) => string }): string {
  if (!count) return words.none;
  return index < 0 ? `${count}${count >= FOUND_LIMIT ? '+' : ''}` : words.position(index + 1, count);
}
