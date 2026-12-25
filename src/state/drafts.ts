// What is typed in a session's field and not sent yet, kept per session in this browser: going to another session and
// back finds it again. A session switched off takes its draft with it, so a new session for the same person starts empty.
// The new session field keeps its own under LAUNCHER_DRAFT: the launcher goes away while a session is open.
import { readPreference, writePreference } from '../lib/preferences.ts';
import { keysWithFiles } from './waiting-files.ts';

const KEY = 'drafts';
/** the new session field's draft, among the sessions' ones */
export const LAUNCHER_DRAFT = 'launcher';
const all = () => readPreference<Record<string, string>>(KEY, {});

/** The fields with something typed in them, or a file waiting, read once for many. */
export const draftedKeys = (): ReadonlySet<string> => new Set([...Object.keys(all()), ...keysWithFiles()]);

export const readDraft = (sessionId: string) => all()[sessionId] ?? '';

export function writeDraft(sessionId: string, text: string) {
  const { [sessionId]: _previous, ...others } = all();
  writePreference(KEY, text.trim() ? { ...others, [sessionId]: text } : others);
}

const RUN_DRAFT = 'run:';
export const runDraft = (runId: string) => `${RUN_DRAFT}${runId}`;

function keepOnly(stays: (key: string) => boolean) {
  const drafts = all();
  const kept = Object.fromEntries(Object.entries(drafts).filter(([key]) => stays(key)));
  if (Object.keys(kept).length !== Object.keys(drafts).length) writePreference(KEY, kept);
}

/** Forgets the drafts of the sessions that are gone. */
export const keepDrafts = (keeps: (sessionId: string) => boolean) => keepOnly((key) => key === LAUNCHER_DRAFT || key.startsWith(RUN_DRAFT) || keeps(key));

export const keepRunDrafts = (runIds: readonly string[]) => keepOnly((key) => !key.startsWith(RUN_DRAFT) || runIds.includes(key.slice(RUN_DRAFT.length)));
