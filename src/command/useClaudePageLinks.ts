import type { MouseEvent } from 'react';
import { claudePageLinks, type PublishedPage } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';

export function useClaudePageLinks(sessionId: string, pages: readonly PublishedPage[]) {
  const showPage = useSessions((s) => s.showPage);
  return (event: MouseEvent) => {
    const link = (event.target as Element).closest('.cp-prose a[href], a.cp-artifact__title');
    const url = link && claudePageLinks(link.getAttribute('href') ?? '')[0];
    // only where it can show: live in the Mac app, or Open Space's copy; elsewhere the link opens claude.ai
    const shows = !!window.openSpaceDesktop || !!pages.find((page) => page.url === url)?.copy;
    if (url && shows && !event.metaKey && !event.ctrlKey) { event.preventDefault(); event.stopPropagation(); showPage(sessionId, url); }
  };
}
