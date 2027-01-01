import { roomTags } from '../../shared/tags.ts';
import { tagHue } from '../design/tag-colors.ts';
import { useSessions } from '../state/sessions.ts';

/**
 * `short`: where room is tight, the first ones then "+N", as on the name tags of the room.
 */
export function TagChips({ tags, className, short = false }: { tags: readonly string[] | undefined; className?: string; short?: boolean }) {
  const classes = className ? `cp-tag ${className}` : 'cp-tag';
  const { shown, more } = short ? roomTags(tags ?? []) : { shown: tags ?? [], more: 0 };
  const saved = useSessions((s) => s.preferences.savedTags);
  return (
    <>
      {shown.map((tag) => <span key={tag} className={classes} data-hue={tagHue(tag, saved) ?? 'none'}>{tag}</span>)}
      {more > 0 && <span className={classes} data-more="true" title={(tags ?? []).slice(shown.length).join(', ')}>+{more}</span>}
    </>
  );
}
