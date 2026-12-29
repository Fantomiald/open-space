import { useEffect, useRef, useState, type RefObject } from 'react';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { SearchBar } from './SearchBar.tsx';
import { useFeedSearch } from './useFeedSearch.ts';

/**
 * The search bar over a thread: what is typed is highlighted in `thread` (capitals and accents ignored), the match in
 * view more strongly. Enter goes to the next one, Shift+Enter to the previous one, Escape closes the bar.
 */
export function FeedSearch({ thread, version }: { thread: RefObject<HTMLElement | null>; version: unknown }) {
  const openSearch = useSessions((s) => s.openSearch);
  // a match picked in the search palette opens the bar on its words
  const [query, setQuery] = useState(() => useSessions.getState().searchSeed);
  const field = useRef<HTMLInputElement>(null);
  const { count, index, next, previous } = useFeedSearch(thread, query, version);

  useEffect(() => { field.current?.focus(); }, []);

  const words = t.session.search;
  return (
    <SearchBar
      field={field} label={words.label} query={query} onQuery={setQuery} count={count} status={count ? words.position(index + 1, count) : words.none}
      onNext={next} onPrevious={previous} onClose={() => openSearch(false)}
    />
  );
}
