// The files waiting to go with the next message, by field (a session's, a pipeline's draft, the launcher's): kept while
// their field is not on screen, with how many are still on their way, for as long as the page lives.
import type { ImageUpload } from '../../shared/protocol.ts';

/** A picture (sent to Claude as such), or any other file (uploaded at once, Claude gets its path: see server/uploads.ts). */
export type Attachment =
  | { id: number; kind: 'image'; name: string; preview: string; upload: ImageUpload }
  | { id: number; kind: 'file'; name: string; size: number; uploadId: string; /** a video, a PDF or a sound, to open before it goes */ preview?: string; /** the file itself and the machine that has it (none: this computer): sent again when the session is for another */ file: File; on?: string };

/** What a field on screen is told: a file that arrived, how many are on their way. */
export interface FilesField { place: (item: Attachment) => void; remove: (id: number) => void; underWay: (count: number) => void }

const kept = new Map<string, readonly Attachment[]>();
const onTheirWay = new Map<string, number>();
const fields = new Map<string, FilesField>();
const takenBack = new Set<number>();

export const filesOf = (key: string): readonly Attachment[] => kept.get(key) ?? [];
export const underWayFor = (key: string): number => onTheirWay.get(key) ?? 0;
/** The fields with a file waiting in them, or on its way. */
export const keysWithFiles = (): string[] => [...kept.keys(), ...onTheirWay.keys()];

export function keepFiles(key: string, items: readonly Attachment[]) {
  if (items.length) kept.set(key, items);
  else kept.delete(key);
}

/** A list with what arrived while it was not on screen, in the order the files were added; the same list without any. */
export function withLate<Item extends { id: number }>(list: Item[], late: readonly Item[]): Item[] {
  const missing = late.filter(({ id }) => !list.some((item) => item.id === id));
  return missing.length ? [...list, ...missing].sort((a, b) => a.id - b.id) : list;
}

/** A field comes on screen; what is returned takes it out. */
export function showField(key: string, field: FilesField) {
  fields.set(key, field);
  field.underWay(underWayFor(key));
  return () => { if (fields.get(key) === field) fields.delete(key); };
}

/** A file arrived: in its field, or kept until it shows again. */
export function fileArrived(key: string, item: Attachment) {
  if (takenBack.delete(item.id)) {
    if (item.preview) URL.revokeObjectURL(item.preview);
    return;
  }
  const field = fields.get(key);
  if (field) field.place(item);
  else keepFiles(key, withLate([...filesOf(key)], [item]));
}

/** A file leaves its field, whether it is there, kept, or still on its way. */
export function takeBackFile(key: string, id: number) {
  const field = fields.get(key);
  if (underWayFor(key)) takenBack.add(id);
  if (field) { field.remove(id); return; }
  for (const item of filesOf(key)) if (item.id === id && item.preview) URL.revokeObjectURL(item.preview);
  keepFiles(key, filesOf(key).filter((item) => item.id !== id));
}

/** One more file on its way to a field (`by` 1), or one less. */
export function countUnderWay(key: string, by: 1 | -1) {
  const count = Math.max(0, underWayFor(key) + by);
  if (count) onTheirWay.set(key, count);
  else onTheirWay.delete(key);
  fields.get(key)?.underWay(count);
}
