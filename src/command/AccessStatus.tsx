import type { AccessState } from '../../shared/access.ts';
import { t } from '../i18n/index.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, OffIcon, ReadyIcon, RefreshIcon, StartingIcon } from './Icons.tsx';

export function AccessStatus({ state }: { state: AccessState }) {
  const words = t.settings.devices;
  if (state.state === 'off') return <p className="cp-access__status" data-state="off"><OffIcon />{words.off}</p>;
  if (state.state === 'ready') {
    return <p className="cp-access__status" data-state="ready" role="status"><ReadyIcon /><span>{words.ready} <code className="cp-access__address">{state.address}</code></span></p>;
  }
  const { reason, detail } = state;
  const fix: readonly string[] = words.fixes[reason];
  return (
    <>
      <p className="cp-access__status" data-state="waiting" data-reason={reason} role="status">{reason === 'starting' ? <StartingIcon /> : <AlertIcon />}{words.reasons[reason]}</p>
      {fix.length === 3 && <p className="cp-access__fix">{fix[0]}<a href={`https://${fix[1]}`} target="_blank" rel="noreferrer">{fix[1]}</a>{fix[2]}</p>}
      {fix.length === 1 && <p className="cp-access__fix">{fix[0]}</p>}
      {detail && <p className="cp-access__fix cp-access__detail">{words.reason(detail)}</p>}
      {reason !== 'starting' && (
        <button type="button" className="cp-button cp-access__retry" data-size="small" onClick={() => useSessions.getState().send({ t: 'accessRetry' })}><RefreshIcon />{words.retry}</button>
      )}
    </>
  );
}
