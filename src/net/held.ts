import type { ClientMessage } from '../../shared/protocol.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import type { Attachment } from '../state/waiting-files.ts';

export const SILENCE_MS = 10_000;
const SLOW_LINK_BYTES_A_MS = 25;
export const patienceFor = (bytes: number) => SILENCE_MS + bytes / SLOW_LINK_BYTES_A_MS;
export const RESEND_WITHIN_MS = 2 * 60_000;
export const SLOW_TO_LEAVE_MS = 2000;
const KEY = 'held-messages';
export const HELD_STORAGE = `poste:${KEY}`;
const HELD: ReadonlySet<ClientMessage['t']> = new Set<ClientMessage['t']>(['send', 'create', 'answer', 'reply', 'aside', 'shell']);

export type Said = Extract<ClientMessage, { t: 'send' }>;
interface Kept<Message extends ClientMessage = ClientMessage> { mid: string; boot: string | null; at: number; message: Message }
export interface Held extends Kept { attachments?: readonly Attachment[] }
export interface Unsent { mid: string; sessionId: string; text: string; state: 'waiting' | 'unconfirmed' }

const stored = () => readPreference<Kept[]>(KEY, []);
const store = (list: readonly Kept[]) => writePreference(KEY, list);
const survivesReload = ({ t, ...rest }: ClientMessage) => t === 'send' && !('images' in rest);
const isSaid = (each: Held): each is Held & Kept<Said> => each.message.t === 'send';
export const isTextOnly = ({ images, files }: Said) => !images?.length && !files?.length;

export function createHeld() {
  let held: Held[] = [];
  const awaited = new Map<string, number>();
  const written = new Set<string>();

  const all = (): Held[] => {
    const list = stored();
    const attachmentsOf = (mid: string) => held.find((each) => each.mid === mid)?.attachments;
    return [
      ...list.map((each) => { const attachments = attachmentsOf(each.mid); return attachments ? { ...each, attachments } : each; }),
      ...held.filter(({ mid }) => !written.has(mid)),
    ].sort((a, b) => a.at - b.at);
  };
  const keep = (each: Held) => {
    held.push(each);
    if (!survivesReload(each.message)) return;
    store([...stored(), each]);
    if (stored().some(({ mid }) => mid === each.mid)) written.add(each.mid);
  };
  const forget = (mids: ReadonlySet<string>) => {
    held = held.filter(({ mid }) => !mids.has(mid));
    const list = stored();
    if (list.some(({ mid }) => mids.has(mid))) store(list.filter(({ mid }) => !mids.has(mid)));
  };

  return {
    track(message: ClientMessage, boot: string, now: number): string | null {
      if (!HELD.has(message.t) && message.t !== 'presence') return null;
      const mid = crypto.randomUUID();
      awaited.set(mid, now);
      if (HELD.has(message.t)) keep({ mid, boot, at: now, message });
      return mid;
    },
    keepForLater(message: Said, now: number) {
      keep({ mid: crypto.randomUUID(), boot: null, at: now, message });
    },
    waiting: () => all().filter(isSaid).filter(({ boot }) => boot === null),
    leaves(mid: string, boot: string, now: number) {
      const leaving = <Each extends Kept>(each: Each): Each => (each.mid === mid ? { ...each, boot } : each);
      held = held.map(leaving);
      store(stored().map(leaving));
      awaited.set(mid, now);
    },
    withdraw(mid: string): boolean {
      if (!all().some((each) => each.mid === mid && each.boot === null)) return false;
      forget(new Set([mid]));
      return true;
    },
    unsent(live: boolean, now: number): Unsent[] {
      const shown = ({ mid, boot }: Held) => boot === null || !live || now - (awaited.get(mid) ?? now) > SLOW_TO_LEAVE_MS;
      return all().filter(isSaid).filter(shown).map(({ mid, boot, message: { sessionId, text } }) => ({ mid, sessionId, text, state: boot === null ? 'waiting' : 'unconfirmed' }));
    },
    attach(sessionId: string, attachments: readonly Attachment[]) {
      const last = held.findLast(({ message }) => message.t === 'send' && message.sessionId === sessionId);
      if (last && attachments.length) last.attachments = attachments;
    },
    took(mid: string) {
      awaited.delete(mid);
      forget(new Set([mid]));
    },
    waitingSince: (): number | null => (awaited.size ? Math.min(...awaited.values()) : null),
    reconnected(boot: string, now: number): { again: Held[]; lost: Held[] } {
      awaited.clear();
      const left = all().filter((each) => each.boot !== null);
      const fresh = (each: Held) => each.boot === boot && (each.message.t === 'send' || now - each.at <= RESEND_WITHIN_MS);
      const again = left.filter(fresh);
      const lost = left.filter((each) => !fresh(each));
      for (const { mid } of again) awaited.set(mid, now);
      forget(new Set(lost.map(({ mid }) => mid)));
      return { again, lost };
    },
  };
}

export const heldMessages = createHeld();
