// Where the user left off in what does not show, by session, or by pipeline under its draft's key: for as long as the
// page lives, and no longer than the session does.
import { runDraft } from './drafts.ts';
import { places } from './thread-place.ts';

/** What was picked so far in a session's questions: going to look at another one and back does not lose it. */
export interface Begun { requestId: string; chosen: Record<string, string[]>; other: Record<string, string>; step: number }
export const answersBegun = new Map<string, Begun>();

/** Whether each session's right panel was closed, for when its tab shows again. */
export const closedPanels = new Map<string, boolean>();

const RUN = runDraft('');

function keepOnly(stays: (key: string) => boolean) {
  for (const kept of [places, answersBegun, closedPanels]) {
    for (const key of [...kept.keys()]) if (!stays(key)) kept.delete(key);
  }
}

/** Forgets the sessions that are gone. */
export const keepLeftOff = (keeps: (sessionId: string) => boolean) => keepOnly((key) => key.startsWith(RUN) || keeps(key));

export const keepRunsLeftOff = (runIds: readonly string[]) => keepOnly((key) => !key.startsWith(RUN) || runIds.includes(key.slice(RUN.length)));

/** The answers to a request were sent, or it was declined. */
export function forgetAnswers(sessionId: string, requestId: string) {
  if (answersBegun.get(sessionId)?.requestId === requestId) answersBegun.delete(sessionId);
}
