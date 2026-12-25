import { useSessions } from '../state/sessions.ts';

/** Puts a saved prompt in the open session's field, else in a new session's: the user reads it again and sends it. */
export function writeSnippet(id: string) {
  const s = useSessions.getState();
  const text = s.preferences.snippets.find((snippet) => snippet.id === id)?.text;
  if (!text) return;
  if (s.selectedId && s.sessions[s.selectedId]) { s.show(s.selectedId); s.fillDraft(s.selectedId, text); }
  else s.openNewSession({ command: text });
}
