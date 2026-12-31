import { useState, type ReactNode } from 'react';
import { accessShown, type AccessState } from '../../shared/access.ts';
import { DEVICE_PERMISSIONS, type DevicePermissions } from '../../shared/devices.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { PUSH_DETAILS, type PushDetail } from '../../shared/push.ts';
import { t } from '../i18n/index.ts';
import { isDevice } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { AccessStatus } from './AccessStatus.tsx';
import { ComputerGhost, LinkedDeviceTile, MachineTile, PhoneGhost, RemoveDialog, ThisComputerTile, TileList } from './DeviceTiles.tsx';
import { CreateButton, Group, GroupAction } from './Group.tsx';
import { LinkDialog, type LinkGoal } from './LinkDialog.tsx';
import { Choice, Row } from './PrefsRow.tsx';
import { Switch } from './Switch.tsx';

type Wanted = Pick<Preferences, 'phoneAccess' | 'tailscaleTrust' | 'devicePermissions' | 'pushDetail'>;

export function DevicesPanel({ wanted, change }: { wanted: Wanted; change: (changes: Partial<Preferences>) => void }) {
  const { devices, pairing, access } = useSessions((s) => s.devices);
  const linking = useSessions((s) => s.machineLinking);
  const machinesById = useSessions((s) => s.machines);
  const onDevice = useSessions((s) => isDevice(s.scope));
  const [open, setOpen] = useState(() => !!pairing || !!(linking && !linking.error));
  const [goal, setGoal] = useState<LinkGoal | null>(() => (pairing ? (pairing.kind === 'computer' ? 'share' : 'phone') : linking && !linking.error ? 'drive' : null));
  const [removingAll, setRemovingAll] = useState(false);
  const words = t.settings.devices;
  const tailscale = accessShown(access.tailscale, wanted.phoneAccess);
  const machines = onDevice ? [] : Object.values(machinesById);
  const alone = !devices.length && !machines.length;
  const link = (next: LinkGoal | null) => { setGoal(next); setOpen(true); };

  return (
    <>
      <Group title={words.yours} note={devices.length > 0 && words.expiry} holds="plain">
        {!alone && (
          <GroupAction>
            {devices.length > 1 && <button type="button" className="cp-button" data-variant="quiet" onClick={() => setRemovingAll(true)}>{words.revokeAll}</button>}
            <CreateButton label={words.link} onClick={() => link(null)} />
          </GroupAction>
        )}
        <TileList>
          <ThisComputerTile access={tailscale} />
          {machines.map((machine) => <MachineTile key={machine.id} machine={machine} />)}
          {devices.map((device) => <LinkedDeviceTile key={device.id} device={device} />)}
          {alone && <PhoneGhost onLink={() => link('phone')} />}
          {alone && !onDevice && <ComputerGhost onLink={() => link('drive')} />}
        </TileList>
      </Group>

      <RemoteAccess state={tailscale} on={wanted.phoneAccess} onToggle={(phoneAccess) => change({ phoneAccess })}>
        <Row id="tailscaleTrust" title={t.settings.prefs.rows.tailscaleTrust.title} hint={t.settings.prefs.rows.tailscaleTrust.hint}>
          <Switch checked={wanted.tailscaleTrust} onChange={(tailscaleTrust) => change({ tailscaleTrust })} label={t.settings.prefs.rows.tailscaleTrust.title} />
        </Row>
      </RemoteAccess>
      <PushDetailChoice detail={wanted.pushDetail} onChange={(pushDetail) => change({ pushDetail })} />
      {!onDevice && <Permissions permissions={wanted.devicePermissions} onChange={(devicePermissions) => change({ devicePermissions })} />}

      {open && <LinkDialog goal={goal} onGoal={setGoal} access={{ on: wanted.phoneAccess, turnOn: () => change({ phoneAccess: true }) }} onClose={() => setOpen(false)} />}
      {removingAll && (
        <RemoveDialog title={words.revokeAllAsk(devices.length)} action={words.revokeAll} onRemove={() => useSessions.getState().send({ t: 'deviceRevokeAll' })} onClose={() => setRemovingAll(false)}>
          <p>{words.revokeText}</p>
        </RemoveDialog>
      )}
    </>
  );
}

function RemoteAccess({ state, on, onToggle, children }: { state: AccessState; on: boolean; onToggle: (on: boolean) => void; children: ReactNode }) {
  const words = t.settings.devices;
  return (
    <Group title={words.access}>
      <Row id="device-access" title={words.tailscale.title} hint={words.tailscale.hint} extra={<div className="cp-access"><AccessStatus state={state} /></div>}>
        <button type="button" className="cp-button" onClick={() => onToggle(!on)}>{on ? words.turnOff : words.turnOn}</button>
      </Row>
      {children}
    </Group>
  );
}

function PushDetailChoice({ detail, onChange }: { detail: PushDetail; onChange: (detail: PushDetail) => void }) {
  const words = t.settings.devices.pushDetail;
  return (
    <Group title={words.title}>
      <Row id="device-push-detail" title={words.level} hint={words.hint} extra={<span className="cp-row__hint">{words.examples[detail]}</span>}>
        <Choice labelledBy="setting-device-push-detail-title" value={detail} onChange={onChange} options={PUSH_DETAILS.map((choice) => [choice, words.options[choice]] as const)} />
      </Row>
    </Group>
  );
}

function Permissions({ permissions, onChange }: { permissions: DevicePermissions; onChange: (permissions: DevicePermissions) => void }) {
  const words = t.settings.devices.permissions;
  return (
    <Group title={words.title}>
      {DEVICE_PERMISSIONS.map((permission) => {
        const { title, hint } = words[permission];
        return (
          <Row key={permission} id={`device-${permission}`} title={title} hint={hint}>
            <Switch checked={permissions[permission]} onChange={(on) => onChange({ ...permissions, [permission]: on })} label={title} />
          </Row>
        );
      })}
    </Group>
  );
}
