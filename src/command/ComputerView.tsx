import { type ReactNode, useEffect, useState } from 'react';
import type { ComputerAsked, ComputerState } from '../../shared/computer.ts';
import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { computerView, type ComputerViewKind, showsPicture } from '../state/computer.ts';
import { displayName } from '../state/queue.ts';
import { useSessions } from '../state/sessions.ts';
import { AppIcon } from './AppIcon.tsx';
import { ComputerCard } from './ComputerCard.tsx';
import { ComputerGuide } from './ComputerGuide.tsx';
import { ComputerPhase } from './ComputerPhase.tsx';
import { Halo } from './Halo.tsx';
import { AlertIcon, CursorIcon, HandIcon, LockIcon, MacAppsIcon, PauseIcon, PermissionIcon, PowerIcon, PreviewIcon, SquareStopIcon } from './Icons.tsx';
import { EmptyState } from './PrefsRow.tsx';

/**
 * The apps of the Mac as the session's agent uses them: the picture of the app it is in, never clicked through (it is the
 * user's own screen), what it asks at the foot, and Stop. A linked phone watches and stops; the rest is the computer's.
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
  const guided = view === 'setup' && !!state && !onDevice;
  let body = <Note view={view} holder={state?.holder ?? null} failure={state?.failure}>{(view === 'off' || (view === 'failure' && !state?.on)) && turnOn}</Note>;
  if (showsPicture(view, state) && state) body = <Picture session={session} state={state} />;
  // a linked phone can do nothing about what is missing: it reads that something is
  else if (guided) body = <ComputerGuide sessionId={session.id} state={state} />;
  return (
    <section className="cp-panel-view cp-computer" data-state={view} aria-label={words.tab}>
      {state?.on && (
        <header className="cp-panel-view__head cp-computer__bar">
          {guided ? <strong className="cp-computer__app">{words.guide.title}</strong> : (
            <>
              {state.app && <AppIcon sessionId={session.id} app={state.app} size="small" />}
              {state.app && <strong className="cp-computer__app">{state.app.name}</strong>}
              <ComputerPhase state={state} />
            </>
          )}
          {!onDevice && <button type="button" className="cp-icon-button cp-computer__off" aria-label={words.turnOff} title={words.turnOff} onClick={turn('off')}><PowerIcon /></button>}
          {!guided && <button type="button" className="cp-button cp-computer__stop" data-size="small" data-variant="danger" onClick={() => send({ t: 'computerStop', sessionId: session.id })}><SquareStopIcon />{words.stop}</button>}
        </header>
      )}
      <div className="cp-computer__body">{body}</div>
      {state?.card && <ComputerCard key={state.card.id} session={session} card={state.card} docked />}
      {view === 'paused' && !state?.card && (
        <div className="cp-ask" data-docked role="alert">
          <div className="cp-ask__head">
            <span className="cp-app-icon" data-size="medium" data-letter aria-hidden="true"><HandIcon /></span>
            <div>
              <strong className="cp-ask__title">{words.paused}</strong>
              <p className="cp-ask__why">{words.pausedHint}</p>
            </div>
          </div>
          {!onDevice && (
            <div className="cp-permission__actions">
              <button type="button" className="cp-button" data-variant="primary" onClick={turn('resume')}>{words.resume}</button>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

/** The stream of pictures (/computer/<session>/view), or the app alone before the first one. */
function Picture({ session, state: { app, phase, card } }: { session: SessionInfo; state: ComputerState }) {
  const [broken, setBroken] = useState(false);
  const name = app?.name ?? '';
  // a new app gives a new picture: a stream that failed before is asked for again
  useEffect(() => setBroken(false), [name]);
  if (broken || !name) {
    if (card) return <div className="cp-computer__alone"><Halo busy around={80}><AppIcon sessionId={session.id} app={card.app} size="large" /></Halo></div>;
    return <EmptyState halo={name ? 'busy' : 'calm'} icon={<CursorIcon />} title={t.computer.readyTitle} text={name ? t.computer.noPicture : t.computer.readyText} />;
  }
  return (
    <div className="cp-computer__screen" data-acting={phase === 'acting' || undefined}>
      <img className="cp-computer__picture" src={`/computer/${session.id}/view`} alt={t.computer.picture(name)} draggable={false} onError={() => setBroken(true)} />
      {card?.once && <ClickMark asked={card.asked} />}
    </div>
  );
}

/** Where the click of the card would land, lit on the picture as `object-fit: contain` draws it. */
function ClickMark({ asked }: { asked: ComputerAsked }) {
  if (asked.kind !== 'click' || !asked.at) return null;
  const { x, y, width, height } = asked.at;
  const radius = Math.max(width, height) / 28;
  const around = `M0 0H${width}V${height}H0ZM${x - radius} ${y}a${radius} ${radius} 0 1 0 ${radius * 2} 0a${radius} ${radius} 0 1 0 ${-radius * 2} 0Z`;
  return (
    <svg className="cp-computer__mark" viewBox={`0 0 ${width} ${height}`} aria-hidden="true">
      <path d={around} fillRule="evenodd" /><circle cx={x} cy={y} r={radius} />
    </svg>
  );
}

const NOTE_ICONS: Partial<Record<ComputerViewKind, typeof AlertIcon>> = { waiting: PauseIcon, hidden: LockIcon, paused: LockIcon, failure: AlertIcon };

const NOTE_HALOS: Partial<Record<ComputerViewKind, 'calm' | 'busy'>> = { off: 'calm', live: 'calm', waiting: 'busy' };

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
    live: [words.readyTitle, words.readyText],
  }[view];
  const Icon = NOTE_ICONS[view] ?? MacAppsIcon;
  return (
    <EmptyState halo={NOTE_HALOS[view]} icon={<Icon />} title={title!} text={text}>
      {view === 'off' && (
        <ul className="cp-computer__promises">
          <li><PermissionIcon />{words.promises.agree}</li>
          <li><PreviewIcon />{words.promises.watch}</li>
          <li><HandIcon />{words.promises.stop}</li>
        </ul>
      )}
      {children}
    </EmptyState>
  );
}
