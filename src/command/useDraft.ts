import { useCallback, useEffect, useState } from 'react';
import { readDraft, writeDraft } from '../state/drafts.ts';
import { useSessions } from '../state/sessions.ts';

type Next = string | ((current: string) => string);

export function useDraft(key: string, fieldId?: string) {
  const [text, setTyped] = useState(() => readDraft(key));
  const setText = useCallback((next: Next) => setTyped((current) => {
    const value = typeof next === 'function' ? next(current) : next;
    writeDraft(key, value);
    if (value.trim()) queueMicrotask(() => useSessions.getState().keepTab(key));
    return value;
  }), [key]);
  const focus = useCallback(() => { if (fieldId) requestAnimationFrame(() => document.getElementById(fieldId)?.focus()); }, [fieldId]);
  const filled = useSessions((s) => s.filledDrafts[key] ?? 0);
  const [read, setRead] = useState(filled);
  useEffect(() => {
    if (filled === read) return;
    setRead(filled);
    setTyped(readDraft(key));
    focus();
  }, [filled, read, key, focus]);
  return { text, setText, focus };
}
