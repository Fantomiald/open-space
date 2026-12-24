// Settings > Devices, in two steps. 1: how a phone or another computer reaches this one, Tailscale (on the same Wi-Fi as on 4G),
// switched on here and shown as it really is (shared/access.ts): off, on but waiting with the step that fixes it, or
// ready with its address. 2: "Add a phone", never silently disabled: while Tailscale is not ready it says which step is
// missing and takes the user there; once it is, the pairing's QR code. The phone that scans it asks for access with a name and a 6-digit code it computed, which this screen shows too: the user allows it only when
// both match. "Link a computer" does the same for another computer running Atrium, with an
// address to copy instead of the QR code. Then the list: each device's name, phone or computer, when it was added and last seen, from where, and the way to
// rename or revoke one, or all of them. Last, what the phones may do beyond following and driving the sessions
// (Preferences.devicePermissions, server/src/devices/linked/device_scope.rs), and what their notifications say (Preferences.pushDetail,
// server/src/devices/push/): each phone turns its own on, the list shows which did. Only the browsers of this computer get this panel (and the
// messages behind it), and a phone the desktop gave full access, without the permissions nor "Link a computer": both are the computer's only.
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { accessShown, type AccessState } from '../../shared/access.ts';
import { DEVICE_PERMISSIONS, MAX_DEVICE_NAME, spacedCode, type DeviceInfo, type DeviceKind, type DevicePermission, type DevicePermissions, type PairingState } from '../../shared/devices.ts';
import type { ClientMessage, Preferences } from '../../shared/protocol.ts';
import { PUSH_DETAILS, type PushDetail } from '../../shared/push.ts';
import { locale, t } from '../i18n/index.ts';
import { formatAgo } from '../lib/format.ts';
import { useNow } from '../lib/useNow.ts';
import { isDevice } from '../state/scope.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, AutomatonIcon, BellIcon, BranchIcon, FolderIcon, GlobeIcon, KeyIcon, LockIcon, MachineIcon, NotesIcon, OffIcon, PaletteIcon, PhoneIcon, PlusIcon, ReadyIcon, RefreshIcon, StartingIcon } from './Icons.tsx';
import { Copyable } from './Copyable.tsx';
import { Choice, EmptyCard, Row } from './PrefsRow.tsx';
import { QrCode } from './QrCode.tsx';
import { Switch } from './Switch.tsx';

const send = (message: ClientMessage) => useSessions.getState().send(message);

/** The settings this panel switches, as the dialog's draft has them (saved with the others, see SettingsDialog). */
type Wanted = Pick<Preferences, 'phoneAccess' | 'devicePermissions' | 'pushDetail'>;

export function DevicesPanel({ wanted, change }: { wanted: Wanted; change: (changes: Partial<Preferences>) => void }) {
  const { devices, pairing, max, access } = useSessions((s) => s.devices);
  const onDevice = useSessions((s) => isDevice(s.scope));
  const tailscale = accessShown(access.tailscale, wanted.phoneAccess);
  const ready = tailscale.state === 'ready';
  const [notice, setNotice] = useState<'missing' | 'full' | null>(null);
  const [revokingAll, setRevokingAll] = useState(false);
  const step1 = useRef<HTMLDivElement>(null);
  const words = t.settings.devices;
  const full = devices.length >= max;

  // the missing step done, its notice goes
  useEffect(() => { if (ready && notice === 'missing') setNotice(null); }, [ready, notice]);

  const add = (kind: DeviceKind) => {
    if (full) { setNotice('full'); return; }
    if (!ready) {
      setNotice('missing');
      step1.current?.scrollIntoView({ block: 'start', behavior: 'smooth' });
      step1.current?.querySelector<HTMLButtonElement>('button')?.focus({ preventScroll: true });
      return;
    }
    setNotice(null);
    send({ t: 'deviceOffer', via: 'tailscale', kind });
  };

  return (
    <section className="cp-prefs__group cp-keys cp-devices" aria-label={t.settings.prefs.sections.devices}>
      <h4 className="cp-devices__step"><span className="cp-devices__step-number">1</span>{words.step1}</h4>
      <div className="cp-devices__accesses" ref={step1}>
        <AccessCard state={tailscale} on={wanted.phoneAccess} onToggle={(phoneAccess) => change({ phoneAccess })} />
      </div>

      <h4 className="cp-devices__step"><span className="cp-devices__step-number">2</span>{words.step2}</h4>
      {devices.length > 0 && (
        <div className="cp-keys__tools">
          {devices.length > 1 && !revokingAll && <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setRevokingAll(true)}>{words.revokeAll}</button>}
          {!pairing && <AddButtons add={add} size="small" />}
        </div>
      )}
      {notice && !pairing && <p className="cp-keys__warning" role="status"><AlertIcon />{notice === 'full' ? words.full(max) : words.missingStep}</p>}
      {revokingAll && (
        <p className="cp-prefs__card cp-keys__confirm cp-devices__confirm">
          <span>{words.revokeAllAsk(devices.length)}</span>
          <span className="cp-keys__confirm-buttons">
            <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => { send({ t: 'deviceRevokeAll' }); setRevokingAll(false); }}>{words.revokeAll}</button>
            <button type="button" className="cp-button" data-size="small" onClick={() => setRevokingAll(false)}>{words.cancel}</button>
          </span>
        </p>
      )}
      {pairing && <Pairing key={pairing.url} pairing={pairing} />}
      {devices.length ? (
        <div className="cp-prefs__card cp-keys__card">
          <table className="cp-keys__table cp-devices__table">
            <thead>
              <tr><th>{words.columns.name}</th><th>{words.columns.added}</th><th>{words.columns.seen}</th><th>{words.columns.address}</th><th>{words.columns.notifications}</th><th><span className="cp-sr-only">{words.columns.actions}</span></th></tr>
            </thead>
            <tbody>{devices.map((device) => <DeviceRow key={device.id} device={device} />)}</tbody>
          </table>
        </div>
      ) : (
        <EmptyCard icon={<PhoneIcon />} title={words.emptyTitle} text={words.empty}>
          {!pairing && <AddButtons add={add} />}
        </EmptyCard>
      )}
      {/* the card of a computer being linked says it already */}
      {pairing?.kind !== 'computer' && <p className="cp-keys__storage"><LockIcon />{words.may}</p>}
      <p className="cp-keys__storage"><PhoneIcon />{words.expiry}</p>

      <PushDetailChoice detail={wanted.pushDetail} onChange={(pushDetail) => change({ pushDetail })} />

      {!onDevice && <Permissions permissions={wanted.devicePermissions} onChange={(devicePermissions) => change({ devicePermissions })} />}
    </section>
  );
}

/** The two things to link: a phone (or any browser), or another computer that runs Atrium (from this computer only: the server refuses it to a phone). */
function AddButtons({ add, size }: { add: (kind: DeviceKind) => void; size?: 'small' }) {
  const words = t.settings.devices;
  const onDevice = useSessions((s) => isDevice(s.scope));
  return (
    <span className="cp-keys__confirm-buttons">
      <button type="button" className="cp-button" data-size={size} onClick={() => add('mobile')}><PlusIcon />{words.add}</button>
      {!onDevice && <button type="button" className="cp-button" data-size={size} onClick={() => add('computer')}><MachineIcon />{words.addComputer}</button>}
    </span>
  );
}

/** How much the phones' notifications say on a locked screen, with what it looks like. */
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

/** What the phones may do beyond following and driving the sessions: one switch each; what never leaves the computer above them. */
function Permissions({ permissions, onChange }: { permissions: DevicePermissions; onChange: (permissions: DevicePermissions) => void }) {
  const words = t.settings.devices.permissions;
  return (
    <>
      <h4 className="cp-devices__step">{words.title}</h4>
      <p className="cp-keys__storage"><LockIcon />{words.always}</p>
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

/** The way in, Tailscale: what it is, its switch (a button: it never shows on while the access does not work), its state and what fixes it. */
function AccessCard({ state, on, onToggle }: { state: AccessState; on: boolean; onToggle: (on: boolean) => void }) {
  const words = t.settings.devices;
  return (
    <article className="cp-prefs__card cp-access" data-state={state.state} aria-labelledby="access-tailscale">
      <div className="cp-access__head">
        <span className="cp-access__icon"><GlobeIcon /></span>
        <div className="cp-access__text">
          <strong id="access-tailscale">{words.tailscale.title}</strong>
          <span>{words.tailscale.hint}</span>
        </div>
        <button type="button" className="cp-button" data-size="small" data-variant={on ? 'quiet' : undefined} onClick={() => onToggle(!on)}>{on ? words.turnOff : words.turnOn}</button>
      </div>
      <AccessStatus state={state} />
    </article>
  );
}

/** The state in one line, with its icon; while it waits, what fixes it, and the way to try again now. */
function AccessStatus({ state }: { state: AccessState }) {
  const words = t.settings.devices;
  if (state.state === 'off') return <p className="cp-access__status" data-state="off"><OffIcon />{words.off}</p>;
  if (state.state === 'ready') {
    return <p className="cp-access__status" data-state="ready" role="status"><ReadyIcon /><span>{words.ready} <code className="cp-access__address">{state.address}</code></span></p>;
  }
  const { reason, detail } = state;
  const fix: readonly string[] = words.fixes[reason];
  return (
    <>
      <p className="cp-access__status" data-state="waiting" data-reason={reason} role="status">{reason === 'starting' ? <StartingIcon /> : <AlertIcon />}{words.waiting(words.reasons[reason])}</p>
      {fix.length === 3 && <p className="cp-access__fix">{fix[0]}<a href={`https://${fix[1]}`} target="_blank" rel="noreferrer">{fix[1]}</a>{fix[2]}</p>}
      {fix.length === 1 && <p className="cp-access__fix">{fix[0]}</p>}
      {detail && <p className="cp-access__fix cp-access__detail">{words.reason(detail)}</p>}
      {reason !== 'starting' && (
        <button type="button" className="cp-button cp-access__retry" data-size="small" onClick={() => send({ t: 'accessRetry' })}><RefreshIcon />{words.retry}</button>
      )}
    </>
  );
}

/** m:ss until the offer ends. */
const countdown = (ms: number) => {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
};

/** The QR code, or for a computer the address to copy, while nothing asked; then the request: its name and code, to refuse or allow. */
function Pairing({ pairing }: { pairing: PairingState }) {
  const now = useNow(1000);
  // the link is a secret good for one phone and two minutes: it stays hidden until asked for
  const [linkShown, setLinkShown] = useState(false);
  const words = t.settings.devices;
  const { request } = pairing;
  const computer = pairing.kind === 'computer';
  const left = <span className="cp-devices__left">{words.expiresIn(countdown(pairing.expiresAt - now))}</span>;
  const cancel = <button type="button" className="cp-button" data-size="small" onClick={() => send({ t: 'deviceOfferCancel' })}>{words.cancel}</button>;
  if (!request && computer) {
    return (
      <div className="cp-prefs__card cp-devices__pairing">
        <div className="cp-devices__steps">
          <p>{words.paste}</p>
          <div className="cp-devices__link"><Copyable text={pairing.url} /></div>
          <p>{words.may}</p>
          {left}
          {cancel}
        </div>
      </div>
    );
  }
  if (!request) {
    return (
      <div className="cp-prefs__card cp-devices__pairing">
        <QrCode text={pairing.url} label={words.qrLabel} />
        <div className="cp-devices__steps">
          <p>{words.scan}</p>
          {left}
          {linkShown && (
            <div className="cp-devices__link">
              <p>{words.orOpenLink}</p>
              <Copyable text={pairing.url} />
            </div>
          )}
          <span className="cp-keys__confirm-buttons">
            <button type="button" className="cp-button" data-size="small" data-variant="quiet" aria-expanded={linkShown} onClick={() => setLinkShown(!linkShown)}>{linkShown ? words.hideLink : words.showLink}</button>
            {cancel}
          </span>
        </div>
      </div>
    );
  }
  return (
    <div className="cp-prefs__card cp-devices__pairing" role="alert">
      <div className="cp-devices__steps">
        <p>{words.asks(request.name)}</p>
        {request.approved ? <p>{computer ? words.linkingComputer : words.linking}</p> : (
          <>
            {computer && <p>{words.may}</p>}
            <p>{computer ? words.compareComputer : words.compare}</p>
            <output className="cp-devices__code">{spacedCode(request.code)}</output>
            {left}
            <span className="cp-keys__confirm-buttons">
              <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => send({ t: 'deviceDecide', requestId: request.id, allow: false })}>{words.refuse}</button>
              <button type="button" className="cp-button" data-size="small" data-variant="primary" onClick={() => send({ t: 'deviceDecide', requestId: request.id, allow: true })}>{words.allow}</button>
            </span>
          </>
        )}
      </div>
    </div>
  );
}

function DeviceRow({ device }: { device: DeviceInfo }) {
  const [mode, setMode] = useState<'show' | 'rename' | 'revoke'>('show');
  const [name, setName] = useState(device.name);
  const now = useNow();
  const words = t.settings.devices;
  if (mode === 'revoke') {
    return (
      <tr>
        <td className="cp-keys__confirm" colSpan={6}>
          <span>{words.revokeAsk(device.name)}</span>
          <span className="cp-keys__confirm-buttons">
            <button type="button" className="cp-button" data-size="small" data-variant="danger" onClick={() => send({ t: 'deviceRevoke', id: device.id })}>{words.revoke}</button>
            <button type="button" className="cp-button" data-size="small" onClick={() => setMode('show')}>{words.cancel}</button>
          </span>
        </td>
      </tr>
    );
  }
  if (mode === 'rename') {
    const save = () => { if (name.trim() && send({ t: 'deviceRename', id: device.id, name: name.trim() })) setMode('show'); };
    return (
      <tr>
        <td className="cp-keys__confirm" colSpan={6}>
          <form className="cp-devices__rename" onSubmit={(e) => { e.preventDefault(); save(); }}>
            <input aria-label={words.nameLabel} value={name} maxLength={MAX_DEVICE_NAME} onChange={(e) => setName(e.target.value)} spellCheck={false} />
            <span className="cp-keys__confirm-buttons">
              <button type="submit" className="cp-button" data-size="small" data-variant="primary" disabled={!name.trim()}>{words.save}</button>
              <button type="button" className="cp-button" data-size="small" onClick={() => { setName(device.name); setMode('show'); }}>{words.cancel}</button>
            </span>
          </form>
        </td>
      </tr>
    );
  }
  return (
    <tr>
      <td className="cp-keys__name">{device.name} <span className="cp-devices__kind">{words.kinds[device.kind]}</span></td>
      <td className="cp-keys__scope"><span className="cp-devices__label">{words.columns.added} </span>{new Date(device.createdAt).toLocaleDateString(locale())}</td>
      <td className="cp-keys__when"><span className="cp-devices__label">{words.columns.seen} </span>{device.lastAddress ? formatAgo(now - device.lastSeenAt) : words.never}</td>
      <td className="cp-keys__used"><code>{device.lastAddress}</code></td>
      {/* a computer gets no notification */}
      {device.kind === 'computer'
        ? <td />
        : <td className="cp-devices__push" data-on={device.notifications}><BellIcon muted={!device.notifications} />{device.notifications ? words.notificationsOn : words.notificationsOff}</td>}
      <td className="cp-keys__actions">
        <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setMode('rename')}>{words.rename}</button>
        <button type="button" className="cp-button" data-size="small" data-variant="quiet" onClick={() => setMode('revoke')}>{words.revoke}</button>
      </td>
    </tr>
  );
}
