import { matchesAll } from '../../shared/search.ts';
import type { MemoryNote } from '../../shared/protocol.ts';

/** The notes that hold every word of a search, in their title, their line or their file's name. */
export const matchingNotes = (notes: readonly MemoryNote[], query: string): readonly MemoryNote[] =>
  (query.trim() ? notes.filter((note) => matchesAll(`${note.title} ${note.description} ${note.name}`, query)) : notes);
