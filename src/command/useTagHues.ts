import { sessionTagHues } from '../design/tag-colors.ts';
import { useSessions } from '../state/sessions.ts';

export function useTagHues() {
  const saved = useSessions((s) => s.preferences.savedTags);
  const colored = useSessions((s) => s.preferences.tagColors ?? true);
  return (tags: readonly string[]): (number | 'none')[] => (colored ? sessionTagHues(tags, saved) : tags.map(() => 'none'));
}
