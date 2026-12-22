// Another agent's reading of a session's changes (shared/pre-review.ts): its risk as a pill, in the thread and in the
// sessions list, its points with a link to their line in the diff, and the button that asks for one.
import { DEFAULT_PRE_REVIEW, type PreReview, type Risk } from '../../shared/pre-review.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDollars } from '../lib/format.ts';
import { agentName } from '../state/agent-name.ts';
import type { FeedItem } from '../state/feed.ts';
import { useSessions } from '../state/sessions.ts';
import { DiffIcon } from './Icons.tsx';
import { SystemLine } from './SystemLine.tsx';
import { useCan } from './useCan.ts';

export function RiskPill({ risk }: { risk: Risk }) {
  return <span className="cp-risk" data-risk={risk}>{t.session.preReview.risk[risk]}</span>;
}

/** The id of a pre-review's card in the thread. */
export const preReviewAnchor = (id: string) => `prereview-${id}`;

function facts(review: PreReview) {
  const words = t.session.preReview;
  const scope = review.pullRequest ? words.pullRequestScope(review.pullRequest.number, review.added, review.removed, review.files) : words.scope(review.added, review.removed, review.files);
  return [scope, review.costUsd !== undefined ? formatDollars(review.costUsd) : '', review.status === 'capped' ? words.capped : '', review.cut ? words.cut : ''].filter(Boolean).join(' · ');
}

/**
 * A pre-review in the thread: its risk and points, each leading to its line in the diff; a failure, a quiet line. A pull
 * request's leads to its files on the forge, unless the session has a branch of its own: its changes are committed, and
 * the diff panel only shows the commits of an isolated session.
 */
export function PreReviewItem({ item, sessionId }: { item: FeedItem & { kind: 'prereview' }; sessionId: string }) {
  const preferences = useSessions((s) => s.preferences);
  const focusDiff = useSessions((s) => s.focusDiff);
  const isolated = useSessions((s) => !!s.sessions[sessionId]?.worktree);
  const { review } = item;
  const onForge = review.pullRequest && !isolated ? `${review.pullRequest.url}/files` : null;
  const words = t.session.preReview;
  const agent = agentName(review.by, preferences);
  const anchor = preReviewAnchor(review.id);
  if (review.status === 'failed' || !review.risk) return <li id={anchor} className="cp-feed__item cp-prereview" data-kind="prereview"><SystemLine kind="prereview" icon={<DiffIcon />} at={item.at}>{words.failed(agent, review.note ?? '')}{' '}</SystemLine></li>;
  const partial = review.status === 'capped' || !!review.cut;
  return (
    <li id={anchor} className="cp-feed__item cp-prereview" data-kind="prereview">
      <SystemLine kind="prereview" icon={<DiffIcon />} at={item.at} title={facts(review)}>
        {words.by(agent)} <RiskPill risk={review.risk} /> {!review.points.length && words.points(0)}{' '}
      </SystemLine>
      {review.points.length > 0 && (
        <ul className="cp-prereview__points">
          {review.points.map((point) => ({ point, key: `${point.path ?? ''}:${point.line ?? ''}:${point.text}` })).map(({ point, key }) => {
            const where = point.path ? `${point.path.split('/').at(-1)}${point.line ? `:${point.line}` : ''}` : '';
            return (
              <li key={key} className="cp-prereview__point">
                <span className="cp-prereview__dot" aria-hidden="true" />
                <span>
                  {point.text}
                  {point.path && onForge && <> <a className="cp-prereview__where" href={onForge} target="_blank" rel="noreferrer" title={words.goToForge(point.path)}>{where}</a></>}
                  {point.path && !onForge && <> <button type="button" className="cp-prereview__where" title={words.goTo(point.path)} onClick={() => focusDiff(sessionId, point.path ?? '', point.line)}>{where}</button></>}
                </span>
              </li>
            );
          })}
        </ul>
      )}
      {(review.points.length > 0 || partial) && <p className="cp-prereview__facts">{facts(review)}</p>}
    </li>
  );
}

/** In the diff panel: asks for a pre-review now, or says who is reading. Hidden when the settings turn it off. */
export function PreReviewButton({ session }: { session: SessionInfo }) {
  const when = useSessions((s) => (s.preferences.preReview ?? DEFAULT_PRE_REVIEW).when);
  const preferences = useSessions((s) => s.preferences);
  const asks = useCan('preReview');
  const words = t.session.preReview;
  if (when === 'never' || !asks) return null;
  if (session.preReview?.status === 'running') return <span className="cp-prereview__running" role="status">{words.running(agentName(session.preReview.by, preferences))}</span>;
  return (
    <button type="button" className="cp-button" data-variant="quiet" title={words.askTitle} onClick={() => useSessions.getState().send({ t: 'preReview', sessionId: session.id })}>
      <DiffIcon />{words.ask}
    </button>
  );
}
