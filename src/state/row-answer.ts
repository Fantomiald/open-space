import type { PermissionPrompt, Question, SessionInfo } from '../../shared/protocol.ts';
import { requestTitle } from './labels.ts';
import type { SeenSequences } from './queue.ts';
import { allowedHere, answeredHere } from './recap.ts';
import { sessionLine, type SessionLine } from './session-line.ts';

const MAX_COMMAND = 60;
const MAX_CHOICES = 3;
const MAX_LABEL = 24;
const MAX_QUESTION = 120;
const RECOMMENDED = /\s*\((?:recommended|recommandé|conseillé)\)\s*$/i;

export type RowAnswer = { kind: 'choices'; question: Question } | { kind: 'permission'; command: string } | { kind: 'open'; reads: boolean };

export const choiceLabel = (label: string) => label.replace(RECOMMENDED, '');

export function rowAnswer(prompt: PermissionPrompt): RowAnswer | null {
  if (prompt.secrets || prompt.keys) return null;
  if (prompt.questions) {
    const only = prompt.declinable ? null : answeredHere(prompt);
    const short = only && !only.hint && only.question.length <= MAX_QUESTION && only.options.length <= MAX_CHOICES && only.options.every(({ label }) => choiceLabel(label).length <= MAX_LABEL);
    return short ? { kind: 'choices', question: only } : { kind: 'open', reads: false };
  }
  return allowedHere(prompt) && !prompt.cause && prompt.detail.length <= MAX_COMMAND ? { kind: 'permission', command: prompt.detail } : { kind: 'open', reads: true };
}

/** What the line shows is all there is to read before answering under it. */
export const answersWhole = (prompt: PermissionPrompt) => ['choices', 'permission'].includes(rowAnswer(prompt)?.kind ?? '');

export function lineAbove(session: SessionInfo, seen: SeenSequences): SessionLine {
  const prompt = session.permissions[0];
  if (prompt && rowAnswer(prompt)?.kind === 'permission') return { tone: 'asks', text: prompt.reason || requestTitle(prompt.tool) };
  return sessionLine(session, seen);
}
