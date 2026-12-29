import { useEffect, useRef, useState, type RefObject } from 'react';
import type { SearchAddon } from '@xterm/addon-search';
import type { Terminal } from '@xterm/xterm';
import { searchLook, terminalTheme } from '../design/terminal-palette.ts';
import { searchPattern, type TerminalFound } from '../state/terminal-search.ts';

export interface SearchedTerminal { term: Terminal; search: SearchAddon; element: HTMLElement }

const NOTHING: TerminalFound = { index: -1, count: 0 };

const options = (view: SearchedTerminal) => ({ regex: true, decorations: searchLook(view.element).decorations });

export function useTerminalSearch(views: RefObject<Map<string, SearchedTerminal>>, terminalId: string | undefined, open: boolean) {
  const [query, setQuery] = useState('');
  const [found, setFound] = useState(NOTHING);
  const field = useRef<HTMLInputElement>(null);
  const pattern = searchPattern(query);

  useEffect(() => { if (open) field.current?.select(); }, [open]);

  useEffect(() => {
    const view = open && terminalId ? views.current.get(terminalId) : undefined;
    setFound(NOTHING);
    if (!view || !pattern) return;
    const heard = view.search.onDidChangeResults(({ resultIndex, resultCount }) => setFound({ index: resultIndex, count: resultCount }));
    view.term.clearSelection();
    view.term.options.theme = searchLook(view.element).theme;
    view.search.findPrevious(pattern, options(view));
    return () => {
      heard.dispose();
      view.search.clearDecorations();
      view.term.clearSelection();
      view.term.options.theme = terminalTheme(view.element);
    };
  }, [views, terminalId, open, pattern]);

  const step = (forward: boolean) => {
    const view = terminalId ? views.current.get(terminalId) : undefined;
    if (!view || !pattern) return;
    if (forward) view.search.findNext(pattern, options(view));
    else view.search.findPrevious(pattern, options(view));
  };
  return { field, query, setQuery, found, next: () => step(true), previous: () => step(false) };
}
