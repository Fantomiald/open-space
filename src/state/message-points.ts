import { providerCan, type SessionInfo } from '../../shared/protocol.ts';
import type { FeedItem } from './feed.ts';

export interface MessagePoint { fork: number | null; rewind: number | null }

export function pointOf(items: readonly FeedItem[], id: number): MessagePoint {
  const at = items.findIndex((item) => item.id === id);
  if (items[at]?.kind === 'user') return { fork: id, rewind: id };
  const next = items.slice(at + 1).find((item) => item.kind === 'user')?.id ?? null;
  return { fork: next, rewind: next };
}

export function answerOf(items: readonly FeedItem[], turnId: number): (FeedItem & { kind: 'assistant' }) | undefined {
  const end = items.findIndex((item) => item.id === turnId);
  const start = items.slice(0, end).findLastIndex((item) => item.kind === 'turn');
  return items.slice(start + 1, end).findLast((item): item is FeedItem & { kind: 'assistant' } => item.kind === 'assistant' && item.agent === null);
}

export function lastTurnOf(items: readonly FeedItem[]): number | null {
  const last = items.findLast((item) => item.kind === 'user' || item.kind === 'turn');
  return last?.kind === 'turn' ? last.id : null;
}

export const goesBack = (session: SessionInfo | undefined) => !!session && !session.team && providerCan(session.provider, 'duplicate') && (session.provider ? session.turns > 0 || !!session.pendingHandoff || !!session.providerFork : session.resumable || !!session.forkOf);
