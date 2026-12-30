import { Children, createContext, useContext, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type FormEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { MAX_DEVICE_NAME, type DeviceInfo } from '../../shared/devices.ts';
import type { MachineState } from '../../shared/machines.ts';
import type { ClientMessage } from '../../shared/protocol.ts';
import type { AccessState } from '../../shared/access.ts';
import { t } from '../i18n/index.ts';
import { formatAgo } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { awaySince, onComputer, type Machine } from '../state/machines.ts';
import { useSessions } from '../state/sessions.ts';
import { sessionStatus, stateGroups } from '../state/status.ts';
import { tileRows } from '../state/tile-rows.ts';
import { PencilIcon, PlusIcon, RefreshIcon, RemoveIcon } from './Icons.tsx';
import type { MenuItem } from './MenuItems.tsx';
import { Modal } from './Modal.tsx';
import { ActionMenu } from './ModWindows.tsx';

const send = (message: ClientMessage) => useSessions.getState().send(message);

type Shape = 'laptop' | 'display' | 'phone';
type Tone = 'on' | 'wait' | 'off';

const SCREEN_ROWS = ['first', 'second', 'third', 'fourth', 'fifth'];

function useComputerSessions(machine?: string) {
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  return useMemo(() => {
    const listed = stateGroups(onComputer(Object.values(sessions), machine), seen).flat();
    return { count: listed.length, rows: listed.slice(0, SCREEN_ROWS.length).map((session) => sessionStatus(session, seen) ?? 'idle') };
  }, [sessions, seen, machine]);
}

function Screen({ shape, rows = [], off, children }: { shape: Shape; rows?: string[]; off?: boolean; children?: ReactNode }) {
  return (
    <span className="cp-device__art" data-shape={shape} data-off={off || undefined} aria-hidden="true">
      <span className="cp-device__screen">
        {children ?? (
          <>
            <span className="cp-device__list">{SCREEN_ROWS.slice(0, rows.length).map((row, index) => <i key={row} data-status={rows[index]} />)}</span>
            {shape !== 'phone' && <span className="cp-device__pane"><i /><i /><i /><b /></span>}
          </>
        )}
      </span>
      {shape !== 'phone' && <span className="cp-device__base" />}
    </span>
  );
}

const TileSpan = createContext<CSSProperties | undefined>(undefined);

export function TileList({ children }: { children: ReactNode }) {
  const list = useRef<HTMLUListElement>(null);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const element = list.current;
    if (!element) return;
    const measure = () => { if (element.clientWidth) setRoom(element.clientWidth); };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  const tiles = Children.toArray(children);
  const laid = tileRows(tiles.length, room);
  const rows = laid.beside ? tiles.map(() => 1) : laid.rows;
  const columns = [...new Set(rows)].reduce((product, row) => product * row, 1);
  const spans = rows.flatMap((row) => Array.from({ length: row }, () => ({ gridColumn: `span ${columns / row}` })));
  return (
    <ul ref={list} className="cp-devices__grid" data-beside={laid.beside || undefined} data-alone={(laid.beside && tiles.length === 1) || undefined} style={{ '--columns': columns } as CSSProperties}>
      {tiles.map((tile, index) => <TileSpan key={(tile as { key?: string }).key ?? index} value={spans[index]}>{tile}</TileSpan>)}
    </ul>
  );
}

export function Tile({ art, name, tone, state, meta, note, items, children }: {
  art: ReactNode; name: string; tone: Tone; state: string; meta?: string; note?: string; items?: readonly MenuItem[]; children?: ReactNode;
}) {
  return (
    <li className="cp-device" data-tone={tone} style={useContext(TileSpan)}>
      <span className="cp-device__stage">{art}</span>
      <div className="cp-device__text">
        <strong title={name}>{name}</strong>
        <span className="cp-device__state" role="status">{state}</span>
        {meta && <span className="cp-device__meta" title={meta}>{meta}</span>}
        {note && <p className="cp-device__note">{note}</p>}
        {children}
      </div>
      {items && <ActionMenu items={items} />}
    </li>
  );
}

export function ThisComputerTile({ access }: { access: AccessState }) {
  const { count, rows } = useComputerSessions();
  const words = t.settings.devices.here;
  return (
    <Tile
      art={<Screen shape="laptop" rows={rows} />} name={words.name} tone={access.state === 'ready' ? 'on' : access.state === 'waiting' ? 'wait' : 'off'}
      state={words.states[access.state]} meta={[`Snowkite ${__APP_VERSION__}`, count > 0 && t.settings.machines.sessions(count)].filter(Boolean).join(' · ')}
    />
  );
}

export function PhoneGhost({ onLink }: { onLink: () => void }) {
  return <Ghost shape="phone" {...t.settings.devices.ghosts.phone} onLink={onLink} />;
}

export function ComputerGhost({ onLink }: { onLink: () => void }) {
  return <Ghost shape="display" {...t.settings.devices.ghosts.computer} onLink={onLink} />;
}

function Ghost({ shape, title, text, action, onLink }: { shape: Shape; title: string; text: string; action: string; onLink: () => void }) {
  return (
    <li className="cp-device" data-ghost style={useContext(TileSpan)}>
      <span className="cp-device__stage"><Screen shape={shape}><PlusIcon /></Screen></span>
      <div className="cp-device__text">
        <strong>{title}</strong>
        <p className="cp-device__note">{text}</p>
        <button type="button" className="cp-button" data-size="small" aria-label={`${title}: ${action}`} onClick={onLink}>{action}</button>
      </div>
    </li>
  );
}

const RETRIED: ReadonlySet<MachineState> = new Set<MachineState>(['offline', 'older', 'newer']);
const MACHINE_TONES: Record<MachineState, Tone> = { online: 'on', connecting: 'off', offline: 'off', older: 'wait', newer: 'wait', revoked: 'wait' };

function machineNote({ state, version }: Machine): string | undefined {
  const words = t.settings.machines;
  if (state === 'older' || state === 'newer') return words[state](version, __APP_VERSION__);
  return state === 'revoked' ? words.revoked : undefined;
}

export function MachineTile({ machine }: { machine: Machine }) {
  const [asked, setAsked] = useState<'rename' | 'remove' | null>(null);
  const { count, rows } = useComputerSessions(machine.id);
  const words = t.settings.machines;
  const { id, name, state, version } = machine;
  const since = awaySince(machine);
  const close = () => setAsked(null);
  const retry = () => send({ t: 'machineRetry', id });
  const items: MenuItem[] = [
    { label: words.rename, icon: <PencilIcon />, run: () => setAsked('rename') },
    { label: words.remove, icon: <RemoveIcon />, danger: true, run: () => setAsked('remove') },
  ];
  return (
    <>
      <Tile
        art={<Screen shape="display" rows={rows} off={state !== 'online'} />} name={name} tone={MACHINE_TONES[state]} items={items}
        state={since ? words.offlineSince(since) : words.states[state]} note={machineNote(machine)}
        meta={[version && `Snowkite ${version}`, count > 0 && words.sessions(count)].filter(Boolean).join(' · ')}
      >
        {RETRIED.has(state) && <button type="button" className="cp-button" data-size="small" onClick={retry}><RefreshIcon />{words.retry}</button>}
      </Tile>
      {asked === 'rename' && <RenameDialog name={name} label={words.nameLabel} onSave={(next) => send({ t: 'machineRename', id, name: next })} onClose={close} />}
      {asked === 'remove' && (
        <RemoveDialog title={words.removeAsk(name)} action={words.remove} onRemove={() => send({ t: 'machineRemove', id })} onClose={close}>
          <p>{words.removeText}</p>
          {state !== 'online' && state !== 'revoked' && <p>{words.revokeThere(name)}</p>}
        </RemoveDialog>
      )}
    </>
  );
}

export function LinkedDeviceTile({ device }: { device: DeviceInfo }) {
  const [asked, setAsked] = useState<'rename' | 'remove' | null>(null);
  const now = useNow();
  const rows = useComputerSessions().rows;
  const words = t.settings.devices;
  const { id, name, kind, lastAddress, lastSeenAt, notifications } = device;
  const close = () => setAsked(null);
  const items: MenuItem[] = [
    { label: words.rename, icon: <PencilIcon />, run: () => setAsked('rename') },
    { label: words.revoke, icon: <RemoveIcon />, danger: true, run: () => setAsked('remove') },
  ];
  const about = kind === 'computer' ? words.drivesThis : notifications ? words.notificationsOn : words.notificationsOff;
  return (
    <>
      <Tile
        art={<Screen shape={kind === 'computer' ? 'laptop' : 'phone'} rows={rows} />} name={name} tone="off" items={items}
        state={lastAddress ? words.seen(formatAgo(now - lastSeenAt)) : words.never} meta={[about, lastAddress].filter(Boolean).join(' · ')}
      />
      {asked === 'rename' && <RenameDialog name={name} label={words.nameLabel} onSave={(next) => send({ t: 'deviceRename', id, name: next })} onClose={close} />}
      {asked === 'remove' && <RemoveDialog title={words.revokeAsk(name)} action={words.revoke} onRemove={() => send({ t: 'deviceRevoke', id })} onClose={close}><p>{words.revokeText}</p></RemoveDialog>}
    </>
  );
}

function RenameDialog({ name, label, onSave, onClose }: { name: string; label: string; onSave: (name: string) => boolean; onClose: () => void }) {
  const [typed, setTyped] = useState(name);
  const words = t.settings.devices;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (typed.trim() && onSave(typed.trim())) onClose();
  };
  return createPortal(
    <Modal title={words.rename} onClose={onClose}>
      <form className="cp-form" onSubmit={submit}>
        <label>{label}<input data-autofocus value={typed} maxLength={MAX_DEVICE_NAME} onChange={(event) => setTyped(event.target.value)} spellCheck={false} /></label>
        <div className="cp-form__actions">
          <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{words.cancel}</button>
          <button type="submit" className="cp-button" data-variant="primary" disabled={!typed.trim()}>{words.save}</button>
        </div>
      </form>
    </Modal>,
    document.body,
  );
}

export function RemoveDialog({ title, action, onRemove, onClose, children }: { title: string; action: string; onRemove: () => boolean; onClose: () => void; children: ReactNode }) {
  return createPortal(
    <Modal title={title} onClose={onClose}>
      <div className="cp-linking__words">{children}</div>
      <div className="cp-form__actions">
        <button type="button" className="cp-button" data-variant="quiet" onClick={onClose}>{t.settings.devices.cancel}</button>
        <button type="button" className="cp-button" data-variant="danger" onClick={() => { if (onRemove()) onClose(); }}>{action}</button>
      </div>
    </Modal>,
    document.body,
  );
}
