import { useState, type ReactNode } from 'react';
import { accessShown, type AccessState } from '../../shared/access.ts';
import { DEVICE_PERMISSIONS, type DevicePermission, type DevicePermissions } from '../../shared/devices.ts';
import type { Preferences } from '../../shared/protocol.ts';
import { PUSH_DETAILS, type PushDetail } from '../../shared/push.ts';
import { t } from '../i18n/index.ts';
import { isDevice } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { AccessStatus } from './AccessStatus.tsx';
import { ComputerGhost, LinkedDeviceTile, MachineTile, PhoneGhost, RemoveDialog, ThisComputerTile } from './DeviceTiles.tsx';
import { AutomatonIcon, BellIcon, BranchIcon, FolderIcon, GlobeIcon, KeyIcon, NotesIcon, PaletteIcon, PhoneIcon, PlusIcon } from './Icons.tsx';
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
  const phones = devices.filter((device) => device.kind === 'mobile');
  const link = (next: LinkGoal | null) => { setGoal(next); setOpen(true); };

  return (
    <section className="cp-prefs__group cp-keys cp-devices" aria-label={t.settings.prefs.sections.devices}>
      <h4 className="cp-devices__step">
        {words.yours}
        <span className="cp-devices__tools">
          {devices.length > 1 && <button type="button" className="cp-button" data-variant="quiet" onClick={() => setRemovingAll(true)}>{words.revokeAll}</button>}
          <button type="button" className="cp-button" data-variant="primary" onClick={() => link(null)}><PlusIcon />{words.link}</button>
        </span>
      </h4>
      <ul className="cp-devices__grid">
        <ThisComputerTile access={tailscale} />
        {machines.map((machine) => <MachineTile key={machine.id} machine={machine} />)}
        {devices.map((device) => <LinkedDeviceTile key={device.id} device={device} />)}
        {!phones.length && <PhoneGhost onLink={() => link('phone')} />}
        {!onDevice && !machines.length && <ComputerGhost onLink={() => link('drive')} />}
      </ul>
      {devices.length > 0 && <p className="cp-devices__foot">{words.expiry}</p>}

      <RemoteAccess state={tailscale} on={wanted.phoneAccess} onToggle={(phoneAccess) => change({ phoneAccess })}>
        <Row id="tailscaleTrust" icon={<PhoneIcon />} title={t.settings.prefs.rows.tailscaleTrust.title} hint={t.settings.prefs.rows.tailscaleTrust.hint}>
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
    </section>
  );
}

function RemoteAccess({ state, on, onToggle, children }: { state: AccessState; on: boolean; onToggle: (on: boolean) => void; children: ReactNode }) {
  const words = t.settings.devices;
  return (
    <>
      <h4 className="cp-devices__step">{words.access}</h4>
      <div className="cp-prefs__card">
        <Row id="device-access" icon={<GlobeIcon />} title={words.tailscale.title} hint={words.tailscale.hint} extra={<div className="cp-access"><AccessStatus state={state} /></div>}>
          <button type="button" className="cp-button" onClick={() => onToggle(!on)}>{on ? words.turnOff : words.turnOn}</button>
        </Row>
        {children}
      </div>
    </>
  );
}

function PushDetailChoice({ detail, onChange }: { detail: PushDetail; onChange: (detail: PushDetail) => void }) {
  const words = t.settings.devices.pushDetail;
  return (
    <>
      <h4 className="cp-devices__step">{words.title}</h4>
      <div className="cp-prefs__card">
        <Row id="device-push-detail" icon={<BellIcon muted={false} />} title={words.level} hint={words.hint} extra={<span className="cp-prefs__row-hint">{words.examples[detail]}</span>}>
          <Choice labelledBy="setting-device-push-detail-title" value={detail} onChange={onChange} options={PUSH_DETAILS.map((choice) => [choice, words.options[choice]] as const)} />
        </Row>
      </div>
    </>
  );
}

const PERMISSION_ICONS: Record<DevicePermission, () => ReactNode> = { notes: NotesIcon, files: FolderIcon, branches: BranchIcon, triggers: AutomatonIcon, preferences: PaletteIcon, full: KeyIcon };

function Permissions({ permissions, onChange }: { permissions: DevicePermissions; onChange: (permissions: DevicePermissions) => void }) {
  const words = t.settings.devices.permissions;
  return (
    <>
      <h4 className="cp-devices__step">{words.title}</h4>
      <div className="cp-prefs__card">
        {DEVICE_PERMISSIONS.map((permission) => {
          const Icon = PERMISSION_ICONS[permission];
          const { title, hint } = words[permission];
          return (
            <Row key={permission} id={`device-${permission}`} icon={<Icon />} title={title} hint={hint}>
              <Switch checked={permissions[permission]} onChange={(on) => onChange({ ...permissions, [permission]: on })} label={title} />
            </Row>
          );
        })}
      </div>
    </>
  );
}
