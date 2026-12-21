// A session's Pull request view, in its panel: the checks of the head commit and the review, the pilot of the pull
// request (master switch and one per action), its guards (attempts and spend), and the buttons to merge now and to
// open it on its forge. Several pull requests: the latest shown, the others picked in a list.
import { useState } from 'react';
import { PILOT_ACTIONS, type PilotAction } from '../../shared/pilot.ts';
import { DEFAULT_PRE_REVIEW } from '../../shared/pre-review.ts';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { formatDollars } from '../lib/format.ts';
import { pilotView, pullRequestStatus } from '../state/pilot.ts';
import { preReviewAnchor } from './PreReview.tsx';
import { useSessions } from '../state/sessions.ts';
import { ExternalLinkIcon, MergeIcon, PullRequestIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import { useCan } from './useCan.ts';

const STATUS_TONES = { merged: 'reply', ready: 'reply', closed: 'quiet', draft: 'quiet', review: 'quiet', running: 'permission', changes: 'permission', conflicts: 'error', failing: 'error' } as const;
const CHECK_TONES = { pending: 'permission', success: 'reply', failure: 'error' } as const;
const REVIEW_TONES = { approved: 'reply', changes_requested: 'permission', commented: 'quiet', none: 'quiet' } as const;
const RISK_TONES = { low: 'reply', medium: 'permission', high: 'error' } as const;

export function PullRequestPanel({ session }: { session: SessionInfo }) {
  const pullRequests = session.pullRequests ?? [];
  const [picked, setPicked] = useState<string | null>(null);
  const link = pullRequests.find((each) => each.url === picked) ?? pullRequests.at(-1);
  if (!link) return null;
  const words = t.session.pullRequests.panel;
  return (
    <section className="cp-panel-view cp-pr-panel" aria-label={words.label(link.number)}>
      <header className="cp-panel-view__head cp-pr-panel__head">
        <PullRequestIcon />
        {pullRequests.length > 1 ? (
          <select className="cp-pr-panel__pick" aria-label={words.pick} value={link.url} onChange={(e) => setPicked(e.target.value)}>
            {[...pullRequests].reverse().map((each) => <option key={each.url} value={each.url}>#{each.number} {each.title}</option>)}
          </select>
        ) : <b className="cp-pr-panel__title">#{link.number} {link.title}</b>}
        <span className="cp-pr-panel__status" data-tone={STATUS_TONES[pullRequestStatus(link)]}>{words.status[pullRequestStatus(link)]}</span>
      </header>
      <div className="cp-panel-view__body cp-pr-panel__body">
        <Checks session={session} link={link} />
        <Pilot session={session} link={link} />
        <Actions session={session} link={link} />
      </div>
    </section>
  );
}

function Checks({ session, link }: { session: SessionInfo; link: PullRequestLink }) {
  const words = t.session.pullRequests.panel;
  const runs = link.checkRuns ?? [];
  return (
    <div className="cp-pr-panel__group">
      <h4 className="cp-panel-view__heading">{words.checks((link.headSha ?? '').slice(0, 7))}</h4>
      {!runs.length && <p className="cp-panel-view__note">{words.noChecks}</p>}
      {runs.map((run) => (
        <div key={run.name} className="cp-pr-panel__row" data-tone={CHECK_TONES[run.state]}>
          <span className="cp-pr-panel__dot" aria-hidden="true" />
          {run.url ? <a className="cp-pr-panel__name" href={run.url} target="_blank" rel="noreferrer">{run.name}</a> : <span className="cp-pr-panel__name">{run.name}</span>}
          <span className="cp-pr-panel__value">{words.checkState[run.state]}</span>
        </div>
      ))}
      <div className="cp-pr-panel__row" data-tone={REVIEW_TONES[link.review]}>
        <span className="cp-pr-panel__dot" aria-hidden="true" />
        <span className="cp-pr-panel__label">{words.review}</span>
        <span className="cp-pr-panel__value">{words.reviewState[link.review]}</span>
      </div>
      {link.preReview && <PreReviewRow review={link.preReview} session={session} link={link} />}
    </div>
  );
}

/** « Pré-revue : risque élevé · 2 points », which leads to its card in the thread; one stopped at its cap or failed can be asked again. */
function PreReviewRow({ review, session, link }: { review: NonNullable<PullRequestLink['preReview']>; session: SessionInfo; link: PullRequestLink }) {
  const words = t.session.pullRequests.panel;
  const when = useSessions((s) => (s.preferences.preReview ?? DEFAULT_PRE_REVIEW).when);
  const asks = useCan('preReview');
  const again = asks && when !== 'never' && link.state !== 'merged' && link.state !== 'closed' && (review.status === 'capped' || review.status === 'failed');
  const value = review.status === 'running' ? words.preReviewState.running : review.risk ? `${t.session.preReview.risk[review.risk]} · ${t.session.preReview.points(review.points)}` : words.preReviewState.failed;
  const show = () => document.getElementById(preReviewAnchor(review.id))?.scrollIntoView({ block: 'center', behavior: 'smooth' });
  return (
    <div className="cp-pr-panel__row" data-tone={review.risk && review.status !== 'running' ? RISK_TONES[review.risk] : 'quiet'}>
      <span className="cp-pr-panel__dot" aria-hidden="true" />
      <span className="cp-pr-panel__label">{words.preReview}</span>
      <button type="button" className="cp-pr-panel__value cp-pr-panel__jump" title={words.preReviewTitle} onClick={show}>{value}</button>
      {again && <button type="button" className="cp-button" data-size="small" onClick={() => useSessions.getState().send({ t: 'preReview', sessionId: session.id, url: link.url })}>{words.preReviewAgain}</button>}
    </div>
  );
}

function Pilot({ session, link }: { session: SessionInfo; link: PullRequestLink }) {
  const preferences = useSessions((s) => s.preferences.pilot);
  const send = useSessions((s) => s.send);
  const drives = useCan('pilot');
  const words = t.session.pullRequests.panel;
  const view = pilotView(link, preferences);
  const locked = !drives || view.block !== null;
  const change = (on: boolean | undefined, action?: PilotAction) => send({
    t: 'pilot', sessionId: session.id, url: link.url, ...(on !== undefined && !action ? { on } : {}), ...(action ? { actions: { [action]: !view.state.actions[action] } } : {}),
  });
  return (
    <>
      <div className="cp-pr-panel__group">
        <h4 className="cp-panel-view__heading cp-pr-panel__switch-head">
          <span>{words.pilot}</span>
          {!locked && <Switch checked={view.state.on} onChange={(on) => change(on)} label={words.pilotSwitch} />}
        </h4>
        {view.block && <p className="cp-panel-view__note">{words.blocked[view.block]}</p>}
        {PILOT_ACTIONS.map((action) => (
          <div key={action} className="cp-pr-panel__row" data-off={!view.state.on || undefined}>
            <span className="cp-pr-panel__label">{words.actions[action].title}<small>{words.actions[action].hint}</small></span>
            {!locked && <Switch checked={view.state.actions[action]} onChange={() => change(undefined, action)} label={words.actions[action].title} />}
          </div>
        ))}
      </div>
      <div className="cp-pr-panel__group">
        <h4 className="cp-panel-view__heading">{words.guards}</h4>
        <div className="cp-pr-panel__row"><span className="cp-pr-panel__label">{words.attempts}</span><span className="cp-pr-panel__value" data-mono>{view.attempts.used} / {view.attempts.max}</span></div>
        <div className="cp-pr-panel__row"><span className="cp-pr-panel__label">{words.spend}</span><span className="cp-pr-panel__value" data-mono>{formatDollars(view.spend.used)} / {formatDollars(view.spend.max)}</span></div>
        <div className="cp-pr-panel__row"><span className="cp-pr-panel__label">{words.beyond}</span><span className="cp-pr-panel__value">{words.beyondText[view.beyond]}</span></div>
        {view.state.stopped && (
          <div className="cp-pr-panel__stopped" role="status">
            <span>{words.stopped[view.state.stopped]}</span>
            {!locked && <button type="button" className="cp-button" onClick={() => send({ t: 'pilot', sessionId: session.id, url: link.url, resume: true })}>{words.resume}</button>}
          </div>
        )}
      </div>
    </>
  );
}

function Actions({ session, link }: { session: SessionInfo; link: PullRequestLink }) {
  const send = useSessions((s) => s.send);
  const merges = useCan('mergePullRequest');
  const words = t.session.pullRequests.panel;
  const open = link.state === 'open';
  return (
    <div className="cp-pr-panel__actions">
      {merges && open && link.forge === 'github' && (
        <button type="button" className="cp-button" data-variant="primary" onClick={() => send({ t: 'mergePullRequest', sessionId: session.id, url: link.url })}><MergeIcon />{words.merge}</button>
      )}
      <a className="cp-button" href={link.url} target="_blank" rel="noreferrer"><ExternalLinkIcon />{link.forge === 'github' ? words.open : words.openForge}</a>
    </div>
  );
}
