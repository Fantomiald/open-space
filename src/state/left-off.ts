// Where the user left off in what does not show, by session, or by pipeline under its draft's key: for as long as the
// page lives, and no longer than the session does.
import { create } from 'zustand';
import { runDraft } from './drafts.ts';
import { places } from './thread-place.ts';

/** What was picked so far in a session's questions: going to look at another one and back does not lose it. */
export interface Begun { requestId: string; chosen: Record<string, string[]>; other: Record<string, string>; step: number }
export const answersBegun = new Map<string, Begun>();

export const useOpenedTools = create<{ of: Record<string, string[]>; change: (sessionId: string, tools: string[]) => void }>((set, get) => ({
  of: {},
  change: (sessionId, tools) => set({ of: { ...get().of, [sessionId]: tools } }),
}));

const RUN = runDraft('');

function keepOnly(stays: (key: string) => boolean) {
  for (const kept of [places, answersBegun]) {
    for (const key of [...kept.keys()]) if (!stays(key)) kept.delete(key);
  }
  const { of } = useOpenedTools.getState();
  if (Object.keys(of).some((key) => !stays(key))) useOpenedTools.setState({ of: Object.fromEntries(Object.entries(of).filter(([key]) => stays(key))) });
}

/** Forgets the sessions that are gone. */
export const keepLeftOff = (keeps: (sessionId: string) => boolean) => keepOnly((key) => key.startsWith(RUN) || keeps(key));

export const keepRunsLeftOff = (runIds: readonly string[]) => keepOnly((key) => !key.startsWith(RUN) || runIds.includes(key.slice(RUN.length)));

/** The answers to a request were sent, or it was declined. */
export function forgetAnswers(sessionId: string, requestId: string) {
  if (answersBegun.get(sessionId)?.requestId === requestId) answersBegun.delete(sessionId);
}
