// Settings > Machines: the other computers running Atrium that this one drives (server/src/machines/relays/). One is added
// by pasting the address it printed, then comparing the 6 digits both sides show; the list says where each stands, and
// renames, retries or removes it. For a browser of this computer only: the server takes these messages from no device.
import { useEffect, useState, type FormEvent } from 'react';
import { MAX_DEVICE_NAME, spacedCode } from '../../shared/devices.ts';
import type { MachineLinking, MachineState } from '../../shared/machines.ts';
import type { ClientMessage } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { awaySince, type Machine } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, MachineIcon, PlusIcon, ReadyIcon, RefreshIcon, ServerOffIcon, StartingIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';

const send = (message: ClientMessage) => useSessions.getState().send(message);

export function MachinesPanel() {
  const machines = Object.values(useSessions((s) => s.machines));
  const linking = useSessions((s) => s.machineLinking);
  // one that no longer knows this computer leaves its place to the next (server/src/machines/link/machines.rs)
  const linked = machines.some((machine) => machine.state !== 'revoked');
  return (
    <section className="cp-prefs__group cp-keys cp-machines" aria-label={t.settings.prefs.sections.machines}>
      {machines.length > 0 && <div className="cp-prefs__card">{machines.map((machine) => <MachineRow key={machine.id} machine={machine} />)}</div>}
      {linked && !linking
        ? <p className="cp-keys__storage"><MachineIcon />{t.settings.machines.one}</p>
        : <AddMachine linking={linking} />}
    </section>
  );
}

/** The field for the address, then the digits to compare; why it did not work stays under the field, the address still in it. */
function AddMachine({ linking }: { linking: MachineLinking | null }) {
  const [address, setAddress] = useState('');
  // a link under way that ends with no machine and no reason (the server here restarted) is said, not dropped
  const [waiting, setWaiting] = useState(false);
  useEffect(() => { if (linking) setWaiting(!linking.error); }, [linking]);
  const words = t.settings.machines;

  if (linking && !linking.error) {
    const cancel = () => { if (send({ t: 'machineLinkCancel' })) setWaiting(false); };
    return (
      <div className="cp-prefs__card cp-devices__pairing" role="alert">
        <div className="cp-devices__steps">
          {linking.code ? (
            <>
              <p>{words.compare}</p>
              <output className="cp-devices__code">{spacedCode(linking.code)}</output>
            </>
          ) : <p>{words.reaching}</p>}
          <button type="button" className="cp-button" data-size="small" onClick={cancel}>{words.cancel}</button>
        </div>
      </div>
    );
  }

  const problem = linking?.error ?? (waiting ? words.stopped : null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (address.trim()) send({ t: 'machineLink', address: address.trim() });
  };
  return (
    <form className="cp-prefs__card cp-keys__form" onSubmit={submit}>
      <label className="cp-keys__form-title" htmlFor="machine-address">{words.add}</label>
      <p className="cp-keys__storage">{words.how}</p>
      <div className="cp-machines__field">
        <input id="machine-address" value={address} onChange={(e) => setAddress(e.target.value)} placeholder="https://name.ts.net/computer#…" autoComplete="off" spellCheck={false} />
        <button type="submit" className="cp-button" data-variant="primary" disabled={!address.trim()}><PlusIcon />{words.link}</button>
      </div>
      {problem && <p className="cp-keys__warning" role="alert"><AlertIcon />{problem}</p>}
    </form>
  );
}

const STATE_ICONS: Record<MachineState, typeof ReadyIcon> = {
  connecting: StartingIcon, online: ReadyIcon, offline: ServerOffIcon, older: AlertIcon, newer: AlertIcon, revoked: AlertIcon,
};
/** The states another try can change. */
const RETRIED: ReadonlySet<MachineState> = new Set<MachineState>(['offline', 'older', 'newer']);

/** Where a machine stands, in words: with its version and since when it is away; for two versions that differ, which side to update. */
function stateText(machine: Machine): string {
  const words = t.settings.machines;
  const { state, version } = machine;
  if (state === 'older' || state === 'newer') return words[state](version, __APP_VERSION__);
  if (state === 'connecting' || state === 'revoked') return words.states[state];
  const since = awaySince(machine);
  const text = since ? words.offlineSince(since) : words.states[state];
  return version ? `${text} · Atrium ${version}` : text;
}

function MachineRow({ machine }: { machine: Machine }) {
  const [mode, setMode] = useState<'show' | 'rename' | 'remove'>('show');
  const [name, setName] = useState(machine.name);
  const words = t.settings.machines;
  const { id, state } = machine;
  const StateIcon = STATE_ICONS[state];
  const save = (event: FormEvent) => {
    event.preventDefault();
    if (name.trim() && send({ t: 'machineRename', id, name: name.trim() })) setMode('show');
  };

  const status = <span className="cp-machines__state" data-state={state} role="status"><StateIcon />{stateText(machine)}</span>;
  const asked = mode === 'remove' && (
    <div className="cp-machines__confirm">
      <p>{words.removeAsk(machine.name)}</p>
      {/* it is told while it can hear it; else it keeps this computer in its list until revoked there */}
      {state !== 'online' && state !== 'revoked' && <p>{words.revokeThere(machine.name)}</p>}
      <span className="cp-keys__confirm-buttons">
        <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => send({ t: 'machineRemove', id })}>{words.remove}</button>
        <button type="button" className="cp-button" data-size="small" onClick={() => setMode('show')}>{words.cancel}</button>
      </span>
    </div>
  );
  const renaming = mode === 'rename' && (
    <form className="cp-devices__rename" onSubmit={save}>
      <input aria-label={words.nameLabel} value={name} maxLength={MAX_DEVICE_NAME} onChange={(e) => setName(e.target.value)} spellCheck={false} />
      <span className="cp-keys__confirm-buttons">
        <button type="submit" className="cp-button" data-size="small" data-variant="primary" disabled={!name.trim()}>{words.save}</button>
        <button type="button" className="cp-button" data-size="small" onClick={() => setMode('show')}>{words.cancel}</button>
      </span>
    </form>
  );

  return (
    <Row id={`machine-${id}`} icon={<MachineIcon />} title={machine.name} hint={<code>{machine.address}</code>} extra={<>{status}{asked}{renaming}</>}>
      {mode === 'show' && (
        <>
          {RETRIED.has(state) && <button type="button" className="cp-button" data-size="small" onClick={() => send({ t: 'machineRetry', id })}><RefreshIcon />{words.retry}</button>}
          <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => { setName(machine.name); setMode('rename'); }}>{words.rename}</button>
          <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setMode('remove')}>{words.remove}</button>
        </>
      )}
    </Row>
  );
}
