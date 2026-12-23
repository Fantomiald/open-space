import { useEffect, useState } from 'react';

/** Wide enough for the two-column layout (design/components.css's breakpoint): under it, one column, the launcher under the list. */
export const WIDE_LAYOUT = '(min-width: 60.01rem)';

export const SPLIT_HOME = '(min-width: 44.01rem) and (pointer: fine)';

/** A finger, whatever the size of the screen. */
export const TOUCH = '(pointer: coarse)';

export const SMALL_SCREEN = '(max-width: 40rem)';

/** Whether this media query matches, followed as it changes. */
export function useMedia(query: string): boolean {
  const [matches, setMatches] = useState(() => window.matchMedia(query).matches);
  useEffect(() => {
    const media = window.matchMedia(query);
    const update = () => setMatches(media.matches);
    update();
    media.addEventListener('change', update);
    return () => media.removeEventListener('change', update);
  }, [query]);
  return matches;
}
