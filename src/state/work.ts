import { create } from 'zustand';
import type { Forge, ServerMessage, SessionInfo } from '../../shared/protocol.ts';
import { matchesAll } from '../../shared/search.ts';
import type { WorkFailure, WorkItem, WorkList } from '../../shared/work.ts';
import { useSessions } from './sessions.ts';

interface WorkStore { items: readonly WorkItem[] | null; forges: readonly Forge[]; failed: readonly WorkFailure[]; reading: boolean }

export const useWork = create<WorkStore>(() => ({ items: null, forges: [], failed: [], reading: false }));

export function readWork(): void {
  if (useSessions.getState().send({ t: 'work' })) useWork.setState({ reading: true });
}

export function heardWork({ items, forges, failed }: Extract<ServerMessage, { t: 'workItems' }>): void {
  useWork.setState({ items, forges, failed, reading: false });
}

export const inList = (items: readonly WorkItem[], list: WorkList) => items.filter((item) => item.lists.includes(list));

export const reposOf = (items: readonly WorkItem[]) => [...new Set(items.map((item) => item.repo))].sort((a, b) => a.localeCompare(b));

export const matchingWork = (items: readonly WorkItem[], query: string, repo: string | null) =>
  items.filter((item) => (repo === null || item.repo === repo) && (!query.trim() || matchesAll(`${item.title} ${item.repo} ${item.author} #${item.number}`, query)));

export const sessionsOn = (sessions: readonly SessionInfo[], url: string) => sessions.filter((session) => session.ticket?.url === url || session.pullRequests?.some((link) => link.url === url));
