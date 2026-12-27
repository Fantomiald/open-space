import { useEffect, useState, type FormEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { accessShown } from '../../shared/access.ts';
import { spacedCode, type DeviceKind } from '../../shared/devices.ts';
import { MAX_MACHINES } from '../../shared/machines.ts';
import type { ClientMessage } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useNow } from '../lib/useNow.ts';
import { isDevice } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { AccessStatus } from './AccessStatus.tsx';
import { Copyable } from './Copyable.tsx';
import { AlertIcon, BackIcon, CheckIcon, DeskIcon, LockIcon, MachineIcon, PhoneIcon, StartingIcon } from './Icons.tsx';
import { Modal } from './Modal.tsx';
import { QrCode } from './QrCode.tsx';

const send = (message: ClientMessage) => useSessions.getState().send(message);

export type LinkGoal = 'phone' | 'drive' | 'share';
const OFFERED: Record<'phone' | 'share', DeviceKind> = { phone: 'mobile', share: 'computer' };
const GOAL_ICONS = { phone: PhoneIcon, drive: MachineIcon, share: DeskIcon };

interface Access { on: boolean; turnOn: () => void }

export function stopLinking() {
  const { devices: { pairing }, machineLinking } = useSessions.getState();
  if (pairing && !pairing.request?.approved) send({ t: 'deviceOfferCancel' });
  if (machineLinking) send({ t: 'machineLinkCancel' });
}

export function LinkDialog({ goal, onGoal, access, onClose }: { goal: LinkGoal | null; onGoal: (goal: LinkGoal | null) => void; access: Access; onClose: () => void }) {
  const onDevice = useSessions((s) => isDevice(s.scope));
  const words = t.settings.devices;
  const shown = goal ?? (onDevice ? 'phone' : null);
  const back = onDevice ? undefined : () => { stopLinking(); onGoal(null); };
  return createPortal(
    <Modal title={shown ? words.goals[shown].title : words.link} onClose={() => { stopLinking(); onClose(); }}>
      {shown === null && <Goals onPick={onGoal} />}
      {shown === 'drive' && <DriveSteps onBack={back} onClose={onClose} />}
      {(shown === 'phone' || shown === 'share') && <OfferSteps key={shown} goal={shown} access={access} onBack={back} onClose={onClose} />}
    </Modal>,
    document.body,
  );
}

function Goals({ onPick }: { onPick: (goal: LinkGoal) => void }) {
  const words = t.settings.devices;
  const full = useSessions((s) => s.devices.devices.length >= s.devices.max);
  const max = useSessions((s) => s.devices.max);
  const linked = useSessions((s) => s.machines);
  const machines = Object.values(linked).filter((machine) => machine.state !== 'revoked');
  const blocked: Record<LinkGoal, string | null> = {
    phone: full ? words.full(max) : null, share: full ? words.full(max) : null,
    drive: machines.length >= MAX_MACHINES ? t.settings.machines.one(machines[0]!.name) : null,
  };
  return (
    <div className="cp-choices">
      {(['phone', 'drive', 'share'] as const).map((goal) => {
        const Icon = GOAL_ICONS[goal];
        return (
          <button key={goal} type="button" className="cp-choice" disabled={blocked[goal] !== null} onClick={() => onPick(goal)}>
            <Icon /><strong>{words.goals[goal].title}</strong><span>{blocked[goal] ?? words.goals[goal].text}</span>
          </button>
        );
      })}
    </div>
  );
}

type StepState = 'done' | 'now' | 'next';
export const stepState = (step: number, now: number): StepState => (step < now ? 'done' : step === now ? 'now' : 'next');

export function Step({ number, state, title, children }: { number: number; state: StepState; title: string; children?: ReactNode }) {
  return (
    <li className="cp-linking__step" data-state={state} aria-current={state === 'now' ? 'step' : undefined}>
      <span className="cp-linking__number">{state === 'done' ? <CheckIcon /> : number}</span>
      <div className="cp-linking__step-body">
        <strong>{title}</strong>
        {state === 'now' && children}
      </div>
    </li>
  );
}

function Digits({ code }: { code: string }) {
  return (
    <output className="cp-linking__digits" aria-label={spacedCode(code)}>
      <span aria-hidden="true">{code.slice(0, 3)}</span><span aria-hidden="true">{code.slice(3)}</span>
    </output>
  );
}

export function Waiting({ children }: { children: ReactNode }) {
  return <p className="cp-linking__waiting" role="status"><StartingIcon />{children}</p>;
}

function Actions({ onBack, children }: { onBack?: () => void; children?: ReactNode }) {
  return (
    <div className="cp-form__actions cp-linking__actions">
      {onBack && <button type="button" className="cp-button" data-variant="quiet" onClick={onBack}><BackIcon />{t.settings.devices.back}</button>}
      {children}
    </div>
  );
}

function Linked({ name, text, children }: { name: string; text: string; children: ReactNode }) {
  return (
    <>
      <div className="cp-linking__done" role="status">
        <span className="cp-linking__check"><CheckIcon /></span>
        <strong>{t.settings.devices.linked(name)}</strong>
        <p>{text}</p>
      </div>
      <Actions>{children}</Actions>
    </>
  );
}

const countdown = (ms: number) => {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
};

function OfferSteps({ goal, access, onBack, onClose }: { goal: 'phone' | 'share'; access: Access; onBack?: () => void; onClose: () => void }) {
  const { devices, pairing, access: { tailscale } } = useSessions((s) => s.devices);
  const [known] = useState(() => new Set(devices.map((device) => device.id)));
  const [offer, setOffer] = useState<'none' | 'asked' | 'shown'>('none');
  const [linkShown, setLinkShown] = useState(false);
  const now = useNow(1000);
  const words = t.settings.devices;
  const kind = OFFERED[goal];
  const state = accessShown(tailscale, access.on);
  const ready = state.state === 'ready';
  const mine = pairing?.kind === kind ? pairing : null;
  const request = mine?.request;
  const added = devices.find((device) => device.kind === kind && !known.has(device.id));

  useEffect(() => {
    if (mine) setOffer('shown');
    else if (ready && offer === 'none' && send({ t: 'deviceOffer', via: 'tailscale', kind })) setOffer('asked');
  }, [mine, ready, offer, kind]);

  if (added && !mine) {
    return <Linked name={added.name} text={words.goals[goal].done}><button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={onClose}>{words.finish}</button></Linked>;
  }

  const step = !ready ? 1 : request ? 3 : 2;
  const ended = offer === 'shown' && !mine;
  const left = mine && <span className="cp-linking__left">{words.expiresIn(countdown(mine.expiresAt - now))}</span>;
  const decide = (allow: boolean) => { if (request) send({ t: 'deviceDecide', requestId: request.id, allow }); };
  return (
    <>
      <ol className="cp-linking">
        <Step number={1} state={stepState(1, step)} title={words.steps.access}>
          <p>{words.tailscale.hint}</p>
          {state.state === 'off'
            ? <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={access.turnOn}>{words.turnOn}</button>
            : <AccessStatus state={state} />}
        </Step>
        <Step number={2} state={stepState(2, step)} title={goal === 'phone' ? words.steps.scan : words.steps.paste}>
          {ended && (
            <>
              <p className="cp-linking__problem" role="alert"><AlertIcon />{words.ended}</p>
              <button type="button" className="cp-button" data-variant="primary" onClick={() => setOffer('none')}>{words.newCode}</button>
            </>
          )}
          {!ended && !mine && <Waiting>{words.preparing}</Waiting>}
          {mine && goal === 'phone' && (
            <div className="cp-linking__scan">
              <QrCode text={mine.url} label={words.qrLabel} />
              <div>
                <p>{words.scan}</p>
                {left}
                {!linkShown && <button type="button" className="cp-button" data-size="small" onClick={() => setLinkShown(true)}>{words.showLink}</button>}
              </div>
            </div>
          )}
          {mine && goal === 'phone' && linkShown && <div className="cp-devices__link"><Copyable text={mine.url} /></div>}
          {mine && goal === 'share' && (
            <>
              <p>{words.paste}</p>
              <div className="cp-devices__link"><Copyable text={mine.url} /></div>
              {left}
              <p className="cp-linking__caution"><LockIcon />{words.may}</p>
            </>
          )}
        </Step>
        <Step number={3} state={stepState(3, step)} title={words.steps.compare}>
          {request && <p>{words.asks(request.name)}</p>}
          {request && <Digits code={request.code} />}
          {request?.approved ? <Waiting>{words.connecting}</Waiting> : left}
        </Step>
      </ol>
      <Actions onBack={request ? undefined : onBack}>
        {request && !request.approved && (
          <>
            <button type="button" className="cp-button" onClick={() => decide(false)}>{words.refuse}</button>
            <button type="button" className="cp-button" data-variant="primary" onClick={() => decide(true)}>{words.allow}</button>
          </>
        )}
      </Actions>
    </>
  );
}

function DriveSteps({ onBack, onClose }: { onBack?: () => void; onClose: () => void }) {
  const machines = useSessions((s) => s.machines);
  const linking = useSessions((s) => s.machineLinking);
  const [known] = useState(() => new Set(Object.keys(machines)));
  const [address, setAddress] = useState('');
  const [waiting, setWaiting] = useState(false);
  useEffect(() => { if (linking) setWaiting(!linking.error); }, [linking]);
  const words = t.settings.machines;
  const added = Object.values(machines).find((machine) => !known.has(machine.id));

  if (added && !linking) {
    const start = () => {
      onClose();
      const store = useSessions.getState();
      store.openSettings(false);
      if (store.view !== 'focus') store.setView('focus');
      store.openNewSession({ machine: added.id });
    };
    return (
      <Linked name={added.name} text={t.settings.devices.goals.drive.done}>
        <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{t.settings.devices.finish}</button>
        <button type="button" className="cp-button" data-variant="primary" data-autofocus onClick={start}>{words.start}</button>
      </Linked>
    );
  }

  const running = linking && !linking.error;
  const step = running && linking.code ? 3 : 2;
  const problem = linking?.error ?? (waiting && !linking ? words.stopped : null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (address.trim()) send({ t: 'machineLink', address: address.trim() });
  };
  return (
    <form className="cp-linking__form" onSubmit={submit}>
      <ol className="cp-linking">
        <Step number={1} state={step === 3 ? 'done' : 'now'} title={words.steps.open}>
          <p>{words.how}</p>
          <p>{words.noScreen} <code>~/snowkite/current/snowkite-server machine link</code></p>
        </Step>
        <Step number={2} state={stepState(2, step)} title={words.steps.paste}>
          <input value={address} data-autofocus disabled={!!running} aria-label={words.address} onChange={(event) => setAddress(event.target.value)} placeholder="https://name.ts.net/computer#…" autoComplete="off" spellCheck={false} />
          {running && <Waiting>{words.reaching}</Waiting>}
          {problem && <p className="cp-linking__problem" role="alert"><AlertIcon />{problem}</p>}
        </Step>
        <Step number={3} state={stepState(3, step)} title={words.steps.compare}>
          <p>{words.compare}</p>
          {linking?.code && <Digits code={linking.code} />}
          <Waiting>{words.allowThere}</Waiting>
        </Step>
      </ol>
      <Actions onBack={onBack}>
        {step === 2 && <button type="submit" className="cp-button" data-variant="primary" disabled={!address.trim() || !!running}>{words.next}</button>}
      </Actions>
    </form>
  );
}
