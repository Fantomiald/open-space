import type { Snippet } from '../../shared/app-preferences.ts';
import { matchesAll } from '../../shared/search.ts';

const MAX_SHOWN = 5;

export const usableSnippets = (snippets: readonly Snippet[]): Snippet[] => snippets.filter((snippet) => snippet.name.trim() && snippet.text.trim());

/** The prompts offered for what is typed after "/": by their name; a terminal command only at the very start, where it runs. */
export function snippetsFor(snippets: readonly Snippet[], typed: string, atStart: boolean, shell: boolean): Snippet[] {
  const word = typed.slice(1);
  return usableSnippets(snippets).filter((snippet) => (!snippet.text.startsWith('!') || (atStart && shell)) && (!word || matchesAll(snippet.name, word))).slice(0, MAX_SHOWN);
}
