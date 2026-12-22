import { useLayoutEffect, useRef, useState } from 'react';
import { roomTags } from '../../shared/tags.ts';
import { sessionTagHues } from '../design/tag-colors.ts';
import { Tooltip } from '../design/Tooltip.tsx';

/**
 * `short`: where room is tight, the first ones then "+N", as on the name tags of the room.
 */
export function TagChips({ tags, className, short = false }: { tags: readonly string[] | undefined; className?: string; short?: boolean }) {
  const classes = className ? `cp-tag ${className}` : 'cp-tag';
  const { shown, more } = short ? roomTags(tags ?? []) : { shown: tags ?? [], more: 0 };
  const hues = sessionTagHues(tags ?? []);
  return (
    <>
      {shown.map((tag, index) => <span key={tag} className={classes} data-hue={hues[index]}>{tag}</span>)}
      {more > 0 && <span className={classes} data-more="true" title={(tags ?? []).slice(shown.length).join(', ')}>+{more}</span>}
    </>
  );
}

/** A session's tags on one line: those that fit whole, then "+N" for the others (their names in its title). */
export function FitTags({ tags, className, chipClass }: { tags: readonly string[]; className: string; chipClass: string }) {
  const row = useRef<HTMLSpanElement>(null);
  const [hidden, setHidden] = useState(0);
  const [cutShort, setCutShort] = useState<readonly string[]>([]);
  const hues = sessionTagHues(tags);
  // The array is new at each update of the session: measure again when the text of the tags changes, or when a chip
  // gains or loses its tooltip (a new element, without its mark).
  const names = tags.join('\n');
  useLayoutEffect(() => {
    const element = row.current;
    if (!element) return;
    const measure = () => {
      const chips = ([...element.children] as HTMLElement[]).filter((child) => child.classList.contains('cp-tag'));
      const more = element.nextElementSibling as HTMLElement | null;
      const mark = () => {
        for (const chip of chips) delete chip.dataset.cut;
        const top = chips[0]?.offsetTop ?? 0;
        const wrapped = chips.filter((chip) => chip.offsetTop > top);
        for (const chip of wrapped) chip.dataset.cut = 'true';
        return wrapped;
      };
      if (more) more.style.display = 'none';
      let cut = mark();
      if (more) {
        more.style.display = '';
        if (cut.length) cut = mark();
      }
      setHidden(cut.length);
      const short = chips.filter((chip) => !chip.dataset.cut && chip.scrollWidth > chip.clientWidth).map((chip) => chip.dataset.tag ?? '');
      setCutShort((current) => (current.join('\n') === short.join('\n') ? current : short));
    };
    measure();
    document.fonts?.ready.then(measure);
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    const line = element.closest('.cp-status__title-line, .cp-list__line');
    if (line) observer.observe(line);
    return () => observer.disconnect();
  }, [names, cutShort]);
  return (
    <span className={className} data-hidden={hidden || undefined}>
      <span ref={row} className="cp-fit-tags">
        {tags.map((tag, index) => {
          const chip = <span key={tag} className={`cp-tag ${chipClass}`} data-hue={hues[index]} data-tag={tag}>{tag}</span>;
          return cutShort.includes(tag) ? <Tooltip key={tag} text={tag}>{chip}</Tooltip> : chip;
        })}
      </span>
      {hidden > 0 && (
        <Tooltip text={tags.slice(tags.length - hidden).join(', ')}>
          <span className={`cp-tag ${chipClass}`} data-more="true">+{hidden}</span>
        </Tooltip>
      )}
    </span>
  );
}
