export type Notice = 'signedOut' | 'limit' | 'update' | 'phone' | 'star';

export interface NoticeFacts {
  /** Claude refused an account's sign-in: its sessions fail until the user signs in again, so it comes before all */
  signedOut: boolean;
  /** a usage limit stopped sessions and asks what they do: first, even over a waiting permission, and on a phone */
  limit: boolean;
  /** a session waits for a permission or the answer to a question: nothing else covers it */
  blocked: boolean;
  ready: string | null;
  updateDismissed: string;
  canRestart: boolean;
  phoneDone: boolean;
  phonePossible: boolean;
  devices: number;
  looked: boolean;
  starDue: boolean;
}

export function noticeShown(facts: NoticeFacts): Notice | null {
  if (facts.signedOut) return 'signedOut';
  if (facts.limit) return 'limit';
  if (facts.blocked) return null;
  if (facts.ready && facts.canRestart && facts.ready !== facts.updateDismissed) return 'update';
  if (!facts.looked) return null;
  if (!facts.phoneDone && facts.phonePossible && facts.devices === 0) return 'phone';
  return facts.starDue ? 'star' : null;
}
