import { create } from 'zustand';
import type { TextPlace } from '../../shared/file-mentions.ts';
import type { ServerMessage } from '../../shared/protocol.ts';
import { useSessions } from './sessions.ts';

export interface TextResults { sessionId: string; query: string; matches: TextPlace[]; more: boolean }

let asked = 0;

export const useTextResults = create<{ latest: TextResults | null }>(() => ({ latest: null }));

export function askText(sessionId: string, query: string): void {
  useSessions.getState().send({ t: 'searchText', id: ++asked, query, sessionId });
}

export function heardText({ id, sessionId, query, matches, more }: Extract<ServerMessage, { t: 'textFound' }>): void {
  if (id === asked) useTextResults.setState({ latest: { sessionId, query, matches, more } });
}

export interface PlacesOfFile { path: string; places: TextPlace[] }

export function byFile(matches: readonly TextPlace[]): PlacesOfFile[] {
  const files: PlacesOfFile[] = [];
  for (const place of matches) {
    const last = files.at(-1);
    if (last?.path === place.path) last.places.push(place);
    else files.push({ path: place.path, places: [place] });
  }
  return files;
}
