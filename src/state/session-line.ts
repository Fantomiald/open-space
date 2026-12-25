import { fromSentence } from '../../shared/activity.ts';
import type { PermissionPrompt, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { plainText } from '../lib/format.ts';
import { permissionTitle, stateLabel } from './labels.ts';
import { attentionKind, type SeenSequences } from './queue.ts';

export type LineTone = 'asks' | 'error' | 'done' | 'quiet';
export interface SessionLine { tone: LineTone; lead?: string; text: string; code?: true; more?: number }

const EDITS = ['Edit', 'MultiEdit', 'Write', 'NotebookEdit'];

function askLine(prompt: PermissionPrompt): SessionLine {
  const words = t.session.list;
  if (prompt.secrets) return { tone: 'asks', text: words.wantsKeys(prompt.secrets) };
  if (prompt.questions?.length) return { tone: 'asks', text: plainText(prompt.questions[0].question), ...(prompt.questions.length > 1 && { more: prompt.questions.length - 1 }) };
  const lead = prompt.tool === 'Bash' ? words.wantsToRun : EDITS.includes(prompt.tool) ? words.wantsToEdit : permissionTitle(prompt.tool);
  return prompt.detail ? { tone: 'asks', lead, text: prompt.detail.replace(/\s+/g, ' '), code: true } : { tone: 'asks', text: lead };
}

export function sessionLine(session: SessionInfo, seen: SeenSequences): SessionLine {
  const kind = attentionKind(session, seen);
  const prompt = session.permissions[0];
  if (prompt) return askLine(prompt);
  const text = fromSentence(plainText(session.lastMessage)) || stateLabel(session, kind);
  return { tone: kind === 'error' ? 'error' : kind === 'finished' ? 'done' : 'quiet', text };
}

export const askerOf = (sessions: readonly SessionInfo[]): SessionInfo | undefined =>
  sessions.find((session) => session.permissions.length > 0 && !session.permissions[0].secrets);
