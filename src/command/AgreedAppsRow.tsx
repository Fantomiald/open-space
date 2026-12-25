import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AppIcon } from './AppIcon.tsx';
import { MacAppsIcon } from './Icons.tsx';
import { Row } from './PrefsRow.tsx';

/** Settings > Browser and apps: the apps of the Mac every session may use without asking, each to take back. */
export function AgreedAppsRow({ id, flash }: { id: string; flash: boolean }) {
  const apps = useSessions((s) => s.computerApps);
  const send = useSessions((s) => s.send);
  const words = t.settings.prefs.rows.computerApps;
  return (
    <Row id={id} flash={flash} wide={apps.length > 0} icon={<MacAppsIcon />} title={words.title} hint={words.hint}>
      {apps.length === 0 ? <span className="cp-agreed__none">{words.none}</span> : (
        <ul className="cp-agreed">
          {apps.map((app) => (
            <li key={app.bundleId}>
              <AppIcon sessionId="apps" app={app} size="small" />
              <span>{app.name}</span>
              <button type="button" className="cp-button" data-size="small" data-variant="quiet" aria-label={words.removeLabel(app.name)} onClick={() => send({ t: 'computerForget', bundleId: app.bundleId })}>{words.remove}</button>
            </li>
          ))}
        </ul>
      )}
    </Row>
  );
}
