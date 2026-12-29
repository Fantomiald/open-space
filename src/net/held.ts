import type { ClientMessage } from '../../shared/protocol.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import type { Attachment } from '../state/waiting-files.ts';

export const SILENCE_MS = 10_000;
const SLOW_LINK_BYTES_A_MS = 25;
export const patienceFor = (bytes: number) => SILENCE_MS + bytes / SLOW_LINK_BYTES_A_MS;
export const RESEND_WITHIN_MS = 2 * 60_000;
const KEY = 'held-messages';
const HELD: ReadonlySet<ClientMessage['t']> = new Set<ClientMessage['t']>(['send', 'create', 'answer', 'reply', 'aside', 'shell']);

interface Sent { mid: string; boot: string; at: number; message: ClientMessage }
export interface Held extends Sent { attachments?: readonly Attachment[] }

const stored = () => readPreference<Sent[]>(KEY, []);
const store = (list: readonly Sent[]) => writePreference(KEY, list);
const survivesReload = ({ t, ...rest }: ClientMessage) => t === 'send' && !('images' in rest);

export function createHeld() {
  let held: Held[] = [];
  const awaited = new Map<string, number>();
  const ours = new Set<string>();
  return {
    track(message: ClientMessage, boot: string, now: number): string | null {
      if (!HELD.has(message.t) && message.t !== 'presence') return null;
      const mid = crypto.randomUUID();
      awaited.set(mid, now);
      if (!HELD.has(message.t)) return mid;
      const sent = { mid, boot, at: now, message };
      held.push(sent);
      ours.add(mid);
      if (survivesReload(message)) store([...stored(), sent]);
      return mid;
    },
    attach(sessionId: string, attachments: readonly Attachment[]) {
      const last = held.findLast(({ message }) => message.t === 'send' && message.sessionId === sessionId);
      if (last && attachments.length) last.attachments = attachments;
    },
    took(mid: string) {
      awaited.delete(mid);
      held = held.filter((each) => each.mid !== mid);
      const list = stored();
      if (list.some((each) => each.mid === mid)) store(list.filter((each) => each.mid !== mid));
    },
    waitingSince: (): number | null => (awaited.size ? Math.min(...awaited.values()) : null),
    reconnected(boot: string, now: number): { again: Held[]; lost: Held[] } {
      awaited.clear();
      const list = stored();
      const settledElsewhere = ({ mid, message }: Held) => survivesReload(message) && !list.some((each) => each.mid === mid);
      const pending = [...list.filter(({ mid }) => !ours.has(mid)), ...held.filter((each) => !settledElsewhere(each))].sort((a, b) => a.at - b.at);
      const fresh = (each: Held) => each.boot === boot && now - each.at <= RESEND_WITHIN_MS;
      const again = pending.filter(fresh);
      const lost = pending.filter((each) => !fresh(each));
      for (const { mid } of again) { awaited.set(mid, now); ours.add(mid); }
      held = again;
      if (list.length) store(list.filter(({ mid }) => again.some((each) => each.mid === mid)));
      return { again, lost };
    },
  };
}

export const heldMessages = createHeld();
