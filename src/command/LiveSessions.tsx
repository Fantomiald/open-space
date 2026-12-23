// Settings > Sessions: how many sessions may be alive at once, the places taken, and what waits for one.

import { DEFAULT_MAX_LIVE, heavyFor, MAX_MAX_LIVE, MIN_MAX_LIVE, SESSION_MEMORY_MB } from '../../shared/places.ts';
import { locale, t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, CrewIcon } from './Icons.tsx';
import { NumberField, Row } from './PrefsRow.tsx';

const gigabytes = (bytes: number) => new Intl.NumberFormat(locale(), { style: 'unit', unit: 'gigabyte', maximumFractionDigits: 0 }).format(bytes / 1024 ** 3);

export function LiveSessions({ value, flash, onChange }: { value: number | undefined; flash: boolean; onChange: (value: number | undefined) => void }) {
  const places = useSessions((s) => s.places);
  const words = t.settings.prefs.rows.maxLive;
  // OFFICE_MAX_LIVE wins: the field shows the number in effect
  const locked = !!places?.locked;
  const max = locked ? places.max : value ?? DEFAULT_MAX_LIVE;
  const kept = places ? places.max - places.shared : 0;
  return (
    <Row
      id="maxLive" flash={flash} icon={<CrewIcon />} title={words.title} hint={words.hint}
      extra={places && (<>
        {locked && <span className="cp-prefs__row-hint">{words.locked}</span>}
        <span className="cp-prefs__row-hint">{words.taken(places.live, places.max)}{kept > 0 && ` ${words.kept(kept)}`}</span>
        {heavyFor(max, places.memory) && <p className="cp-keys__warning" role="status"><AlertIcon />{words.heavy(gigabytes(max * SESSION_MEMORY_MB * 1024 * 1024), gigabytes(places.memory))}</p>}
        {places.waiting.length > 0 && <span className="cp-prefs__row-hint" role="status">{words.waiting(places.waiting.map((each) => each.title).join(', '))}</span>}
      </>)}
    >
      <NumberField label={words.title} value={locked ? places.max : value} min={MIN_MAX_LIVE} max={MAX_MAX_LIVE} fallback={DEFAULT_MAX_LIVE} disabled={locked} onChange={onChange} />
    </Row>
  );
}
