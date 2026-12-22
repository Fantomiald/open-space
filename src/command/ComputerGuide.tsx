import { useEffect } from 'react';
import type { ComputerState } from '../../shared/computer.ts';
import type { ComputerCommand } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { type SetupStep, setupSteps, waitsForPermission } from '../state/computer.ts';
import { useSessions } from '../state/sessions.ts';
import { CheckIcon, ExternalLinkIcon } from './Icons.tsx';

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
  const current = steps.find((step) => step.status !== 'done')?.id;
  const waiting = waitsForPermission(state);
  useEffect(() => {
    if (!waiting) return;
    const timer = setInterval(() => { if (!document.hidden) send({ t: 'computer', sessionId, action: 'check' }); }, CHECK_MS);
    return () => clearInterval(timer);
  }, [waiting, sessionId, send]);

  const run = (action: ComputerCommand) => () => send({ t: 'computer', sessionId, action });
  const button = (action: ComputerCommand, label: string, primary = false) => (
    <button type="button" className="cp-button" data-size="small" data-variant={primary ? 'primary' : undefined} onClick={run(action)}>{label}</button>
  );
  const installStep = () => {
    let action = <p role="status">{words.installing}</p>;
    if (state.phase !== 'installing') {
      action = <div className="cp-permission__actions">{button('install', state.failure ? words.retry : words.install, true)}</div>;
    }
    return (
      <>
        <p>{words.driver} <a href={DRIVER_PAGE} target="_blank" rel="noreferrer">{words.driverPage}<ExternalLinkIcon /></a></p>
        {action}
      </>
    );
  };
  const permissionStep = (id: keyof typeof PERMISSIONS) => (
    <>
      <p>{words.why[id]}</p>
      <p>{words.tick(state.host)}</p>
      {/* every host but the app itself is the terminal Atrium was started in */}
      {state.host !== 'Atrium' && <p>{words.allPrograms}</p>}
      <div className="cp-permission__actions">
        {button(PERMISSIONS[id].ask, words.ask, id === current)}
        {button(PERMISSIONS[id].open, words.open)}
        {state.failure && id === current && button('check', words.retry)}
      </div>
    </>
  );
  const body = ({ id }: SetupStep) => (id === 'install' ? installStep() : permissionStep(id));

  return (
    <div className="cp-computer__guide">
      <h3>{words.title}</h3>
      <ol>
        {steps.map((step, index) => (
          <li key={step.id} data-status={step.status}>
            <span className="cp-computer__number" aria-hidden="true">{step.status === 'done' ? <CheckIcon /> : index + 1}</span>
            <h4>{words.steps[step.id]}</h4>
            <span className="cp-computer__status">{words.status[step.status]}</span>
            {step.open && (
              <div className="cp-computer__step">
                {state.failure && step.id === current && <p className="cp-computer__failure" role="alert">{state.failure}</p>}
                {body(step)}
              </div>
            )}
          </li>
        ))}
      </ol>
      {!state.missing.includes('install') && <p className="cp-computer__restart">{state.host === 'Atrium' ? words.restartApp : words.restartTerminal}</p>}
    </div>
  );
}
