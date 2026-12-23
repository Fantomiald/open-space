import { useEffect } from 'react';
import type { ComputerState } from '../../shared/computer.ts';
import type { ComputerCommand } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { setupSteps, waitsForPermission } from '../state/computer.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, CheckIcon, ExternalLinkIcon, StartingIcon } from './Icons.tsx';

const CHECK_MS = 2000;
const DRIVER_PAGE = 'https://github.com/openclaw/Peekaboo';
const PERMISSIONS = {
  screen: { ask: 'askScreen', open: 'openScreen' },
  accessibility: { ask: 'askAccessibility', open: 'openAccessibility' },
} as const;

/** What the computer still needs before an agent can act. macOS is asked nothing but by a click. */
export function ComputerGuide({ sessionId, state }: { sessionId: string; state: ComputerState }) {
  const send = useSessions((s) => s.send);
  const words = t.computer.guide;
  const steps = setupSteps(state);
  const waiting = waitsForPermission(state);
  useEffect(() => {
    if (!waiting) return;
    const timer = setInterval(() => { if (!document.hidden) send({ t: 'computer', sessionId, action: 'check' }); }, CHECK_MS);
    return () => clearInterval(timer);
  }, [waiting, sessionId, send]);

  const run = (action: ComputerCommand) => () => send({ t: 'computer', sessionId, action });
  const button = (action: ComputerCommand, label: string, primary = false) => (
    <button type="button" className="cp-button" data-variant={primary ? 'primary' : undefined} onClick={run(action)}>{label}</button>
  );
  const installStep = (
    <>
      <p>{words.driver} <a href={DRIVER_PAGE} target="_blank" rel="noreferrer">{words.driverPage}<ExternalLinkIcon /></a></p>
      {state.phase === 'installing'
        ? <p className="cp-computer__busy" role="status"><StartingIcon />{words.installing}</p>
        : <div className="cp-permission__actions">{button('install', state.failure ? words.retry : words.install, true)}</div>}
    </>
  );
  const permissionStep = (id: keyof typeof PERMISSIONS) => (
    <>
      <p>{words.why[id]} {words.tick(state.host)}</p>
      <div className="cp-permission__actions">
        {button(PERMISSIONS[id].ask, words.ask, true)}
        {button(PERMISSIONS[id].open, words.open)}
        {state.failure && button('check', words.retry)}
      </div>
      {/* every host but the app itself is the terminal Atrium was started in */}
      <p className="cp-computer__spread"><AlertIcon /><span>{state.host === 'Atrium' ? words.allSessions : words.allPrograms}</span></p>
      <p className="cp-computer__restart">{state.host === 'Atrium' ? words.restartApp : words.restartTerminal}</p>
    </>
  );

  return (
    <ol className="cp-computer__guide">
      {steps.map(({ id, status, open }, index) => (
        <li key={id} data-status={status} data-open={open || undefined}>
          <span className="cp-computer__number" aria-hidden="true">{status === 'done' ? <CheckIcon /> : index + 1}</span>
          <h3>{words.steps[id]}<span className="cp-sr-only"> {words.status[status]}</span></h3>
          {open && (
            <div className="cp-computer__step">
              {state.failure && <p className="cp-computer__failure" role="alert">{state.failure}</p>}
              {id === 'install' ? installStep : permissionStep(id)}
            </div>
          )}
        </li>
      ))}
    </ol>
  );
}
