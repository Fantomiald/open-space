import type { SessionInfo } from '../../shared/protocol.ts';
import { t } from '../i18n/index.ts';
import { useSessionMachine } from '../state/machines.ts';
import type { AttentionKind } from '../state/queue.ts';
import { stateLabel, toneOf } from '../state/labels.ts';

export function StateBadge({ session, kind }: { session: SessionInfo; kind: AttentionKind | null }) {
  const machine = useSessionMachine(session);
  // its machine does not answer: what the session is doing there is not known until it is back
  if (machine && !machine.online) return <span className="cp-badge" data-tone="idle" title={t.machines.session.offlineTitle(machine.name)}>{t.machines.session.offline}</span>;
  const label = stateLabel(session, kind);
  return <span className="cp-badge" data-tone={toneOf(session, kind)} title={label}>{label}</span>;
}
