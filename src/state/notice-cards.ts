export type Notice = 'update' | 'phone' | 'star';

export interface NoticeFacts {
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
  if (facts.ready && facts.canRestart && facts.ready !== facts.updateDismissed) return 'update';
  if (!facts.looked) return null;
  if (!facts.phoneDone && facts.phonePossible && facts.devices === 0) return 'phone';
  return facts.starDue ? 'star' : null;
}
