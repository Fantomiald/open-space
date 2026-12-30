import { create } from 'zustand';
import { heldMessages, type Unsent } from '../net/held.ts';
import { useSessions } from './sessions.ts';

export const useUnsent = create<{ messages: readonly Unsent[] }>(() => ({ messages: [] }));

export function showUnsent() {
  const messages = heldMessages.unsent(useSessions.getState().connection === 'live', Date.now());
  if (messages.length || useUnsent.getState().messages.length) useUnsent.setState({ messages });
}

export function withdrawUnsent(mid: string): boolean {
  const withdrawn = heldMessages.withdraw(mid);
  showUnsent();
  return withdrawn;
}
