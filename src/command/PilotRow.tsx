// A row of the pull request pilot in a session's thread (OfficeEvent 'pilot'): a dot at its tone, what it did, the
// detail (the checks, the reviewer, the reason) with the attempt it was, and its time.
import type { PilotNews } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatClock } from '../lib/format.ts';
import type { FeedItem } from '../state/feed.ts';

/** The tone of each row: what failed, what waits on a review or the user, what went through. */
const TONES: Record<PilotNews, 'error' | 'permission' | 'reply'> = {
  checks: 'error', conflict: 'error', failed: 'error', review: 'permission', stopped: 'permission', asking: 'permission', leftOut: 'permission', merging: 'reply', merged: 'reply',
};

export function PilotRow({ item }: { item: FeedItem & { kind: 'pilot' } }) {
  const words = t.session.feed.pilot;
  const detail = item.what === 'merging' ? words.mergingText : item.what === 'merged' ? item.detail || words.mergedText : item.detail;
  const attempt = item.attempt && item.of ? words.attempt(item.attempt, item.of) : '';
  return (
    <li className="cp-feed__item" data-kind="pilot">
      <section className="cp-pilot-row" data-tone={TONES[item.what]} aria-label={words.label(item.number)}>
        <span className="cp-pilot-row__dot" aria-hidden="true" />
        <div className="cp-pilot-row__text">
          <b>{words[item.what]}</b>
          <span>{[detail, attempt].filter(Boolean).join(' · ')}</span>
        </div>
        <time className="cp-pilot-row__time" dateTime={new Date(item.at).toISOString()}>{formatClock(item.at)}</time>
      </section>
    </li>
  );
}
