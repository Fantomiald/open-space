import { sessionTagHues } from '../design/tag-colors.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import type { SessionLine as Line } from '../state/session-line.ts';
import { useSessions } from '../state/sessions.ts';
import { ScrollingName } from './ScrollingName.tsx';

const DOTS_SHOWN = 4;

export function SessionLine({ line, who }: { line: Line; who?: string }) {
  return (
    <span className="cp-list__line cp-list__says" data-tone={line.tone}>
      {(who || line.lead) && <span className="cp-list__lead">{who ? `${who}:` : line.lead}</span>}
      {who && line.lead && <span className="cp-list__lead">{line.lead.charAt(0).toLowerCase() + line.lead.slice(1)}</span>}
      {line.code ? <code>{line.text}</code> : <ScrollingName className="cp-list__said">{line.text}</ScrollingName>}
      {line.more ? <span className="cp-list__more">+{line.more}</span> : null}
    </span>
  );
}

export function TagDots({ tags, suggested }: { tags: readonly string[] | undefined; suggested?: string }) {
  const saved = useSessions((s) => s.preferences.savedTags);
  const names = tags?.length ? tags : suggested ? [suggested] : [];
  if (!names.length) return null;
  const text = tags?.length ? names.join(', ') : `${suggested} ?`;
  return (
    <Tooltip text={text}>
      <span className="cp-list__dots" role="img" aria-label={text} data-suggested={!tags?.length || undefined}>
        {sessionTagHues(names, saved).slice(0, DOTS_SHOWN).map((hue, index) => <i key={names[index]} className="cp-tag-dot" data-hue={hue} />)}
      </span>
    </Tooltip>
  );
}
