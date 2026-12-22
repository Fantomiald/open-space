import { type CSSProperties, type ReactNode, useEffect, useState } from 'react';
import type { SessionInfo } from '../../shared/protocol.ts';
import { darkEnoughForWhite, tagColor } from '../design/tag-colors.ts';
import { t } from '../i18n/index.ts';
import { computerView, type ComputerViewKind, phaseWord, showsPicture } from '../state/computer.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { ComputerCard } from './ComputerCard.tsx';
import { ComputerGuide } from './ComputerGuide.tsx';
import { MacAppsIcon, SquareStopIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';

/**
 * The apps of the Mac as the session's agent uses them: the picture of the app it is in, never clicked through (it is the
 * user's own screen), and Stop. A linked phone watches and stops; turning on, off and resuming are the computer's.
 */
export function ComputerView({ session }: { session: SessionInfo }) {
  const state = useSessions((s) => s.computers[session.id]);
  const support = useSessions((s) => s.computerSupport);
  const onDevice = useSessions((s) => s.device !== null);
  const send = useSessions((s) => s.send);
  const view = computerView(support, state);
  const words = t.computer;
  const turn = (action: 'on' | 'off' | 'resume') => () => send({ t: 'computer', sessionId: session.id, action });
  const turnOn = onDevice
    ? <p>{words.turnOnAtComputer}</p>
    : <button type="button" className="cp-button" data-variant="primary" onClick={turn('on')}>{words.turnOn}</button>;
  const on = !!state?.on;
  let body = <Note view={view} holder={state?.holder ?? null} failure={state?.failure}>{(view === 'off' || (view === 'failure' && !on)) && turnOn}</Note>;
  if (showsPicture(view, state)) body = <Picture session={session} app={state?.app?.name ?? ''} acting={state?.phase === 'acting'} />;
  // a linked phone can do nothing about what is missing: it reads that something is
  else if (view === 'setup' && state && !onDevice) body = <ComputerGuide sessionId={session.id} state={state} />;
  return (
    <section className="cp-panel-view cp-computer" aria-label={words.tab}>
      {on && !onDevice && (
        <header className="cp-panel-view__head cp-computer__bar">
          {state.app && <span className="cp-computer__letter" aria-hidden="true">{state.app.name.charAt(0).toUpperCase()}</span>}
          <span className="cp-computer__app">{state.app?.name ?? words.noApp}</span>
          <span className="cp-computer__state" role="status">{words.phases[phaseWord(state)]}</span>
          <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={turn('off')}>{words.turnOff}</button>
        </header>
      )}
      {view === 'paused' && (
        <div className="cp-computer__notice" role="alert">
          <span><strong>{words.paused}.</strong>{!onDevice && ` ${words.pausedHint}`}</span>
          {!onDevice && <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={turn('resume')}>{words.resume}</button>}
        </div>
      )}
      <div className="cp-computer__body">{body}</div>
      {state?.card && <ComputerCard key={state.card.id} session={session} card={state.card} />}
      {on && (
        <footer className="cp-computer__foot">
          <button type="button" className="cp-button cp-computer__stop" data-variant="danger" onClick={() => send({ t: 'computerStop', sessionId: session.id })}><SquareStopIcon />{words.stop}</button>
        </footer>
      )}
    </section>
  );
}

/** The stream of pictures (/computer/<session>/view), in the agent's colour while it acts. */
function Picture({ session, app, acting }: { session: SessionInfo; app: string; acting: boolean }) {
  const [broken, setBroken] = useState(false);
  // a new app gives a new picture: a stream that failed before is asked for again
  useEffect(() => setBroken(false), [app]);
  if (broken || !app) return <p className="cp-computer__none">{t.computer.noPicture}</p>;
  const style = { '--driver': darkEnoughForWhite(tagColor(displayName(session))) } as CSSProperties;
  return (
    <div className="cp-computer__screen" data-acting={acting || undefined} style={style}>
      <img className="cp-computer__picture" src={`/computer/${session.id}/view`} alt={t.computer.picture(app)} draggable={false} onError={() => setBroken(true)} />
    </div>
  );
}

/** Why there is no picture: off, not ready, another session's turn, withheld, failed. */
function Note({ view, holder, failure, children }: { view: ComputerViewKind; holder: string | null; failure?: string; children: ReactNode }) {
  const other = useSessions((s) => (holder ? s.sessions[holder] : undefined));
  const words = t.computer;
  const [title, text] = {
    oldMac: [words.oldMacTitle, words.oldMacText],
    off: [words.offTitle, words.offText],
    setup: [words.setupTitle, words.setupText],
    waiting: [words.phases.waiting, other ? words.waiting(displayName(other)) : words.waitingUnknown],
    hidden: [words.hiddenTitle, words.hiddenPassword],
    failure: [words.failureTitle, failure],
    // paused over a withheld picture, or a picture not drawn
    paused: [words.hiddenTitle, words.hiddenPassword],
    live: [words.offTitle, words.noPicture],
  }[view];
  return <EmptyState icon={<MacAppsIcon />} title={title!} text={text}>{children}</EmptyState>;
}
