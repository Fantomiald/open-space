// The pull requests a session linked (SessionInfo.pullRequests): in the lists a small mark, the latest one's number coloured
// by its state with its checks beside it and how many others; in the session's head the same as a pill, which opens
// the list of them, each line a link to the forge with its stop-watching and remove buttons.
import { useCallback, useRef, useState } from 'react';
import type { PullRequestLink, SessionInfo } from '../../shared/protocol.ts';
import { Tooltip } from '../design/Tooltip.tsx';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon, CloseIcon, PullRequestClosedIcon, PullRequestDraftIcon, PullRequestIcon, MergeIcon, UnwatchIcon, PendingIcon, TicketIcon } from './Icons.tsx';
import { ScrollingName } from './ScrollingName.tsx';
import { useDismiss } from './useDismiss.ts';
import { useMenuBelow } from './useMenuBelow.ts';

const STATE_ICONS = { open: PullRequestIcon, draft: PullRequestDraftIcon, merged: MergeIcon, closed: PullRequestClosedIcon } as const;
const CHECK_ICONS = { pending: PendingIcon, success: CheckIcon, failure: CloseIcon } as const;

/** The latest of a session's pull requests (they come oldest first). */
const latestPullRequest = (pullRequests: PullRequestLink[]) => pullRequests[pullRequests.length - 1]!;

/** The state's icon, coloured by it. */
function StateIcon({ pr }: { pr: PullRequestLink }) {
  const Icon = STATE_ICONS[pr.state];
  return <span className="cp-pr__state" data-state={pr.state}><Icon /></span>;
}

/** What a pull request's checks came to, as a small sign (nothing when none reported). */
function Checks({ checks }: { checks: PullRequestLink['checks'] }) {
  if (checks === 'none') return null;
  const Icon = CHECK_ICONS[checks];
  return <span className="cp-pr__checks" data-checks={checks}><Icon /></span>;
}

/** The pull request's number with its state and checks, and `+N` for the others: what the mark and the pill both show. */
function Face({ pullRequests }: { pullRequests: PullRequestLink[] }) {
  const latest = latestPullRequest(pullRequests);
  return (
    <>
      <StateIcon pr={latest} />
      <span className="cp-pr__number">#{latest.number}</span>
      <Checks checks={latest.checks} />
      {pullRequests.length > 1 && <span className="cp-pr__more">+{pullRequests.length - 1}</span>}
    </>
  );
}

/** The mark after a session's name in the lists: not a button (the row it sits in is one), its details on hover. */
export function PullRequestMark({ pullRequests }: { pullRequests?: PullRequestLink[] }) {
  if (!pullRequests?.length) return null;
  const words = t.session.pullRequests;
  const latest = latestPullRequest(pullRequests);
  const label = words.mark(latest.number, words.states[latest.state], words.checks[latest.checks], pullRequests.length - 1);
  return <span className="cp-pr" role="img" aria-label={label} title={label}><Face pullRequests={pullRequests} /></span>;
}

/** The same in a line of the list: one icon, in the colour of the checks while it is open, and its number. */
export function PullRequestBrief({ pullRequests }: { pullRequests: PullRequestLink[] }) {
  if (!pullRequests.length) return null;
  const words = t.session.pullRequests, latest = latestPullRequest(pullRequests), Icon = STATE_ICONS[latest.state];
  const label = words.mark(latest.number, words.states[latest.state], words.checks[latest.checks], pullRequests.length - 1);
  return (
    <span className="cp-listed__pull" role="img" aria-label={label} title={label} data-state={latest.state} data-checks={latest.checks}>
      <Icon />
    </span>
  );
}

export function TicketPill({ session }: { session: SessionInfo }) {
  const { ticket } = session;
  if (!ticket) return null;
  const words = t.session.pullRequests;
  return <a className="cp-pr cp-pr--pill" href={ticket.url} target="_blank" rel="noreferrer" title={words.ticket(ticket.key, ticket.title)}><TicketIcon /><span className="cp-pr__number">{ticket.key}</span></a>;
}

/** The pill in a session's head, and under it the menu of the session's pull requests. */
export function PullRequestPill({ session }: { session: SessionInfo }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const close = useCallback(() => setOpen(false), []);
  useDismiss(open, box, close);
  useMenuBelow(open, box, menu);
  const send = useSessions((s) => s.send);
  const pullRequests = session.pullRequests ?? [];
  if (!pullRequests.length) return null;
  const words = t.session.pullRequests;
  const stop = (pr: PullRequestLink, unlink: boolean) => send({ t: 'pullRequest', sessionId: session.id, url: pr.url, watched: false, ...(unlink && { unlink: true as const }) });
  return (
    <div className="cp-pr-pill" ref={box}>
      <button type="button" className="cp-pr cp-pr--pill" aria-expanded={open} aria-haspopup="dialog" title={words.pill(pullRequests.length)} onClick={() => setOpen(!open)}>
        <Face pullRequests={pullRequests} />
      </button>
      {open && (
        <div ref={menu} className="cp-detail__menu cp-pr-menu" popover="manual" role="dialog" aria-label={words.menu}>
          {[...pullRequests].reverse().map((pr) => (
            <div key={pr.url} className="cp-pr-menu__row">
              <a className="cp-pr-menu__link" href={pr.url} target="_blank" rel="noreferrer" title={words.open(pr.number, pr.repo)} onClick={close}>
                <StateIcon pr={pr} />
                <span className="cp-pr__number">#{pr.number}</span>
                <Checks checks={pr.checks} />
                <ScrollingName className="cp-pr-menu__title">{pr.title}</ScrollingName>
                <span className="cp-pr-menu__repo">{pr.repo}</span>
              </a>
              {pr.watched && (
                <Tooltip text={words.unwatch}>
                  <button type="button" className="cp-icon-button" aria-label={words.unwatchLabel(pr.number)} onClick={() => stop(pr, false)}><UnwatchIcon /></button>
                </Tooltip>
              )}
              <Tooltip text={words.unlink}>
                <button type="button" className="cp-icon-button" aria-label={words.unlinkLabel(pr.number)} onClick={() => stop(pr, true)}><CloseIcon /></button>
              </Tooltip>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
