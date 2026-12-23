import { useEffect } from 'react';
import { t } from '../i18n/index.ts';
import { type AttachedFile, useSessions } from '../state/sessions.ts';
import type { Attachments } from './useAttachments.ts';

async function fetched({ name, url }: AttachedFile): Promise<File> {
  const response = await fetch(url, { credentials: 'same-origin' });
  if (!response.ok) throw new Error(String(response.status));
  const content = await response.blob();
  return new File([content], name, { type: content.type });
}

export function useReturnedFiles(sessionId: string, { add }: Attachments) {
  const returned = useSessions((s) => s.returnedFiles[sessionId]);
  useEffect(() => {
    if (!returned) return;
    const { takeReturnedFiles, toast } = useSessions.getState();
    takeReturnedFiles(sessionId);
    void Promise.allSettled(returned.map(fetched)).then((results) => {
      add(results.flatMap((result) => (result.status === 'fulfilled' ? [result.value] : [])));
      results.forEach((result, at) => { if (result.status === 'rejected') toast('error', t.composer.attachments.unreadable(returned[at].name)); });
    });
  }, [returned, sessionId, add]);
}
